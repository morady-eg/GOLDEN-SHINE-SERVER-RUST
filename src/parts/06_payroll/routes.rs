//! الجزء ٦ — مسارات المرتب وكشف الشهر.
//!
//! الصلاحيات (من `docs/reference/permissions.md` وقرار ٣٠ ديسمبر ٢٠٢٦):
//! - ملخص الشهر: `payroll.view` (مدير التشغيل والمدير العام).
//! - كشف موظف: `payroll.payslip.all` — **المشرف العام ممنوع** من كشوف المرتب خالص.
//! - كشفه هو: `payroll.payslip.own` (كل موظف لنفسه بس).
//! - الحساب (مسودة): `payroll.compute` لمدير التشغيل بس، والشهر المستقبلي مرفوض.
//! - الموظف مايشوفش أي أرقام مرتب قبل قفل الشهر واعتماده (الجزء ٧): كشفه بيرجع
//!   `404` طالما الشهر مش `approved`، والمسودة تبقى لمدير التشغيل بس.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, run_batch_n};

use super::compute::{self, month_bounds, payslip_for};
use crate::parts::money::common::{db as money_db, text, today_cairo};

#[derive(Deserialize)]
struct StatusRow {
    status: String,
}

/// `POST /v1/payroll/months/:month/compute` — يحسب مسودة الشهر (معاملة واحدة).
pub async fn compute_month(req: Request, env: &Env, month: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "payroll.compute").await?;
    let (first, _) = month_bounds(month)?;
    let current = today_cairo()?;
    if month > &current[0..7] {
        return Err(ApiError::Validation("مينفعش تحسب شهر لسه ماجاش"));
    }
    let db = money_db(env)?;
    // الشهر المقفول ما بيتحسبش تاني — لازم يتفتح الأول.
    if month_status(&db, month).await? != "open" {
        return Err(ApiError::Conflict("الشهر مقفول — افتحه قبل إعادة الحساب"));
    }
    let count = compute::compute_month(env, month, None).await?;
    run_batch_n(
        &db,
        vec![(
            "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, new_value)
             VALUES (?1, ?2, 'payroll.computed', 'payroll_month', ?3, ?4)",
            vec![
                text(&actor.id),
                text(&actor.role_code),
                text(month),
                text(&format!("payslips:{count};from:{first}")),
            ],
        )],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to audit the payroll computation"))?;
    http::json(
        &serde_json::json!({ "month": month, "payslips": count, "status": "draft" }),
        200,
    )
}

/// `GET /v1/payroll/months/:month/summary` — ملخص الشهر لكل الموظفين + الإجماليات.
pub async fn summary(req: Request, env: &Env, month: &str) -> Result<Response, ApiError> {
    let _actor = require(&req, env, "payroll.view").await?;
    month_bounds(month)?;
    let db = money_db(env)?;
    let rows = bound(
        &db,
        "SELECT p.employee_id, e.name_ar AS employee_name, e.code AS employee_code,
                p.basic_piasters, p.daily_rate_piasters, p.paid_days, p.rest_days,
                -- طول الشهر الحقيقي (٢٨/٢٩/٣٠/٣١) بيتعرض مع كشف الشهر عشان التسوية تبان،
                -- والكسر اللي الحساب بيتقسم عليه ثابت ٣٠ في notes_json.month_days.
                json_extract(p.notes_json, '$.range_days') AS month_days_actual,
                p.earned_piasters, p.bonuses_piasters, p.extra_shifts_piasters,
                p.expenses_piasters, p.penalties_piasters, p.late_deduction_piasters,
                p.expenses_applied_piasters, p.penalties_applied_piasters, p.late_applied_piasters,
                p.deductions_piasters, p.deductions_applied_piasters, p.net_piasters,
                p.notes_json, p.is_final
           FROM payslips p JOIN employees e ON e.id = p.employee_id
          WHERE p.month = ?1
          ORDER BY e.name_ar",
        &[text(month)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read the payroll summary"))?
    .results::<serde_json::Value>()
    .map_err(|_| ApiError::Internal("failed to read the payroll summary"))?;

    let mut totals = serde_json::json!({
        "earned_piasters": 0, "additions_piasters": 0, "deductions_piasters": 0,
        "deductions_applied_piasters": 0, "net_piasters": 0, "employees": rows.len(),
    });
    for row in &rows {
        for (key, source) in [
            ("earned_piasters", "earned_piasters"),
            ("additions_piasters", "additions"),
            ("deductions_piasters", "deductions_piasters"),
            ("deductions_applied_piasters", "deductions_applied_piasters"),
            ("net_piasters", "net_piasters"),
        ] {
            let value = if source == "additions" {
                row.get("bonuses_piasters").and_then(|v| v.as_i64()).unwrap_or(0)
                    + row.get("extra_shifts_piasters").and_then(|v| v.as_i64()).unwrap_or(0)
            } else {
                row.get(source).and_then(|v| v.as_i64()).unwrap_or(0)
            };
            let current = totals.get(key).and_then(|v| v.as_i64()).unwrap_or(0);
            totals[key] = serde_json::json!(current + value);
        }
    }

    http::json(
        &serde_json::json!({ "month": month, "payslips": rows, "totals": totals }),
        200,
    )
}

/// `GET /v1/payroll/months/:month/employees/:id` — كشف موظف سطر ورا سطر.
pub async fn employee_payslip(
    req: Request,
    env: &Env,
    month: &str,
    employee_id: &str,
) -> Result<Response, ApiError> {
    let _actor = require(&req, env, "payroll.payslip.all").await?;
    month_bounds(month)?;
    let db = money_db(env)?;
    let found = payslip_for(&db, employee_id, month).await?;
    let Some((slip, lines)) = found else {
        return Err(ApiError::NotFound);
    };
    http::json(
        &serde_json::json!({ "month": month, "payslip": slip, "lines": lines }),
        200,
    )
}

/// `GET /v1/me/payslip?month=` — الموظف يشوف كشفه هو، وبس بعد اعتماد الشهر.
pub async fn my_payslip(req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "payroll.payslip.own").await?;
    let url = req.url().map_err(|_| ApiError::Validation("الطلب غير صالح"))?;
    let month = url
        .query_pairs()
        .find(|(key, _)| key == "month")
        .map(|(_, value)| value.to_string())
        .unwrap_or_else(|| today_cairo().unwrap_or_default()[0..7].to_string());
    month_bounds(&month)?;
    let Some(employee_id) = actor.employee_id.as_deref() else {
        return Err(ApiError::Forbidden("الحساب ده مش مربوط بموظف"));
    };
    let db = money_db(env)?;
    let status = bound(
        &db,
        "SELECT status FROM payroll_months WHERE month = ?1",
        &[text(&month)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the payroll month"))?
    .map(|row| row.status)
    .unwrap_or_else(|| "open".to_string());
    if status != "approved" {
        return Err(ApiError::Forbidden("الشهر ده لسه مااتعتمدش — الأرقام مش نهائية"));
    }
    let found = payslip_for(&db, employee_id, &month).await?;
    let Some((slip, lines)) = found else {
        return Err(ApiError::NotFound);
    };
    http::json(
        &serde_json::json!({ "month": month, "payslip": slip, "lines": lines }),
        200,
    )
}

// =====================================================================
// الجزء ٧ — قفل الشهر والاعتماد والأرشفة
// =====================================================================
//
// القواعد (docs/reference/rules.md §٨):
// - القفل بيحسب الكشوف ويجمّدها في **نفس المعاملة** (`is_final = 1` + `totals_json`).
// - ما يتقفلش قبل أول يوم من الشهر اللي بعده (بتوقيت القاهرة).
// - ما يتقفلش وفيه معلقات، والرفض بيسمّي الأسماء والأنواع.
// - الاعتماد للمدير العام أو مدير التشغيل (صلاحية `payroll.lock` + فحص دور).
// - إعادة الفتح بسبب مسجل، قبل أو بعد الاعتماد؛ `approved_at/by` بيفضلوا في السجل.

#[derive(Deserialize)]
struct CloseBody {
    note: Option<String>,
}

#[derive(Deserialize)]
struct ReopenBody {
    reason: String,
}

#[derive(Deserialize)]
struct MonthRow {
    status: String,
}

#[derive(Deserialize)]
pub(crate) struct BlockerRow {
    kind: String,
    name: Option<String>,
}

/// بيتأكد إن الشهر مسموح يتقفل/يتعتمد/يتفتح (مش مستقبلي، وصيغة صحيحة).
fn check_month(month: &str) -> Result<(), ApiError> {
    month_bounds(month)?;
    let current = today_cairo()?;
    if month > &current[0..7] {
        return Err(ApiError::Validation("الشهر ده لسه ماجاش"));
    }
    Ok(())
}

async fn month_status(db: &worker::D1Database, month: &str) -> Result<String, ApiError> {
    let row = bound(
        db,
        "SELECT status FROM payroll_months WHERE month = ?1",
        &[text(month)],
    )?
    .first::<MonthRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the month status"))?;
    Ok(row.map(|row| row.status).unwrap_or_else(|| "open".to_string()))
}

/// قائمة المعلقات اللي بتمنع القفل (الأسماء والأنواع).
pub(crate) async fn blockers(
    db: &worker::D1Database,
    month: &str,
) -> Result<Vec<BlockerRow>, ApiError> {
    let (first, last) = month_bounds(month)?;
    // استعلام لكل نوع لوحده (D1 بيرفض الـUNION الكبير هنا)، والنتيجة بتتجمع في Rust.
    let queries: [(&str, &str); 7] = [
        (
            "attendance_review",
            "SELECT e.name_ar AS name FROM attendance a JOIN employees e ON e.id = a.employee_id
              WHERE a.work_date BETWEEN ?1 AND ?2 AND a.review_status = 'pending'
              GROUP BY a.employee_id",
        ),
        (
            "expenses_pending",
            "SELECT e.name_ar AS name FROM expenses x JOIN employees e ON e.id = x.employee_id
              WHERE x.work_date BETWEEN ?1 AND ?2 AND x.status IN ('pending','first_approved')
              GROUP BY x.employee_id",
        ),
        (
            "penalties_pending",
            "SELECT e.name_ar AS name FROM penalties x JOIN employees e ON e.id = x.employee_id
              WHERE x.work_date BETWEEN ?1 AND ?2 AND x.status = 'active'
                AND x.ops_approval_status = 'pending'
              GROUP BY x.employee_id",
        ),
        (
            "extra_shifts_pending",
            "SELECT e.name_ar AS name FROM extra_shifts x JOIN employees e ON e.id = x.employee_id
              WHERE x.work_date BETWEEN ?1 AND ?2 AND x.status IN ('pending','first_approved')
              GROUP BY x.employee_id",
        ),
        (
            "leaves_pending",
            "SELECT e.name_ar AS name FROM rest_day_requests r JOIN employees e ON e.id = r.employee_id
              WHERE substr(r.effective_from, 1, 7) = substr(?1, 1, 7) AND r.status = 'pending'
                AND ?2 IS NOT NULL
              GROUP BY r.employee_id",
        ),
        (
            "requests_pending",
            "SELECT e.name_ar AS name FROM approval_requests r
               JOIN employees e ON e.id = r.target_employee_id
              WHERE r.status = 'pending' AND substr(r.created_at, 1, 7) = substr(?1, 1, 7)
                AND ?2 IS NOT NULL
              GROUP BY r.target_employee_id",
        ),
        (
            // نفس شرط إنشاء الكشف بالظبط: أي موظف هيطلع له كشف (حضور أو حركة مالية) وأساسيه
            // فاضي — مش بس النشطين ومش بس اللي ليهم حضور.
            "no_basic_salary",
            "SELECT e.name_ar AS name FROM employees e
              WHERE NOT EXISTS (SELECT 1 FROM employee_salaries s
                                 WHERE s.employee_id = e.id AND s.effective_from <= ?2)
                AND (EXISTS (SELECT 1 FROM attendance a
                              WHERE a.employee_id = e.id AND a.work_date BETWEEN ?1 AND ?2)
                  OR EXISTS (SELECT 1 FROM expenses x
                              WHERE x.employee_id = e.id AND x.work_date BETWEEN ?1 AND ?2)
                  OR EXISTS (SELECT 1 FROM penalties x
                              WHERE x.employee_id = e.id AND x.work_date BETWEEN ?1 AND ?2)
                  OR EXISTS (SELECT 1 FROM bonuses x
                              WHERE x.employee_id = e.id AND x.work_date BETWEEN ?1 AND ?2)
                  OR EXISTS (SELECT 1 FROM extra_shifts x
                              WHERE x.employee_id = e.id AND x.work_date BETWEEN ?1 AND ?2))
              GROUP BY e.id",
        ),
    ];
    let mut rows: Vec<BlockerRow> = Vec::new();
    for (kind, query) in queries {
        #[derive(Deserialize)]
        struct NameRow {
            name: Option<String>,
        }
        let found = bound(db, query, &[text(&first), text(&last)])?
            .all()
            .await
            .map_err(|_| match kind {
                "attendance_review" => ApiError::Internal("blockers: attendance_review"),
                "expenses_pending" => ApiError::Internal("blockers: expenses_pending"),
                "penalties_pending" => ApiError::Internal("blockers: penalties_pending"),
                "extra_shifts_pending" => ApiError::Internal("blockers: extra_shifts_pending"),
                "leaves_pending" => ApiError::Internal("blockers: leaves_pending"),
                "requests_pending" => ApiError::Internal("blockers: requests_pending"),
                _ => ApiError::Internal("blockers: no_basic_salary"),
            })?
            .results::<NameRow>()
            .map_err(|_| ApiError::Internal("blockers: decode"))?;
        for row in found {
            rows.push(BlockerRow {
                kind: kind.to_string(),
                name: row.name,
            });
        }
    }
    Ok(rows)
}

/// `GET /v1/payroll/months/:month/readiness` — جاهزية الشهر للقفل بالأسماء.
pub async fn readiness(req: Request, env: &Env, month: &str) -> Result<Response, ApiError> {
    let _actor = require(&req, env, "payroll.view").await?;
    check_month(month)?;
    let db = money_db(env)?;
    let status = month_status(&db, month).await?;
    let rows = blockers(&db, month).await?;
    let mut counts: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    for row in rows {
        counts
            .entry(row.kind)
            .or_default()
            .push(row.name.unwrap_or_default());
    }
    let total: usize = counts.values().map(|names| names.len()).sum();
    http::json(
        &serde_json::json!({
            "month": month,
            "status": status,
            "ready": total == 0,
            "blockers": counts
                .iter()
                .map(|(kind, names)| (kind.clone(), serde_json::json!({
                    "count": names.len(),
                    "names": names,
                })))
                .collect::<serde_json::Map<_, _>>(),
        }),
        200,
    )
}

/// `POST /v1/payroll/months/:month/close` — حساب + تجميد + انتظار الاعتماد.
pub async fn close_month(mut req: Request, env: &Env, month: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "payroll.lock").await?;
    // بند ٤٤: القفل تنفيذ Ops. نائب المدير بيعتمد القفل، مش بينفّذه.
    if actor.role_code != "ops" {
        return Err(ApiError::Forbidden("قفل الشهر لمدير التشغيل بس"));
    }
    check_month(month)?;
    let current = today_cairo()?;
    // ما يتقفلش قبل أول يوم من الشهر اللي بعده (بتوقيت القاهرة).
    if month >= &current[0..7] {
        return Err(ApiError::Conflict("الشهر ما يتقفلش قبل أول يوم من الشهر اللي بعده"));
    }
    let body: CloseBody = req.json().await.unwrap_or(CloseBody { note: None });
    let db = money_db(env)?;
    let status = month_status(&db, month).await?;
    if status != "open" {
        return Err(ApiError::Conflict("الشهر مش مفتوح — مينفعش يتقفل تاني"));
    }
    if !blockers(&db, month).await?.is_empty() {
        return Err(ApiError::Conflict("فيه معلقات بتمنع قفل الشهر"));
    }
    // حاجز الاختبار: بيوقف الطلب بعد الفحص المسبق وقبل معاملة القفل.
    #[cfg(feature = "fault-injection")]
    crate::parts::security::routes::barrier(&req, env, &db, "close_pause").await?;
    let freeze = compute::Freeze {
        actor_id: actor.id.clone(),
        note: body.note.clone(),
    };
    let count = match compute::compute_month(env, month, Some(&freeze)).await {
        Ok(count) => count,
        Err(error) => {
            // حُرّاس المعاملة بيرجعوا فشل عام؛ بنحوّله لـ٤٠٩ لو السبب إن الشهر اتغيّر أو
            // ظهر معلّق بين القراءة والقفل.
            let status_now = month_status(&db, month).await.unwrap_or_default();
            if status_now != "open" {
                return Err(ApiError::Conflict("الشهر اتغيّر قبل القفل — أعد المحاولة"));
            }
            if !blockers(&db, month).await.unwrap_or_default().is_empty() {
                return Err(ApiError::Conflict("ظهر معلّق قبل القفل — أعد المحاولة"));
            }
            return Err(error);
        }
    };
    http::json(
        &serde_json::json!({ "month": month, "payslips": count, "status": "awaiting_approval" }),
        200,
    )
}

/// `POST /v1/payroll/months/:month/approve` — اعتماد الشهر المقفول.
pub async fn approve_month(mut req: Request, env: &Env, month: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "payroll.lock").await?;
    // الاعتماد للمدير العام أو مدير التشغيل بس.
    if !matches!(actor.role_code.as_str(), "deputy" | "ops") {
        return Err(ApiError::Forbidden("الاعتماد للمدير العام أو مدير التشغيل بس"));
    }
    check_month(month)?;
    let body: CloseBody = req.json().await.unwrap_or(CloseBody { note: None });
    let db = money_db(env)?;
    if month_status(&db, month).await? != "awaiting_approval" {
        return Err(ApiError::Conflict("الشهر مش مستني اعتماد"));
    }
    // حاجز الاختبار: الطلبين بيعدّوا فحص الحالة الأولي قبل ما أي واحد ينفّذ الاعتماد.
    #[cfg(feature = "fault-injection")]
    crate::parts::security::routes::barrier(&req, env, &db, "approve_pause").await?;
    let result = run_batch_n(
        &db,
        vec![
            (
                "UPDATE payroll_months
                    SET status = 'approved', approved_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        approved_by_user_id = ?2, approval_note = ?3
                  WHERE month = ?1 AND status = 'awaiting_approval'",
                vec![text(month), text(&actor.id), text(body.note.as_deref().unwrap_or(""))],
            ),
            // حارس: صفر صفوف في الـUPDATE = طلب تاني اعتمد قبله — المعاملة ترجع (٤٠٩).
            (
                "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
                Vec::new(),
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, new_value)
                 VALUES (?1, ?2, 'payroll.month_approved', 'payroll_month', ?3, ?4)",
                vec![
                    text(&actor.id),
                    text(&actor.role_code),
                    text(month),
                    text(body.note.as_deref().unwrap_or("")),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to approve the month"));
    if let Err(error) = result {
        // حارس «صفر صفوف» = اعتماد تاني متزامن؛ بنرجّع ٤٠٩ بدل ٥٠٠.
        if month_status(&db, month).await.unwrap_or_default() != "awaiting_approval" {
            return Err(ApiError::Conflict("الشهر اتعمد قبل كده"));
        }
        return Err(error);
    }
    http::json(&serde_json::json!({ "month": month, "status": "approved" }), 200)
}

/// `POST /v1/payroll/months/:month/reopen` — إعادة فتح بسبب مسجل.
pub async fn reopen_month(mut req: Request, env: &Env, month: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "payroll.lock").await?;
    // بند ٤٤: إعادة فتح الشهر صلاحية Ops بس — نائب المدير بيعتمد، مش بيفتح.
    if actor.role_code != "ops" {
        return Err(ApiError::Forbidden("إعادة فتح الشهر لمدير التشغيل بس"));
    }
    check_month(month)?;
    let body: ReopenBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات إعادة الفتح غير صحيحة"))?;
    let reason = body.reason.trim().to_string();
    if reason.len() < 3 {
        return Err(ApiError::Validation("سبب إعادة الفتح مطلوب"));
    }
    let db = money_db(env)?;
    let status = month_status(&db, month).await?;
    if !matches!(status.as_str(), "awaiting_approval" | "approved" | "locked") {
        return Err(ApiError::Conflict("الشهر مفتوح أصلًا"));
    }
    run_batch_n(
        &db,
        vec![
            (
                "UPDATE payroll_months
                    SET status = 'open', unlocked_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        unlocked_by_user_id = ?2, reopen_reason = ?3
                  WHERE month = ?1",
                vec![text(month), text(&actor.id), text(&reason)],
            ),
            (
                "UPDATE payslips SET is_final = 0 WHERE month = ?1",
                vec![text(month)],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, new_value)
                 VALUES (?1, ?2, 'payroll.month_reopened', 'payroll_month', ?3, ?4)",
                vec![
                    text(&actor.id),
                    text(&actor.role_code),
                    text(month),
                    text(&reason),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to reopen the month"))?;
    http::json(&serde_json::json!({ "month": month, "status": "open" }), 200)
}

/// `GET /v1/payroll/months/:month/status` — حالة الشهر والمجاميع.
pub async fn month_state(req: Request, env: &Env, month: &str) -> Result<Response, ApiError> {
    let _actor = require(&req, env, "payroll.view").await?;
    month_bounds(month)?;
    let db = money_db(env)?;
    let row = bound(
        &db,
        "SELECT month, status, closed_at, closed_by_user_id, approved_at, approved_by_user_id,
                approval_note, snapshot_at, totals_json, unlocked_at, unlocked_by_user_id, reopen_reason
           FROM payroll_months WHERE month = ?1",
        &[text(month)],
    )?
    .first::<serde_json::Value>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the month"))?;
    match row {
        Some(value) => http::json(&serde_json::json!({ "month": month, "state": value }), 200),
        None => http::json(
            &serde_json::json!({ "month": month, "state": { "month": month, "status": "open" } }),
            200,
        ),
    }
}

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
    let count = compute::compute_month(env, month).await?;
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

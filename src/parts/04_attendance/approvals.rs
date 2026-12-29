//! الجزء ٤ — بند ١ (تكملة): طلبات موافقة مدير التشغيل.
//!
//! القواعد من مواصفة الأدوار (١٩ ديسمبر ٢٠٢٦):
//! - كل فعل يعمله المشرف العام بيروح لـops للموافقة، ويظهر له «جاري المراجعة».
//! - ops يقدر يفتح مفتاح تجاوز **لكل نوع لوحده**: `final.expenses`, `final.weekly_leave`,
//!   `final.attendance_review`, `final.extra_shifts`, `final.work_time_change`, `final.site_transfer`.
//! - اعتماد ops وحده كافي ونهائي، وممنوع حد يعتمد طلبه هو، والمرفوض يفضل مرفوض.
//! - فعل ops نفسه بيتنفّذ فورًا (مفيش طلب).

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{authenticate, bound, permissions_of, run_batch_n, UserRow};

/// الأنواع الستة المسموحة، ومفتاح التجاوز بتاع كل نوع.
pub const KINDS: [(&str, &str); 6] = [
    ("expenses", "final.expenses"),
    ("weekly_leave", "final.weekly_leave"),
    ("attendance_review", "final.attendance_review"),
    ("extra_shifts", "final.extra_shifts"),
    ("work_time_change", "final.work_time_change"),
    ("site_transfer", "final.site_transfer"),
];

pub fn bypass_key(kind: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, key)| *key)
}

/// هل اللي بيعمل الفعل معاه مفتاح تجاوز النوع ده؟ (ops معاه كل المفاتيح من التأسيس)
pub async fn can_bypass(env: &Env, actor: &UserRow, kind: &str) -> Result<bool, ApiError> {
    let Some(key) = bypass_key(kind) else {
        return Ok(false);
    };
    let permissions = permissions_of(env, &actor.id).await?;
    Ok(permissions.iter().any(|held| held == key))
}

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// بيسجّل طلب موافقة ويرجّع معرّفه.
pub async fn create_request(
    env: &Env,
    actor: &UserRow,
    kind: &str,
    target_employee_id: Option<&str>,
    entity_id: Option<&str>,
    payload: &serde_json::Value,
) -> Result<String, ApiError> {
    if bypass_key(kind).is_none() {
        return Err(ApiError::Validation("نوع الطلب مش معروف"));
    }
    let db = db(env)?;
    // طلب معلّق واحد بس لكل كيان: التكرار بيترفض برسالة واضحة (والفهرس الفريد حارس السباق).
    if let Some(entity) = entity_id {
        #[derive(Deserialize)]
        struct PendingRow {
            c: i64,
        }
        let open = bound(
            &db,
            "SELECT count(*) AS c FROM approval_requests
              WHERE kind = ?1 AND entity_id = ?2 AND status = 'pending'",
            &[
                wasm_bindgen::JsValue::from_str(kind),
                wasm_bindgen::JsValue::from_str(entity),
            ],
        )?
        .first::<PendingRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read pending approvals"))?
        .map(|row| row.c)
        .unwrap_or(0);
        if open > 0 {
            return Err(ApiError::Conflict("فيه طلب موافقة معلّق بالفعل على الطلب ده"));
        }
    }
    let id = crate::parts::security::session::uuid_like()?;
    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO approval_requests (id, kind, requested_by_user_id, requested_by_role,
                                                target_employee_id, entity_id, payload_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                vec![
                    wasm_bindgen::JsValue::from_str(&id),
                    wasm_bindgen::JsValue::from_str(kind),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    match target_employee_id {
                        Some(employee) => wasm_bindgen::JsValue::from_str(employee),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                    match entity_id {
                        Some(entity) => wasm_bindgen::JsValue::from_str(entity),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                    wasm_bindgen::JsValue::from_str(&payload.to_string()),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 VALUES (?1, ?2, 'approval.requested', 'approval_request', ?3, 'none', ?4)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(&id),
                    wasm_bindgen::JsValue::from_str(kind),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Conflict("فيه طلب موافقة معلّق بالفعل على الطلب ده"))?;
    Ok(id)
}

#[derive(Deserialize, serde::Serialize)]
struct RequestRow {
    id: String,
    kind: String,
    status: String,
    requested_by_user_id: String,
    requested_by_role: String,
    target_employee_id: Option<String>,
    payload_json: String,
    decided_by_user_id: Option<String>,
    decided_at: Option<String>,
    decision_reason: Option<String>,
    created_at: String,
}

/// `GET /v1/approvals` — ops بيشوف الكل، والمشرف بيشوف طلباته هو.
pub async fn list_requests(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let db = db(env)?;
    let rows = if actor.role_code == "ops" {
        bound(
            &db,
            "SELECT id, kind, status, requested_by_user_id, requested_by_role, target_employee_id,
                    payload_json, decided_by_user_id, decided_at, decision_reason, created_at
               FROM approval_requests ORDER BY created_at DESC LIMIT 200",
            &[],
        )?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read approvals"))?
        .results::<RequestRow>()
        .map_err(|_| ApiError::Internal("failed to read approvals"))?
    } else {
        bound(
            &db,
            "SELECT id, kind, status, requested_by_user_id, requested_by_role, target_employee_id,
                    payload_json, decided_by_user_id, decided_at, decision_reason, created_at
               FROM approval_requests WHERE requested_by_user_id = ?1
               ORDER BY created_at DESC LIMIT 200",
            &[wasm_bindgen::JsValue::from_str(&actor.id)],
        )?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read approvals"))?
        .results::<RequestRow>()
        .map_err(|_| ApiError::Internal("failed to read approvals"))?
    };
    http::json(&serde_json::json!({ "requests": rows }), 200)
}

#[derive(Deserialize)]
struct DecisionBody {
    reason: Option<String>,
}

/// بينفّذ التغيير اللي الطلب بيطلبه (بعد الموافقة).
async fn apply_request(
    env: &Env,
    row: &RequestRow,
    actor: &UserRow,
) -> Result<Vec<(&'static str, Vec<wasm_bindgen::JsValue>)>, ApiError> {
    let payload: serde_json::Value = serde_json::from_str(&row.payload_json)
        .map_err(|_| ApiError::Validation("محتوى الطلب غير صالح"))?;
    let employee_id = row
        .target_employee_id
        .clone()
        .ok_or(ApiError::Validation("الطلب مش مربوط بموظف"))?;

    let mut statements: Vec<(&'static str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
    match row.kind.as_str() {
        "site_transfer" => {
            // نفس قاعدة المسار المباشر: سلسلة فاضية = تفريغ الموقع (NULL)، مش سلسلة فاضية.
            let site = match payload.get("site_id").and_then(|value| value.as_str()) {
                Some(text) if !text.is_empty() => wasm_bindgen::JsValue::from_str(text),
                Some(_) => wasm_bindgen::JsValue::NULL,
                None => return Err(ApiError::Validation("الطلب مفيهوش موقع")),
            };
            let expected_site = site.clone();
            // الوجهة لازم تكون لسه نشطة وقت الاعتماد: الموقع ممكن يتقفل والطلب معلّق.
            statements.push((
                "UPDATE employees SET site_id = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?2
                    AND (?1 IS NULL OR EXISTS (SELECT 1 FROM sites WHERE id = ?1 AND status = 'active'))",
                vec![site, wasm_bindgen::JsValue::from_str(&employee_id)],
            ));
            // حارس: لو التحديث ما نفذش (الموقع مقفول)، المعاملة كلها ترجع ٤٠٩.
            statements.push((
                "INSERT INTO audit_log (actor_user_id)
                 SELECT NULL WHERE NOT EXISTS (
                   SELECT 1 FROM employees WHERE id = ?1 AND site_id IS ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    expected_site,
                ],
            ));
        }
        "work_time_change" => {
            let shift = payload
                .get("shift_id")
                .and_then(|value| value.as_str())
                .ok_or(ApiError::Validation("الطلب مفيهوش وردية"))?;
            statements.push((
                "UPDATE employees SET shift_id = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?2
                    AND EXISTS (SELECT 1 FROM shifts WHERE id = ?1 AND active = 1)",
                vec![
                    wasm_bindgen::JsValue::from_str(shift),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                ],
            ));
            statements.push((
                "INSERT INTO audit_log (actor_user_id)
                 SELECT NULL WHERE NOT EXISTS (
                   SELECT 1 FROM employees WHERE id = ?1 AND shift_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(shift),
                ],
            ));
        }
        "weekly_leave" => {
            let leave_request = payload
                .get("rest_day_request_id")
                .and_then(|value| value.as_str())
                .ok_or(ApiError::Validation("الطلب مش مربوط بطلب راحة"))?;
            let work_date = payload
                .get("work_date")
                .and_then(|value| value.as_str())
                .ok_or(ApiError::Validation("الطلب مفيهوش تاريخ"))?;
            let action = payload
                .get("action")
                .and_then(|value| value.as_str())
                .unwrap_or("approve");
            if action == "reject" {
                statements.push((
                    "UPDATE rest_day_requests
                        SET status = 'rejected', decided_by_user_id = ?1,
                            decided_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), decision_reason = ?2
                      WHERE id = ?3 AND status = 'pending'",
                    vec![
                        wasm_bindgen::JsValue::from_str(&actor.id),
                        match payload.get("reason").and_then(|value| value.as_str()) {
                            Some(text) => wasm_bindgen::JsValue::from_str(text),
                            None => wasm_bindgen::JsValue::NULL,
                        },
                        wasm_bindgen::JsValue::from_str(leave_request),
                    ],
                ));
            } else {
                // ١) اقفل الطلب الأول، بشرط إنه لسه معلّق وبنفس التاريخ اللي اتعمل عليه الطلب.
                statements.push((
                    "UPDATE rest_day_requests
                        SET status = 'approved', decided_by_user_id = ?1,
                            decided_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                      WHERE id = ?2 AND status = 'pending' AND effective_from = ?3",
                    vec![
                        wasm_bindgen::JsValue::from_str(&actor.id),
                        wasm_bindgen::JsValue::from_str(leave_request),
                        wasm_bindgen::JsValue::from_str(work_date),
                    ],
                ));
                // ٢) يوم الراحة بيتعمل من صف الطلب نفسه — فلو التاريخ اتغيّر مفيش صف.
                let rest_day_id = crate::parts::security::session::uuid_like()?;
                statements.push((
                    "INSERT INTO rest_days (id, employee_id, work_date, status, source, rest_day_request_id,
                                            approved_by_user_id, approved_at)
                     SELECT ?1, r.employee_id, r.effective_from, 'approved', 'request', r.id, ?2,
                            strftime('%Y-%m-%dT%H:%M:%fZ','now')
                       FROM rest_day_requests r
                      WHERE r.id = ?3 AND r.status = 'approved' AND r.effective_from = ?4",
                    vec![
                        wasm_bindgen::JsValue::from_str(&rest_day_id),
                        wasm_bindgen::JsValue::from_str(&actor.id),
                        wasm_bindgen::JsValue::from_str(leave_request),
                        wasm_bindgen::JsValue::from_str(work_date),
                    ],
                ));
            }
            // ٣) حارس: لو الطلب ما اتقفلش بالحالة والتاريخ المتفق عليهم، المعاملة كلها ترجع.
            statements.push((
                "INSERT INTO audit_log (actor_user_id)
                 SELECT NULL WHERE NOT EXISTS (
                   SELECT 1 FROM rest_day_requests
                    WHERE id = ?1 AND status = ?2 AND effective_from = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(leave_request),
                    wasm_bindgen::JsValue::from_str(if action == "reject" { "rejected" } else { "approved" }),
                    wasm_bindgen::JsValue::from_str(work_date),
                ],
            ));
        }
        "attendance_review" => {
            // نفس مسار المراجعة المباشرة بالحرف: قرار واحد، تنفيذ واحد.
            let attendance_id = payload
                .get("attendance_id")
                .and_then(|value| value.as_str())
                .ok_or(ApiError::Validation("الطلب مش مربوط ببصمة"))?;
            let db = db_for_approvals(env)?;
            let attendance = crate::parts::attendance::classify::load_attendance(&db, attendance_id).await?;
            if attendance.review_status != "pending" {
                return Err(ApiError::Conflict("البصمة دي مش في المراجعة"));
            }
            let decision = crate::parts::attendance::classify::ReviewDecision {
                action: payload.get("action").and_then(|value| value.as_str()).unwrap_or("approve"),
                reason: payload.get("reason").and_then(|value| value.as_str()),
                check_in_at: payload.get("check_in_at").and_then(|value| value.as_str()),
                shift_id: payload.get("shift_id").and_then(|value| value.as_str()),
            };
            statements.extend(
                crate::parts::attendance::classify::apply_review(&db, env, actor, &attendance, &decision).await?,
            );
        }
        // الأنواع التانية بتتنفّذ في أجزائها (مصاريف، ورديات إضافية).
        _ => {}
    }
    Ok(statements)
}

/// `POST /v1/approvals/:id/approve` — ops (أو حامل مفتاح النوع) بس، ومش طلبه هو.
pub async fn approve(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let body: DecisionBody = req.json().await.unwrap_or(DecisionBody { reason: None });
    let cfg = crate::config::Config::from_env(env);
    let inject = crate::parts::security::routes::fault(&req, &cfg, "approval_tx")?;
    decide(env, &actor, id, true, body.reason, inject).await
}

/// `POST /v1/approvals/:id/reject` — المرفوض يفضل مرفوض.
pub async fn reject(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let body: DecisionBody = req.json().await.unwrap_or(DecisionBody { reason: None });
    let cfg = crate::config::Config::from_env(env);
    let inject = crate::parts::security::routes::fault(&req, &cfg, "approval_tx")?;
    decide(env, &actor, id, false, body.reason, inject).await
}

async fn decide(
    env: &Env,
    actor: &UserRow,
    id: &str,
    approve: bool,
    reason: Option<String>,
    inject_failure: bool,
) -> Result<Response, ApiError> {
    let db = db(env)?;
    let row = bound(
        &db,
        "SELECT id, kind, status, requested_by_user_id, requested_by_role, target_employee_id,
                payload_json, decided_by_user_id, decided_at, decision_reason, created_at
           FROM approval_requests WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<RequestRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read approval"))?
    .ok_or(ApiError::NotFound)?;

    if row.status != "pending" {
        return Err(ApiError::Conflict("الطلب اتحسم قبل كده — المرفوض يفضل مرفوض"));
    }
    if row.requested_by_user_id == actor.id {
        return Err(ApiError::Forbidden("ممنوع تعتمد طلبك انت"));
    }
    // ops معاه كل مفاتيح التجاوز؛ أي حد تاني لازم يكون معاه مفتاح النوع ده.
    if !can_bypass(env, &actor, &row.kind).await? {
        return Err(ApiError::Forbidden("مفيش مفتاح اعتماد للنوع ده"));
    }

    let mut statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
    let has_apply = matches!(
        row.kind.as_str(),
        "site_transfer" | "work_time_change" | "weekly_leave" | "attendance_review"
    );
    // نوع لسه مفيش معالج ليه (مصاريف/ورديات إضافية) مايتعتمدش: مفيش «نجاح» بلا تنفيذ.
    if approve && !has_apply {
        return Err(ApiError::Conflict("النوع ده لسه مفيش معالج ليه — مينفعش يتعتمد"));
    }
    if approve {
        statements.extend(apply_request(env, &row, &actor).await?);
    }
    let applied = approve && has_apply;
    let decision = if approve { "approved" } else { "rejected" };
    statements.push((
        "UPDATE approval_requests
            SET status = ?1, decided_by_user_id = ?2, decided_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                decision_reason = ?3, applied = ?4
          WHERE id = ?5 AND status = 'pending'",
        vec![
            wasm_bindgen::JsValue::from_str(decision),
            wasm_bindgen::JsValue::from_str(&actor.id),
            match reason.as_deref() {
                Some(text) => wasm_bindgen::JsValue::from_str(text),
                None => wasm_bindgen::JsValue::NULL,
            },
            wasm_bindgen::JsValue::from_f64(if applied { 1.0 } else { 0.0 }),
            wasm_bindgen::JsValue::from_str(id),
        ],
    ));
    statements.push((
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, ?2, ?3, 'approval_request', ?4, 'pending', ?5)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&actor.role_code),
            wasm_bindgen::JsValue::from_str(if approve {
                "approval.approved"
            } else {
                "approval.rejected"
            }),
            wasm_bindgen::JsValue::from_str(id),
            wasm_bindgen::JsValue::from_str(&format!("by:{}", actor.role_code)),
        ],
    ));
    // لو حد سبقنا في نفس اللحظة، التحديث المشروط بيفشل (صفر صفوف) والحارس بيرجّع المعاملة.
    statements.push((
        "INSERT INTO audit_log (actor_user_id)
         SELECT NULL WHERE NOT EXISTS (
           SELECT 1 FROM approval_requests WHERE id = ?1 AND status = ?2 AND decided_by_user_id = ?3)",
        vec![
            wasm_bindgen::JsValue::from_str(id),
            wasm_bindgen::JsValue::from_str(decision),
            wasm_bindgen::JsValue::from_str(&actor.id),
        ],
    ));
    if inject_failure {
        // حقن عطل داخل نفس المعاملة: أي أثر جزئي (بصمة/راحة/رصيد/تدقيق) لازم يرجع كله.
        statements.push((
            "INSERT INTO audit_log (actor_user_id) VALUES (NULL)",
            Vec::new(),
        ));
    }
    run_batch_n(&db, statements)
        .await
        .map_err(|_| {
            ApiError::Conflict("الطلب ما اتنفذش: الوجهة مش نشطة أو الطلب اتحسم في نفس اللحظة")
        })?;

    http::json(
        &serde_json::json!({
            "id": id,
            "status": decision,
            "kind": row.kind,
            "decided_by_role": actor.role_code,
            "applied": applied,
        }),
        200,
    )
}

fn db_for_approvals(env: &Env) -> Result<worker::D1Database, ApiError> {
    db(env)
}

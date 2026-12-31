//! الجزء ٥ — أدوات مشتركة: الأرقام المرجعية، سطور الموافقات، الإشعارات، ونطاق المشرف العام.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::parts::security::routes::{bound, run_batch_n, UserRow};

/// الشكل الموحّد لأي جملة في معاملة: (SQL ثابت، القيم).
pub type Statement = (&'static str, Vec<wasm_bindgen::JsValue>);

pub fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

pub fn text(value: &str) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(value)
}

pub fn number(value: i64) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_f64(value as f64)
}

pub fn maybe(value: Option<&str>) -> wasm_bindgen::JsValue {
    match value {
        Some(inner) => wasm_bindgen::JsValue::from_str(inner),
        None => wasm_bindgen::JsValue::NULL,
    }
}

/// حاجز تزامن للاختبار الحتمي في بناء الاختبار بس.
///
/// بيوقف الطلب **بعد** فحص السقف المسبق (`cap_allows`) و**قبل** جملة الكتابة، لحد ما الطلبين
/// يوصلوا نقطة الوقفة. من غيره الاختبار مش بيثبت الحارس اللي جوه SQL: الخاسر ممكن يكون
/// شاف الفائز في الفحص المسبق واترفض بيه (٤٢٢)، مش لأن جملة الكتابة منعته (٤٠٩).
///
/// بيشتغل بهيدر `x-fault: cap_pause` + `x-barrier` + `x-barrier-tag`، والجدول `_test_barrier`
/// بيعمله harness الاختبار. مفيش أي أثر في الإنتاج ولا في الترحيلات.
#[cfg(feature = "fault-injection")]
pub async fn cap_barrier(req: &Request, env: &Env, db: &worker::D1Database) -> Result<(), ApiError> {
    crate::parts::security::routes::barrier(req, env, db, "cap_pause").await
}

/// رقم مرجعي فريد لكل حركة وكل خطوة: بادئة + ١٠ حروف من معرّف عشوائي.
pub fn reference(prefix: &str) -> Result<String, ApiError> {
    let id = crate::parts::security::session::uuid_like()?;
    let compact: String = id.chars().filter(|character| *character != '-').take(10).collect();
    Ok(format!("{prefix}-{}", compact.to_uppercase()))
}

/// تاريخ اليوم بتوقيت القاهرة — نفس مصدر الجزء ٤، مفيش توقيت جهاز.
pub fn today_cairo() -> Result<String, ApiError> {
    crate::parts::attendance::leaves::today_cairo()
}

pub fn month_of(date: &str) -> &str {
    &date[..7.min(date.len())]
}

pub fn valid_date(value: &str) -> bool {
    value.len() == 10 && crate::parts::time::cairo::parse_local(value).is_some()
}

#[derive(Deserialize)]
pub struct EmployeeRow {
    pub id: String,
    pub status: String,
    pub site_id: Option<String>,
    pub supervisor_id: Option<String>,
}

pub async fn employee(db: &worker::D1Database, id: &str) -> Result<EmployeeRow, ApiError> {
    bound(
        db,
        "SELECT id, status, site_id, supervisor_id FROM employees WHERE id = ?1",
        &[text(id)],
    )?
    .first::<EmployeeRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .ok_or(ApiError::NotFound)
}

/// المشرف العام بيتعامل مع موظفينه بس (`employees.supervisor_id`).
pub fn gs_owns(actor: &UserRow, employee: &EmployeeRow) -> bool {
    match (actor.role_code.as_str(), actor.employee_id.as_deref()) {
        ("gs", Some(own)) => employee.supervisor_id.as_deref() == Some(own),
        _ => false,
    }
}

#[derive(Deserialize)]
struct IdRow {
    id: String,
}

/// حساب المستخدم بتاع الموظف (لو عنده حساب) — الإشعارات بتروح للحساب مش للملف.
pub async fn employee_user_id(
    db: &worker::D1Database,
    employee_id: &str,
) -> Result<Option<String>, ApiError> {
    Ok(bound(
        db,
        "SELECT id FROM users WHERE employee_id = ?1 ORDER BY created_at ASC LIMIT 1",
        &[text(employee_id)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee user"))?
    .map(|row| row.id))
}

/// حساب المستخدم بتاع المشرف العام المسؤول عن الموظف.
pub async fn supervisor_user_id(
    db: &worker::D1Database,
    employee: &EmployeeRow,
) -> Result<Option<String>, ApiError> {
    let Some(supervisor) = employee.supervisor_id.as_deref() else {
        return Ok(None);
    };
    employee_user_id(db, supervisor).await
}

#[derive(Deserialize)]
struct StatusRow {
    status: String,
}

/// الشهر المقفول ما يتكتبش فيه (الجزء ٧ بيملك القفل، والجزء ٥ بيحترمه من دلوقتي).
pub async fn ensure_month_open(db: &worker::D1Database, date: &str) -> Result<(), ApiError> {
    let month = month_of(date).to_string();
    let row = bound(
        db,
        "SELECT status FROM payroll_months WHERE month = ?1",
        &[text(&month)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read month status"))?;
    if let Some(row) = row {
        if row.status != "open" {
            return Err(ApiError::Conflict("الشهر ده مقفول — مينفعش تتسجل فيه حركة"));
        }
    }
    Ok(())
}

/// سطر موافقة: مين عمل إيه وامتى وبأي رقم مرجعي.
pub fn step_statement(
    entity_type: &str,
    entity_id: &str,
    step: &str,
    decision: &str,
    actor: Option<&UserRow>,
    reason: Option<&str>,
) -> Result<Statement, ApiError> {
    let id = crate::parts::security::session::uuid_like()?;
    let reference = reference("APV")?;
    Ok((
        "INSERT INTO approvals (id, entity_type, entity_id, step, decision, actor_user_id, actor_role, reason, reference)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        vec![
            text(&id),
            text(entity_type),
            text(entity_id),
            text(step),
            text(decision),
            maybe(actor.map(|row| row.id.as_str())),
            maybe(actor.map(|row| row.role_code.as_str())),
            maybe(reason),
            text(&reference),
        ],
    ))
}

/// إشعار لحساب واحد. `dedupe_key` بيمنع تكرار نفس الإشعار لنفس السبب.
pub fn notify_user(
    user_id: &str,
    employee_id: Option<&str>,
    kind: &str,
    title: &str,
    body: &str,
    data: serde_json::Value,
    dedupe_key: &str,
) -> Result<Statement, ApiError> {
    let id = crate::parts::security::session::uuid_like()?;
    Ok((
        "INSERT INTO notifications (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(dedupe_key) DO NOTHING",
        vec![
            text(&id),
            text(user_id),
            maybe(employee_id),
            text(kind),
            text(title),
            text(body),
            text(&data.to_string()),
            text(dedupe_key),
        ],
    ))
}

/// إشعار لكل حسابات الأدوار المطلوبة.
///
/// الأدوار بتتحط في SQL كنص ثابت (`'ops'` أو `'ops','deputy'`) لأنها أسماء أدوار معروفة في
/// الكود، مش قيمة جاية من العميل — ربطها كـ`?` كان بيرجّع صفر صفوف.
pub fn notify_roles(
    roles: &str,
    employee_id: Option<&str>,
    kind: &str,
    title: &str,
    body: &str,
    data: serde_json::Value,
    dedupe_prefix: &str,
) -> Result<Statement, ApiError> {
    let sql: &'static str = match roles {
        "ops,deputy" => {
            "INSERT INTO notifications (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key)
             SELECT lower(hex(randomblob(16))), u.id, ?1, ?2, ?3, ?4, ?5, ?6 || u.id
               FROM users u JOIN roles r ON r.id = u.role_id
              WHERE r.code IN ('ops','deputy') AND u.status = 'active'
             ON CONFLICT(dedupe_key) DO NOTHING"
        }
        _ => {
            "INSERT INTO notifications (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key)
             SELECT lower(hex(randomblob(16))), u.id, ?1, ?2, ?3, ?4, ?5, ?6 || u.id
               FROM users u JOIN roles r ON r.id = u.role_id
              WHERE r.code = 'ops' AND u.status = 'active'
             ON CONFLICT(dedupe_key) DO NOTHING"
        }
    };
    Ok((
        sql,
        vec![
            maybe(employee_id),
            text(kind),
            text(title),
            text(body),
            text(&data.to_string()),
            text(dedupe_prefix),
        ],
    ))
}

/// سطر تدقيق موحّد.
/// حارس التعارض: بيتكتب في نفس الـbatch بعد الجملة الحرجة. لو الجملة ما غيّرتش أي صف
/// (شهر مقفول، حالة اتغيرت، مبلغ اتعدل في النص) بيسجل صف تدقيق بدل ما يفشل بـ500 —
/// `audit_log.action` و`entity_type` عندهم NOT NULL، فالسطر القديم كان بيرمي
/// `NOT NULL constraint failed: audit_log.action` ويحوّل التعارض لخطأ داخلي.
#[allow(dead_code)]
pub fn conflict_guard(action: &str, entity_type: &str) -> (&'static str, Vec<wasm_bindgen::JsValue>) {
    (
        "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, ?1, ?2 WHERE changes() = 0",
        vec![text(action), text(entity_type)],
    )
}

/// بيتأكد إن الجملة الحرجة أثّرت على صف واحد على الأقل؛ غير كده 409 صريح.
pub fn ensure_applied(changed: &[u32], message: &'static str) -> Result<(), ApiError> {
    if changed.first().copied().unwrap_or(0) == 0 {
        return Err(ApiError::Conflict(message));
    }
    Ok(())
}

pub fn audit(
    actor: &UserRow,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    old_value: &str,
    new_value: &str,
) -> Statement {
    (
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        vec![
            text(&actor.id),
            text(&actor.role_code),
            text(action),
            text(entity_type),
            text(entity_id),
            text(old_value),
            text(new_value),
        ],
    )
}

//! الجزء ٥ — المكافآت.
//!
//! القواعد (٢٤ و٢٨ ديسمبر ٢٠٢٦):
//! - المكافأة يدخلها مدير التشغيل ونائب المدير العام بس، والمشرف العام مالوش صلاحية.
//! - بسبب مكتوب إلزامي، ومن غير سقف.
//! - بتتحسب في شهر تاريخها، وما بتتحذفش أبدًا: بتتلغي بسبب.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{authenticate, bound, permissions_of, run_batch_n};

use super::common::{
    audit, db, employee, employee_user_id, ensure_month_open, maybe, notify_roles, notify_user, number,
    reference, step_statement, text, today_cairo, valid_date, Statement,
};

const MAX_AMOUNT_PIASTERS: i64 = 10_000_000;

#[derive(Deserialize, serde::Serialize)]
pub struct BonusRow {
    pub id: String,
    pub employee_id: String,
    pub employee_name: Option<String>,
    pub amount_piasters: i64,
    pub work_date: String,
    pub reason: String,
    pub status: String,
    pub reference: Option<String>,
    pub created_by_user_id: Option<String>,
    pub created_at: String,
    pub cancel_reason: Option<String>,
}

const COLUMNS: &str = "b.id, b.employee_id, NULL AS employee_name, b.amount_piasters, b.work_date,
     b.reason, b.status, b.reference, b.created_by_user_id, b.created_at, b.cancel_reason";

const LIST_COLUMNS: &str = "b.id, b.employee_id, m.name_ar AS employee_name, b.amount_piasters, b.work_date,
     b.reason, b.status, b.reference, b.created_by_user_id, b.created_at, b.cancel_reason";

async fn load(db: &worker::D1Database, id: &str) -> Result<BonusRow, ApiError> {
    bound(
        db,
        &format!("SELECT {COLUMNS} FROM bonuses b WHERE b.id = ?1"),
        &[text(id)],
    )?
    .first::<BonusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read bonus"))?
    .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct CreateBody {
    employee_id: String,
    amount_piasters: i64,
    work_date: Option<String>,
    reason: String,
}

/// `POST /v1/bonuses` — مكافأة بسبب.
pub async fn create(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "bonuses.create").await?;
    let body: CreateBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات المكافأة غير صحيحة"))?;
    let db = db(env)?;
    let today = today_cairo()?;
    let date = body.work_date.clone().unwrap_or_else(|| today.clone());
    if !valid_date(&date) {
        return Err(ApiError::Validation("التاريخ غير صالح"));
    }
    if date > today {
        return Err(ApiError::Validation("مينفعش تسجل مكافأة بتاريخ في المستقبل"));
    }
    let reason = body.reason.trim().to_string();
    if reason.chars().count() < 3 {
        return Err(ApiError::Validation("المكافأة محتاجة سبب مكتوب"));
    }
    if body.amount_piasters <= 0 || body.amount_piasters > MAX_AMOUNT_PIASTERS {
        return Err(ApiError::Validation("المبلغ لازم يكون أكبر من صفر وأقل من ١٠٠ ألف جنيه"));
    }
    let employee = employee(&db, &body.employee_id).await?;
    if employee.status != "active" {
        return Err(ApiError::Forbidden("الموظف مش على رأس العمل"));
    }
    ensure_month_open(&db, &date).await?;

    let id = crate::parts::security::session::uuid_like()?;
    let reference = reference("BON")?;
    let mut statements: Vec<Statement> = vec![
        (
            // بند ١٠: شرط «الشهر مفتوح» جوه جملة الإدخال نفسها، مش قراءة منفصلة قبلها.
            "INSERT INTO bonuses (id, employee_id, amount_piasters, work_date, reason, status,
                                  created_by_user_id, reference)
             SELECT ?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7
              WHERE NOT EXISTS (SELECT 1 FROM payroll_months m
                                 WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
            vec![
                text(&id),
                text(&body.employee_id),
                number(body.amount_piasters),
                text(&date),
                text(&reason),
                text(&actor.id),
                text(&reference),
            ],
        ),
        (
            // حارس التعارض: action وentity_type عندهم NOT NULL — السطر القديم كان بيرمي 500.
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
             SELECT NULL, 'bonus.create_conflict', 'bonus', ?1 WHERE changes() = 0",
            vec![text(&id)],
        ),
        step_statement("bonus", &id, "requested", "open", Some(&actor), None)?,
        step_statement("bonus", &id, "approved", "approved", Some(&actor), None)?,
        audit(&actor, "bonus.added", "bonus", &id, "none", &format!("amount:{}", body.amount_piasters)),
    ];
    if let Some(user) = employee_user_id(&db, &body.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&body.employee_id),
            "bonus_added",
            "اتضافت لك مكافأة",
            &format!("مكافأة بقيمة {} قرش — {}", body.amount_piasters, reason),
            serde_json::json!({ "bonus_id": id }),
            &format!("bonus_added:{id}"),
        )?);
    }
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Internal("failed to add bonus"))?;

    http::json(
        &serde_json::json!({
            "id": id,
            "employee_id": body.employee_id,
            "amount_piasters": body.amount_piasters,
            "work_date": date,
            "status": "active",
            "reference": reference,
        }),
        201,
    )
}

#[derive(Deserialize)]
struct ReasonBody {
    #[serde(default)]
    reason: Option<String>,
}

/// `POST /v1/bonuses/:id/cancel` — إلغاء بسبب، وما بتتمسحش.
pub async fn cancel(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "bonuses.cancel").await?;
    let body: ReasonBody = req.json().await.unwrap_or(ReasonBody { reason: None });
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(ApiError::Validation("الإلغاء محتاج سبب"))?
        .to_string();
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.status != "active" {
        return Err(ApiError::Conflict("المكافأة ملغية بالفعل"));
    }
    ensure_month_open(&db, &row.work_date).await?;

    // نقطة وقفة للاختبار: بين الفحص المسبق وجملة الإلغاء (بند ١٠).
    #[cfg(feature = "fault-injection")]
    crate::parts::money::common::cap_barrier(&req, env, &db).await?;

    let mut statements: Vec<Statement> = vec![
        (
            // بند ١٠ (حكم المراجع): شرط الشهر المفتوح جوه جملة الإلغاء نفسها.
            "UPDATE bonuses
                SET status = 'cancelled', cancelled_by_user_id = ?1,
                    cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
              WHERE id = ?3 AND status = 'active'
                AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                 WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
            vec![text(&actor.id), text(&reason), text(id), text(&row.work_date)],
        ),
        (
            // حارس التعارض: action وentity_type عندهم NOT NULL — السطر القديم كان بيرمي 500.
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
             SELECT NULL, 'bonus.cancel_conflict', 'bonus', ?1 WHERE changes() = 0",
            vec![text(id)],
        ),
        step_statement("bonus", id, "cancelled", "cancelled", Some(&actor), Some(&reason))?,
        audit(&actor, "bonus.cancelled", "bonus", id, "active", "cancelled"),
    ];
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "bonus_cancelled",
            "مكافأة اتلغت",
            &format!("سبب الإلغاء: {reason}"),
            serde_json::json!({ "bonus_id": id }),
            &format!("bonus_cancelled:{id}"),
        )?);
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("المكافأة اتحسمت في نفس اللحظة"))?;
    // 0 صف متأثر معناها الشهر اتقفل بعد الفحص المسبق ⇒ 409، مش نجاح كاذب.
    if changed.first().copied().unwrap_or(0) == 0 {
        return Err(ApiError::Conflict("المكافأة اتحسمت في نفس اللحظة أو الشهر مقفول"));
    }

    http::json(&serde_json::json!({ "id": id, "status": "cancelled" }), 200)
}

/// `GET /v1/bonuses` — مدير التشغيل ونائب المدير الكل، والمشرف موظفينه، والموظف مكافآته.
pub async fn list(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let db = db(env)?;
    let url = req.url().map_err(|_| ApiError::Internal("failed to read query"))?;
    let pairs: std::collections::BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    let month = pairs.get("month").cloned().unwrap_or_default();

    let mut sql = format!(
        "SELECT {LIST_COLUMNS} FROM bonuses b JOIN employees m ON m.id = b.employee_id WHERE 1 = 1"
    );
    let mut values: Vec<wasm_bindgen::JsValue> = Vec::new();
    // H-02: رؤية الكل بمفتاح العرض + نطاق مدير التشغيل/النائب — مش بمفتاح الإنشاء.
    let see_all = permissions.iter().any(|key| key == "bonuses.view")
        && matches!(actor.role_code.as_str(), "ops" | "deputy");
    if !see_all {
        if actor.role_code == "gs" {
            sql.push_str(" AND m.supervisor_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        } else {
            sql.push_str(" AND b.employee_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        }
    }
    if month.len() == 7 {
        sql.push_str(&format!(" AND substr(b.work_date, 1, 7) = ?{}", values.len() + 1));
        values.push(text(&month));
    }
    sql.push_str(" ORDER BY b.created_at DESC LIMIT 200");

    let rows = bound(&db, &sql, &values)?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read bonuses"))?
        .results::<BonusRow>()
        .map_err(|_| ApiError::Internal("failed to read bonuses"))?;
    let _ = notify_roles; // الإشعارات بتتبعت من مسار الإنشاء والإلغاء.
    http::json(&serde_json::json!({ "bonuses": rows }), 200)
}

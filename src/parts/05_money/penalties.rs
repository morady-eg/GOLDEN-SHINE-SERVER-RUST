//! الجزء ٥ — الجزاءات وكتالوجها.
//!
//! القواعد (٢٣ و٢٤ و٢٨ ديسمبر ٢٠٢٦):
//! - الكتالوج **بالأيام** (`days_milli`: ألف من اليوم، نص يوم = ٥٠٠)، والمبلغ بيتحسب
//!   وقت التوقيع = أيام × (الأساسي ÷ ٣٠) ويثبت على صف الجزاء (قرار ٣١).
//! - الجزاء بيتسجل نشط، وبيتلغي بسبب، وما بيتحذفش أبدًا، ومفيش حالة «معلق».
//! - نفس نوع الجزاء ما يتكررش لنفس الموظف في نفس اليوم (`penalties.max_same_type_per_day`).
//! - جزاء المشرف العام بيتسجل نشط بس **ما بيتخصمش** غير لما مدير التشغيل يعتمده.
//! - إلغاء جزاء من المشرف = طلب لمدير التشغيل، مش إلغاء.
//! - الجزاء بيدخل في «إجمالي اللي عليه» اللي بيتقارن بأرضية الصافي.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::money::common::ensure_applied;
use crate::parts::attendance::settings::int_setting_checked;
use crate::parts::security::routes::{authenticate, bound, permissions_of, run_batch_n};

use super::cap;
use super::common::{
    audit, db, employee, employee_user_id, ensure_month_open, gs_owns, maybe, month_of, notify_roles,
    notify_user, number, reference, step_statement, text, today_cairo, valid_date, Statement,
};

const MAX_DAYS_MILLI: i64 = 30_000;

#[derive(Deserialize, serde::Serialize)]
pub struct CatalogRow {
    pub id: String,
    pub name_ar: String,
    pub days_milli: i64,
    pub active: i64,
}

/// `GET /v1/penalty-catalog` — الكتالوج (بيانات، مش إعداد).
pub async fn list_catalog(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let _actor = crate::parts::security::routes::require(req, env, "penalties.view").await?;
    let db = db(env)?;
    let rows = bound(
        &db,
        "SELECT id, name_ar, days_milli, active FROM penalty_catalog ORDER BY name_ar",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read penalty catalog"))?
    .results::<CatalogRow>()
    .map_err(|_| ApiError::Internal("failed to read penalty catalog"))?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.id,
                "name_ar": row.name_ar,
                "days": row.days_milli as f64 / 1000.0,
                "days_milli": row.days_milli,
                "active": row.active == 1,
            })
        })
        .collect();
    http::json(&serde_json::json!({ "items": items }), 200)
}

#[derive(Deserialize)]
struct CatalogBody {
    name_ar: String,
    days: f64,
}

fn days_to_milli(days: f64) -> Result<i64, ApiError> {
    if !days.is_finite() || days <= 0.0 {
        return Err(ApiError::Validation("أيام الجزاء لازم تكون أكبر من صفر"));
    }
    let milli = (days * 1000.0).round() as i64;
    if milli <= 0 || milli > MAX_DAYS_MILLI {
        return Err(ApiError::Validation("أيام الجزاء خارج النطاق المسموح"));
    }
    Ok(milli)
}

/// `POST /v1/penalty-catalog` — بند جديد بالأيام.
pub async fn create_catalog(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "penalties.catalog.edit").await?;
    let body: CatalogBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات البند غير صحيحة"))?;
    let name = body.name_ar.trim().to_string();
    if name.chars().count() < 2 || name.chars().count() > 80 {
        return Err(ApiError::Validation("اسم البند لازم يكون بين حرفين و٨٠ حرف"));
    }
    let days_milli = days_to_milli(body.days)?;
    let db = db(env)?;
    let id = crate::parts::security::session::uuid_like()?;
    let today = today_cairo()?;
    let history_id = crate::parts::security::session::uuid_like()?;
    let statements: Vec<Statement> = vec![
        (
            "INSERT INTO penalty_catalog (id, name_ar, days_milli, active, created_by_user_id)
             VALUES (?1, ?2, ?3, 1, ?4)",
            vec![text(&id), text(&name), number(days_milli), text(&actor.id)],
        ),
        (
            "INSERT INTO penalty_catalog_history (id, catalog_id, days_milli, effective_from, changed_by_user_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            vec![text(&history_id), text(&id), number(days_milli), text(&today), text(&actor.id)],
        ),
        audit(&actor, "penalty_catalog.created", "penalty_catalog", &id, "none", &format!("days_milli:{days_milli}")),
    ];
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("فيه بند بالاسم ده بالفعل"))?;
    ensure_applied(&changed, "فيه بند بالاسم ده بالفعل")?;

    http::json(
        &serde_json::json!({ "id": id, "name_ar": name, "days": days_milli as f64 / 1000.0, "active": true }),
        201,
    )
}

#[derive(Deserialize)]
struct CatalogPatch {
    #[serde(default)]
    days: Option<f64>,
    #[serde(default)]
    active: Option<bool>,
}

/// `PATCH /v1/penalty-catalog/:id` — تعديل القيمة أو الإيقاف/التشغيل (تعديل القيمة بيفتح سطر تاريخ).
pub async fn patch_catalog(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "penalties.catalog.edit").await?;
    let body: CatalogPatch = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات البند غير صحيحة"))?;
    if body.days.is_none() && body.active.is_none() {
        return Err(ApiError::Validation("مفيش حاجة تتعدل"));
    }
    let db = db(env)?;
    #[derive(Deserialize)]
    struct Row {
        days_milli: i64,
        active: i64,
    }
    let current = bound(
        &db,
        "SELECT days_milli, active FROM penalty_catalog WHERE id = ?1",
        &[text(id)],
    )?
    .first::<Row>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read penalty catalog"))?
    .ok_or(ApiError::NotFound)?;

    let days_milli = match body.days {
        Some(value) => days_to_milli(value)?,
        None => current.days_milli,
    };
    let active = match body.active {
        Some(value) => i64::from(value),
        None => current.active,
    };
    let today = today_cairo()?;
    let mut statements: Vec<Statement> = vec![(
        "UPDATE penalty_catalog
            SET days_milli = ?1, active = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                updated_by_user_id = ?3
          WHERE id = ?4",
        vec![number(days_milli), number(active), text(&actor.id), text(id)],
    )];
    if days_milli != current.days_milli {
        let history_id = crate::parts::security::session::uuid_like()?;
        statements.push((
            "INSERT INTO penalty_catalog_history (id, catalog_id, days_milli, effective_from, changed_by_user_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            vec![text(&history_id), text(id), number(days_milli), text(&today), text(&actor.id)],
        ));
    }
    statements.push(audit(
        &actor,
        "penalty_catalog.updated",
        "penalty_catalog",
        id,
        &format!("days_milli:{},active:{}", current.days_milli, current.active),
        &format!("days_milli:{days_milli},active:{active}"),
    ));
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Internal("failed to update penalty catalog"))?;
    ensure_applied(&changed, "failed to update penalty catalog")?;
        ensure_applied(&changed, "الجزاء اتغير أو الشهر مقفول — العملية مرفوضة")?;

    http::json(
        &serde_json::json!({
            "id": id,
            "days": days_milli as f64 / 1000.0,
            "days_milli": days_milli,
            "active": active == 1,
        }),
        200,
    )
}

#[derive(Deserialize, serde::Serialize)]
pub struct PenaltyRow {
    pub id: String,
    pub employee_id: String,
    pub employee_name: Option<String>,
    pub catalog_id: String,
    pub amount_piasters: i64,
    pub work_date: String,
    pub reason: String,
    pub status: String,
    pub ops_approval_status: String,
    pub reference: Option<String>,
    pub created_by_user_id: Option<String>,
    pub created_at: String,
    pub cancel_reason: Option<String>,
    pub cancel_requested_by_user_id: Option<String>,
    pub cancel_requested_at: Option<String>,
    pub cancel_request_reason: Option<String>,
    pub cancel_decision_reason: Option<String>,
}

const COLUMNS: &str = "p.id, p.employee_id, NULL AS employee_name, p.catalog_id, p.amount_piasters,
     p.work_date, p.reason, p.status, p.ops_approval_status, p.reference, p.created_by_user_id,
     p.created_at, p.cancel_reason, p.cancel_requested_by_user_id, p.cancel_requested_at,
     p.cancel_request_reason, p.cancel_decision_reason";

const LIST_COLUMNS: &str = "p.id, p.employee_id, m.name_ar AS employee_name, p.catalog_id, p.amount_piasters,
     p.work_date, p.reason, p.status, p.ops_approval_status, p.reference, p.created_by_user_id,
     p.created_at, p.cancel_reason, p.cancel_requested_by_user_id, p.cancel_requested_at,
     p.cancel_request_reason, p.cancel_decision_reason";

async fn load(db: &worker::D1Database, id: &str) -> Result<PenaltyRow, ApiError> {
    bound(
        db,
        &format!("SELECT {COLUMNS} FROM penalties p WHERE p.id = ?1"),
        &[text(id)],
    )?
    .first::<PenaltyRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read penalty"))?
    .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct SignBody {
    employee_id: String,
    catalog_id: String,
    #[serde(default)]
    work_date: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

/// `POST /v1/penalties` — توقيع جزاء من الكتالوج.
pub async fn sign(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "penalties.create").await?;
    let body: SignBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الجزاء غير صحيحة"))?;
    let db = db(env)?;
    let today = today_cairo()?;
    let date = body.work_date.clone().unwrap_or_else(|| today.clone());
    if !valid_date(&date) {
        return Err(ApiError::Validation("التاريخ غير صالح"));
    }
    if date > today {
        return Err(ApiError::Validation("مينفعش تسجل جزاء بتاريخ في المستقبل"));
    }
    let employee = employee(&db, &body.employee_id).await?;
    if actor.role_code == "gs" {
        if !gs_owns(&actor, &employee) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
        if !permissions_of(env, &actor.id).await?.iter().any(|key| key == "penalties.apply.team") {
            return Err(ApiError::Forbidden("مش معاك صلاحية توقيع جزاء على موظفينك"));
        }
    }
    ensure_month_open(&db, &date).await?;

    #[derive(Deserialize)]
    struct CatalogDays {
        days_milli: i64,
        active: i64,
    }
    let catalog = bound(
        &db,
        "SELECT days_milli, active FROM penalty_catalog WHERE id = ?1",
        &[text(&body.catalog_id)],
    )?
    .first::<CatalogDays>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read penalty catalog"))?
    .ok_or(ApiError::Validation("بند الجزاء غير موجود"))?;
    if catalog.active == 0 {
        return Err(ApiError::Validation("بند الجزاء متوقف"));
    }

    let Some(basic) = cap::basic_salary(&db, &body.employee_id, &date).await? else {
        return Err(ApiError::Validation("ملف الموظف مفيهوش أساسي"));
    };
    // المبلغ بيتحسب وقت التوقيع ويثبت: أيام × (الأساسي ÷ ٣٠)، بتقريب واحد.
    let amount = (catalog.days_milli * basic + 15_000) / 30_000;
    if amount <= 0 {
        return Err(ApiError::Validation("مبلغ الجزاء لازم يكون أكبر من صفر"));
    }
    let month = month_of(&date).to_string();
    if !cap::cap_allows(&db, amount, &body.employee_id, &month, None, None, &date).await? {
        return Err(ApiError::Validation("تم الوصول للحد الأقصى"));
    }
    #[cfg(feature = "fault-injection")]
    super::common::cap_barrier(&req, env, &db).await?;
    let limit = int_setting_checked(env, "penalties.max_same_type_per_day").await?;
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "جزاء من كتالوج الجزاءات".to_string());

    let ops_approval = if actor.role_code == "ops" || actor.role_code == "deputy" {
        "not_required"
    } else {
        "pending"
    };
    let id = crate::parts::security::session::uuid_like()?;
    let reference = reference("PEN")?;
    let month = month_of(&date).to_string();

    let mut statements: Vec<Statement> = vec![(
        concat!(
            "INSERT INTO penalties (id, employee_id, catalog_id, amount_piasters, work_date, reason, status,
                                    created_by_user_id, reference, ops_approval_status)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, 'active', ?7, ?8, ?9
              WHERE (SELECT count(*) FROM penalties
                      WHERE employee_id = ?2 AND catalog_id = ?3 AND work_date = ?5) < ?10
                AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                 WHERE m.month = substr(?5, 1, 7) AND m.status <> 'open')
                AND ",
            crate::cap_sql!(11)
        ),
        {
            let mut values: Vec<wasm_bindgen::JsValue> = vec![
                text(&id),
                text(&body.employee_id),
                text(&body.catalog_id),
                number(amount),
                text(&date),
                text(&reason),
                text(&actor.id),
                text(&reference),
                text(ops_approval),
                number(limit),
            ];
            values.extend(cap::cap_values(amount, &body.employee_id, &month, None, None, &date));
            values
        },
    )];
    statements.push((
        "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'penalties.sign_conflict', 'penalty' WHERE changes() = 0",
        Vec::new(),
    ));
    statements.push(step_statement("penalty", &id, "requested", "open", Some(&actor), None)?);
    if ops_approval == "not_required" {
        statements.push(step_statement("penalty", &id, "approved", "approved", Some(&actor), None)?);
    }
    statements.push(audit(
        &actor,
        "penalty.signed",
        "penalty",
        &id,
        "none",
        &format!("amount:{amount}"),
    ));
    if ops_approval == "pending" {
        statements.push(notify_roles(
            "ops",
            Some(&body.employee_id),
            "penalty_pending_approval",
            "جزاء مستني اعتمادك",
            "المشرف العام سجل جزاء، ومش بيتخصم غير باعتمادك",
            serde_json::json!({ "penalty_id": id, "amount_piasters": amount }),
            &format!("penalty_pending:{id}:"),
        )?);
    }
    if let Some(user) = employee_user_id(&db, &body.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&body.employee_id),
            "penalty_signed",
            "اتسجل جزاء",
            &format!("جزاء بقيمة {} قرش — {}", amount, reason),
            serde_json::json!({ "penalty_id": id, "amount_piasters": amount }),
            &format!("penalty_signed:{id}"),
        )?);
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("نفس نوع الجزاء اتسجل للموظف في نفس اليوم أو تم الوصول للحد الأقصى"))?;
    ensure_applied(&changed, "نفس نوع الجزاء اتسجل للموظف في نفس اليوم أو تم الوصول للحد الأقصى")?;

    http::json(
        &serde_json::json!({
            "id": id,
            "employee_id": body.employee_id,
            "amount_piasters": amount,
            "work_date": date,
            "status": "active",
            "ops_approval_status": ops_approval,
            "reference": reference,
        }),
        201,
    )
}

/// `POST /v1/penalties/:id/approve` — اعتماد مدير التشغيل لجزاء المشرف.
pub async fn approve(req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    if !permissions.iter().any(|key| key == "penalties.cancel") {
        return Err(ApiError::Forbidden("اعتماد جزاء المشرف لمدير التشغيل بس"));
    }
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.ops_approval_status != "pending" {
        return Err(ApiError::Conflict("الجزاء ده مش مستني اعتماد"));
    }
    // بند ٣٥: ممنوع اللي أنشأ الجزاء يعتمده بنفسه — نفس القاعدة المطبقة على المصاريف
    // والورديات الإضافية. الاعتماد لازم ييجي من حساب تاني.
    if row.created_by_user_id.as_deref() == Some(actor.id.as_str()) {
        return Err(ApiError::Forbidden("ممنوع تعتمد جزاء انت اللي أنشأته"));
    }
    if row.status != "active" {
        return Err(ApiError::Conflict("الجزاء ملغي"));
    }
    ensure_month_open(&db, &row.work_date).await?;
    if cap::basic_salary(&db, &row.employee_id, &row.work_date).await?.is_none() {
        return Err(ApiError::Validation("ملف الموظف مفيهوش أساسي"));
    }
    let month = month_of(&row.work_date).to_string();

    let mut statements: Vec<Statement> = vec![
        (
            concat!(
                "UPDATE penalties
                    SET ops_approval_status = 'approved', ops_approved_by_user_id = ?1,
                        ops_approved_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?2 AND ops_approval_status = 'pending' AND status = 'active'
                    AND ",
                crate::cap_sql!(3)
            ),
            {
                let mut values: Vec<wasm_bindgen::JsValue> = vec![text(&actor.id), text(id)];
                values.extend(cap::cap_values(
                    row.amount_piasters,
                    &row.employee_id,
                    &month,
                    None,
                    Some(id),
                    &row.work_date,
                ));
                values
            },
        ),
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'penalties.approve_conflict', 'penalty' WHERE changes() = 0",
            Vec::new(),
        ),
        step_statement("penalty", id, "approved", "approved", Some(&actor), None)?,
        audit(&actor, "penalty.approved", "penalty", id, "pending", "approved"),
    ];
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "penalty_approved",
            "جزاء اتعتمد",
            "الجزاء اتعتمد وبيتخصم من مرتب الشهر",
            serde_json::json!({ "penalty_id": id }),
            &format!("penalty_approved:{id}"),
        )?);
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("الجزاء اتحسم في نفس اللحظة"))?;
    ensure_applied(&changed, "الجزاء اتحسم في نفس اللحظة")?;

    http::json(&serde_json::json!({ "id": id, "ops_approval_status": "approved" }), 200)
}

#[derive(Deserialize)]
struct ReasonBody {
    #[serde(default)]
    reason: Option<String>,
}

/// `POST /v1/penalties/:id/cancel` — ops يلغي بسبب، والمشرف يطلب إلغاء.
pub async fn cancel(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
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
        return Err(ApiError::Conflict("الجزاء ملغي بالفعل"));
    }
    ensure_month_open(&db, &row.work_date).await?;

    if permissions.iter().any(|key| key == "penalties.cancel") {
        let mut statements: Vec<Statement> = vec![
            (
                "UPDATE penalties
                    SET status = 'cancelled', cancelled_by_user_id = ?1,
                        cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
                  WHERE id = ?3 AND status = 'active'",
                vec![text(&actor.id), text(&reason), text(id)],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'penalties.cancel_conflict', 'penalty' WHERE changes() = 0",
                Vec::new(),
            ),
            step_statement("penalty", id, "cancelled", "cancelled", Some(&actor), Some(&reason))?,
            audit(&actor, "penalty.cancelled", "penalty", id, "active", "cancelled"),
        ];
        if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
            statements.push(notify_user(
                &user,
                Some(&row.employee_id),
                "penalty_cancelled",
                "جزاء اتلغى",
                &format!("سبب الإلغاء: {reason}"),
                serde_json::json!({ "penalty_id": id }),
                &format!("penalty_cancelled:{id}"),
            )?);
        }
        let changed = run_batch_n(&db, statements)
            .await
            .map_err(|_| ApiError::Conflict("الجزاء اتحسم في نفس اللحظة"))?;
        ensure_applied(&changed, "الجزاء اتحسم في نفس اللحظة")?;
        return http::json(&serde_json::json!({ "id": id, "status": "cancelled" }), 200);
    }

    // المشرف العام: طلب إلغاء لمدير التشغيل، والجزاء بيفضل نشط لحد ما يتقرر.
    if !permissions.iter().any(|key| key == "penalties.create") {
        return Err(ApiError::Forbidden("مش معاك صلاحية طلب إلغاء الجزاء"));
    }
    let employee = employee(&db, &row.employee_id).await?;
    if !gs_owns(&actor, &employee) {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }
    let statements: Vec<Statement> = vec![
        (
            "UPDATE penalties
                SET cancel_requested_by_user_id = ?1,
                    cancel_requested_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                    cancel_request_reason = ?2
              WHERE id = ?3 AND status = 'active' AND cancel_requested_at IS NULL",
            vec![text(&actor.id), text(&reason), text(id)],
        ),
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'penalties.cancel_conflict', 'penalty' WHERE changes() = 0",
            Vec::new(),
        ),
        notify_roles(
            "ops",
            Some(&row.employee_id),
            "penalty_cancel_requested",
            "طلب إلغاء جزاء",
            &format!("المشرف العام طلب إلغاء جزاء: {reason}"),
            serde_json::json!({ "penalty_id": id }),
            &format!("penalty_cancel_requested:{id}:"),
        )?,
    ];
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("فيه طلب إلغاء للجزاء ده بالفعل"))?;
    ensure_applied(&changed, "فيه طلب إلغاء للجزاء ده بالفعل")?;

    http::json(
        &serde_json::json!({ "id": id, "status": "active", "cancel_requested": true }),
        202,
    )
}

/// `GET /v1/penalties` — نفس نطاق المصاريف.
pub async fn list(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let db = db(env)?;
    let url = req.url().map_err(|_| ApiError::Internal("failed to read query"))?;
    let pairs: std::collections::BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    let month = pairs.get("month").cloned().unwrap_or_default();

    let mut sql = format!(
        "SELECT {LIST_COLUMNS} FROM penalties p JOIN employees m ON m.id = p.employee_id WHERE 1 = 1"
    );
    let mut values: Vec<wasm_bindgen::JsValue> = Vec::new();
    let see_all = permissions.iter().any(|key| key == "penalties.cancel");
    if !see_all {
        if actor.role_code == "gs" {
            sql.push_str(" AND m.supervisor_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        } else {
            sql.push_str(" AND p.employee_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        }
    }
    if month.len() == 7 {
        sql.push_str(&format!(" AND substr(p.work_date, 1, 7) = ?{}", values.len() + 1));
        values.push(text(&month));
    }
    sql.push_str(" ORDER BY p.created_at DESC LIMIT 200");

    let rows = bound(&db, &sql, &values)?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read penalties"))?
        .results::<PenaltyRow>()
        .map_err(|_| ApiError::Internal("failed to read penalties"))?;
    http::json(&serde_json::json!({ "penalties": rows }), 200)
}

#[derive(Deserialize)]
struct CancelRequestDecision {
    decision: String,
    #[serde(default)]
    reason: Option<String>,
}

/// `POST /v1/penalties/:id/cancel-request` — قرار مدير التشغيل في طلب إلغاء المشرف.
///
/// الموافقة بتلغي الجزاء بسبب الطلب، والرفض بيصفّر الطلب (فالمشرف يقدر يطلب تاني بعدين).
pub async fn decide_cancel_request(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "penalties.cancel").await?;
    let body: CancelRequestDecision = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات القرار غير صحيحة"))?;
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.cancel_requested_at.is_none() {
        return Err(ApiError::Conflict("مفيش طلب إلغاء على الجزاء ده"));
    }
    if row.status != "active" {
        return Err(ApiError::Conflict("الجزاء ملغي بالفعل"));
    }
    ensure_month_open(&db, &row.work_date).await?;
    let requested_reason = row
        .cancel_request_reason
        .clone()
        .unwrap_or_else(|| "طلب إلغاء من المشرف العام".to_string());
    let given_reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    // الرفض لازم يكون بسببه هو: سبب طلب المشرف مش سبب قرار المدير. لو السبب ناقص الطلب
    // بيترفض بالكامل وما بيتصفّرش (وإلا كان الرفض بيتسجل بسبب المشرف نفسه).
    if body.decision == "reject" && given_reason.is_none() {
        return Err(ApiError::Validation("سبب رفض طلب الإلغاء مطلوب"));
    }
    let reason = given_reason.unwrap_or(requested_reason);

    let mut statements: Vec<Statement>;
    let status;
    if body.decision == "approve" {
        status = "cancelled";
        statements = vec![
            (
                "UPDATE penalties
                    SET status = 'cancelled', cancelled_by_user_id = ?1,
                        cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2,
                        cancel_requested_at = NULL, cancel_requested_by_user_id = NULL,
                        cancel_request_reason = NULL, cancel_decision_reason = ?2
                  WHERE id = ?3 AND status = 'active' AND cancel_requested_at IS NOT NULL",
                vec![text(&actor.id), text(&reason), text(id)],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'penalties.decide_cancel_request_conflict', 'penalty' WHERE changes() = 0",
                Vec::new(),
            ),
            step_statement("penalty", id, "cancelled", "cancelled", Some(&actor), Some(&reason))?,
            audit(
                &actor,
                "penalty.cancel_request_approved",
                "penalty",
                id,
                "active",
                &format!("cancelled: {reason}"),
            ),
        ];
        if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
            statements.push(notify_user(
                &user,
                Some(&row.employee_id),
                "penalty_cancelled",
                "جزاء اتلغى",
                &format!("سبب الإلغاء: {reason}"),
                serde_json::json!({ "penalty_id": id }),
                &format!("penalty_cancelled:{id}"),
            )?);
        }
    } else if body.decision == "reject" {
        status = "active";
        statements = vec![
            (
                "UPDATE penalties
                    SET cancel_requested_at = NULL, cancel_requested_by_user_id = NULL,
                        cancel_request_reason = NULL, cancel_decision_reason = ?2
                  WHERE id = ?1 AND status = 'active' AND cancel_requested_at IS NOT NULL",
                vec![text(id), text(&reason)],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'penalties.decide_cancel_request_conflict', 'penalty' WHERE changes() = 0",
                Vec::new(),
            ),
            audit(
                &actor,
                "penalty.cancel_request_rejected",
                "penalty",
                id,
                "requested",
                &format!("rejected: {reason}"),
            ),
        ];
        if let Some(requester) = row.cancel_requested_by_user_id.as_deref() {
            statements.push(notify_user(
                requester,
                Some(&row.employee_id),
                "penalty_cancel_requested",
                "طلب إلغاء الجزاء اترفض",
                &format!("مدير التشغيل رفض طلب إلغاء الجزاء: {reason}"),
                serde_json::json!({ "penalty_id": id }),
                &format!("penalty_cancel_rejected:{id}"),
            )?);
        }
    } else {
        return Err(ApiError::Validation("القرار لازم يكون approve أو reject"));
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("الطلب اتحسم في نفس اللحظة"))?;
    ensure_applied(&changed, "الطلب اتحسم في نفس اللحظة")?;

    http::json(
        &serde_json::json!({ "id": id, "status": status, "cancel_request": body.decision }),
        200,
    )
}

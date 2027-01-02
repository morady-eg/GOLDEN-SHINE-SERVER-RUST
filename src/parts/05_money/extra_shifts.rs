//! الجزء ٥ — التطبيقات (الورديات الإضافية).
//!
//! القواعد (٨ و١٢ و٢١ و٢٨ ديسمبر ٢٠٢٦):
//! - الاسم «التطبيقات» في كل حاجة، ومبلغ ثابت مش بالساعة.
//! - المشرف العام يسجلها لموظفينه (باعتماد مدير التشغيل)، ومدير التشغيل لأي موظف (معتمدة فورًا).
//! - الموظف مايطلبش تطبيق، والموقع إلزامي وقت التسجيل.
//! - السعر بيكتبه الأدمن وقت التسجيل، وسعر ملف الموظف اقتراح، والافتراضي من الإعدادات لو صفر.
//! - السعر بيتخزن على الصف، فتغييره بعد كده ما بيغيّرش تطبيقات قديمة.
//! - تطبيق واحد في اليوم لكل موظف (قرار ٢٨ ديسمبر).
//! - مفيش حذف: إلغاء بسبب، والمرفوض والملغي مايدخلوش أي حساب.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::attendance::approvals::can_bypass;
use crate::parts::attendance::settings::int_setting_checked;
use crate::parts::security::routes::{authenticate, bound, permissions_of, run_batch_n};

use super::common::{
    audit, db, employee, employee_user_id, ensure_month_open, gs_owns, maybe, notify_roles,
    notify_user, number, reference, step_statement, text, today_cairo, valid_date,
    Statement,
};

const MAX_PRICE_PIASTERS: i64 = 1_000_000;

#[derive(Deserialize, serde::Serialize)]
pub struct ShiftRow {
    pub id: String,
    pub employee_id: String,
    pub employee_name: Option<String>,
    pub site_id: Option<String>,
    pub work_date: String,
    pub price_piasters: i64,
    pub status: String,
    pub reference: Option<String>,
    pub created_by_user_id: Option<String>,
    pub first_approved_at: Option<String>,
    pub approved_at: Option<String>,
    pub reject_reason: Option<String>,
    pub created_at: String,
}

const COLUMNS: &str = "x.id, x.employee_id, NULL AS employee_name, x.site_id, x.work_date,
     x.price_piasters, x.status, x.reference, x.created_by_user_id, x.first_approved_at,
     x.approved_at, x.reject_reason, x.created_at";

const LIST_COLUMNS: &str = "x.id, x.employee_id, m.name_ar AS employee_name, x.site_id, x.work_date,
     x.price_piasters, x.status, x.reference, x.created_by_user_id, x.first_approved_at,
     x.approved_at, x.reject_reason, x.created_at";

async fn load(db: &worker::D1Database, id: &str) -> Result<ShiftRow, ApiError> {
    bound(
        db,
        &format!("SELECT {COLUMNS} FROM extra_shifts x WHERE x.id = ?1"),
        &[text(id)],
    )?
    .first::<ShiftRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read extra shift"))?
    .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct CreateBody {
    employee_id: String,
    site_id: String,
    #[serde(default)]
    work_date: Option<String>,
    #[serde(default)]
    price_piasters: Option<i64>,
}

/// سعر التطبيق: اللي كتبه الأدمن، وإلا سعر ملف الموظف، وإلا الافتراضي من الإعدادات.
async fn resolve_price(
    env: &Env,
    db: &worker::D1Database,
    employee_id: &str,
    date: &str,
    given: Option<i64>,
    can_type_price: bool,
) -> Result<i64, ApiError> {
    if let Some(price) = given {
        if !can_type_price {
            return Err(ApiError::Forbidden("سعر التطبيق بيكتبه مدير التشغيل"));
        }
        if price < 0 || price > MAX_PRICE_PIASTERS {
            return Err(ApiError::Validation("سعر التطبيق غير صالح"));
        }
        return Ok(price);
    }
    #[derive(Deserialize)]
    struct PriceRow {
        extra_shift_price_piasters: i64,
    }
    let stored = bound(
        db,
        "SELECT extra_shift_price_piasters FROM employee_salaries
          WHERE employee_id = ?1 AND effective_from <= ?2
          ORDER BY effective_from DESC LIMIT 1",
        &[text(employee_id), text(date)],
    )?
    .first::<PriceRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read extra shift price"))?
    .map(|row| row.extra_shift_price_piasters)
    .unwrap_or(0);
    if stored > 0 {
        return Ok(stored);
    }
    int_setting_checked(env, "extra_shift.default_price_piasters").await
}

/// `POST /v1/extra-shifts` — تسجيل تطبيق.
pub async fn create(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    if !permissions.iter().any(|key| key == "extra_shifts.create") {
        return Err(ApiError::Forbidden("مش معاك صلاحية تسجيل تطبيق"));
    }
    let body: CreateBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الطلب غير صحيحة"))?;
    let db = db(env)?;

    let today = today_cairo()?;
    let date = body.work_date.clone().unwrap_or_else(|| today.clone());
    if !valid_date(&date) {
        return Err(ApiError::Validation("التاريخ غير صالح"));
    }
    if date > today {
        return Err(ApiError::Validation("مينفعش تسجل تطبيق بتاريخ في المستقبل"));
    }
    let employee = employee(&db, &body.employee_id).await?;
    if employee.status != "active" {
        return Err(ApiError::Forbidden("الموظف مش على رأس العمل"));
    }
    if actor.role_code == "gs" && !gs_owns(&actor, &employee) {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }
    ensure_month_open(&db, &date).await?;

    #[derive(Deserialize)]
    struct SiteRow {
        status: String,
    }
    let site = bound(
        &db,
        "SELECT status FROM sites WHERE id = ?1",
        &[text(&body.site_id)],
    )?
    .first::<SiteRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site"))?
    .ok_or(ApiError::Validation("الموقع غير موجود"))?;
    if site.status != "active" {
        return Err(ApiError::Validation("الموقع مقفول"));
    }

    let can_type_price = permissions.iter().any(|key| key == "extra_shifts.price.edit");
    let price = resolve_price(env, &db, &body.employee_id, &date, body.price_piasters, can_type_price).await?;
    if price <= 0 {
        return Err(ApiError::Validation("سعر التطبيق لازم يكون أكبر من صفر"));
    }

    let final_now = permissions.iter().any(|key| key == "extra_shifts.approve.final")
        || can_bypass(env, &actor, "extra_shifts").await?;
    let status = if final_now { "approved" } else { "pending" };
    let id = crate::parts::security::session::uuid_like()?;
    let reference = reference("EXT")?;

    let mut statements: Vec<Statement> = vec![(
        "INSERT INTO extra_shifts (id, employee_id, site_id, work_date, price_piasters, status,
                                   created_by_user_id, reference, approved_by_user_id, approved_at)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                CASE WHEN ?6 = 'approved' THEN ?7 END,
                CASE WHEN ?6 = 'approved' THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') END
          WHERE NOT EXISTS (SELECT 1 FROM payroll_months m
                             WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
        vec![
            text(&id),
            text(&body.employee_id),
            text(&body.site_id),
            text(&date),
            number(price),
            text(status),
            text(&actor.id),
            text(&reference),
        ],
    )];
    statements.push((
        "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
        Vec::new(),
    ));
    statements.push(step_statement("extra_shift", &id, "requested", "open", Some(&actor), None)?);
    if final_now {
        statements.push(step_statement("extra_shift", &id, "approved", "approved", Some(&actor), None)?);
    }
    statements.push(audit(
        &actor,
        "extra_shift.created",
        "extra_shift",
        &id,
        "none",
        &format!("price:{price}"),
    ));
    let data = serde_json::json!({ "extra_shift_id": id, "price_piasters": price });
    if final_now {
        if let Some(user) = employee_user_id(&db, &body.employee_id).await? {
            statements.push(notify_user(
                &user,
                Some(&body.employee_id),
                "extra_shift_approved",
                "اتسجل لك تطبيق",
                "اتسجل لك تطبيق إضافي وبيتضاف على مرتب الشهر",
                data,
                &format!("extra_shift_approved:{id}"),
            )?);
        }
    } else {
        statements.push(notify_roles(
            "ops",
            Some(&body.employee_id),
            "extra_shift_requested",
            "تطبيق مستني اعتمادك",
            "المشرف العام سجل تطبيق، ومستني اعتمادك",
            data,
            &format!("extra_shift_requested:{id}:"),
        )?);
        if let Some(user) = employee_user_id(&db, &body.employee_id).await? {
            statements.push(notify_user(
                &user,
                Some(&body.employee_id),
                "extra_shift_requested",
                "اتسجل لك تطبيق",
                "اتسجل لك تطبيق ومستني اعتماد مدير التشغيل",
                serde_json::json!({ "extra_shift_id": id }),
                &format!("extra_shift_employee_pending:{id}"),
            )?);
        }
    }
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("فيه تطبيق مسجل للموظف في اليوم ده"))?;

    http::json(
        &serde_json::json!({
            "id": id,
            "employee_id": body.employee_id,
            "site_id": body.site_id,
            "work_date": date,
            "price_piasters": price,
            "status": status,
            "reference": reference,
        }),
        201,
    )
}

/// `POST /v1/extra-shifts/:id/approve` — موافقة أولى من المشرف، أو اعتماد نهائي من ops.
pub async fn approve(req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.status != "pending" && row.status != "first_approved" {
        return Err(ApiError::Conflict("الطلب اتحسم قبل كده"));
    }
    if row.created_by_user_id.as_deref() == Some(actor.id.as_str()) {
        return Err(ApiError::Forbidden("ممنوع تعتمد طلبك انت"));
    }
    let final_now = permissions.iter().any(|key| key == "extra_shifts.approve.final")
        || can_bypass(env, &actor, "extra_shifts").await?;
    if !final_now {
        if !permissions.iter().any(|key| key == "extra_shifts.approve.first") {
            return Err(ApiError::Forbidden("مش معاك صلاحية الموافقة الأولى"));
        }
        let employee = employee(&db, &row.employee_id).await?;
        if !gs_owns(&actor, &employee) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
        if row.status != "pending" {
            return Err(ApiError::Conflict("التطبيق مستني اعتماد مدير التشغيل"));
        }
        ensure_month_open(&db, &row.work_date).await?;
        let mut statements: Vec<Statement> = vec![
            (
                "UPDATE extra_shifts
                    SET status = 'first_approved', first_approved_by_user_id = ?1,
                        first_approved_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?2 AND status = 'pending'",
                vec![text(&actor.id), text(id)],
            ),
            (
                "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
                Vec::new(),
            ),
            step_statement("extra_shift", id, "first_approved", "approved", Some(&actor), None)?,
            audit(&actor, "extra_shift.first_approved", "extra_shift", id, "pending", "first_approved"),
            notify_roles(
                "ops",
                Some(&row.employee_id),
                "extra_shift_requested",
                "تطبيق مستني اعتمادك",
                "المشرف العام وافق على تطبيق، ومستني اعتمادك",
                serde_json::json!({ "extra_shift_id": id }),
                &format!("extra_shift_first:{id}:"),
            )?,
        ];
        if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
            statements.push(notify_user(
                &user,
                Some(&row.employee_id),
                "extra_shift_requested",
                "تطبيقك اتوافق عليه",
                "تطبيقك مستني اعتماد مدير التشغيل",
                serde_json::json!({ "extra_shift_id": id }),
                &format!("extra_shift_employee_first:{id}"),
            )?);
        }
        run_batch_n(&db, statements)
            .await
            .map_err(|_| ApiError::Conflict("التطبيق اتحسم في نفس اللحظة"))?;
        return http::json(
            &serde_json::json!({
                "id": id,
                "status": "first_approved",
                "kind": "extra_shifts",
                "decided_by_role": actor.role_code,
                "applied": false,
            }),
            202,
        );
    }

    ensure_month_open(&db, &row.work_date).await?;
    let mut statements: Vec<Statement> = vec![
        (
            "UPDATE extra_shifts
                SET status = 'approved', approved_by_user_id = ?1,
                    approved_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), reject_reason = NULL
              WHERE id = ?2 AND status IN ('pending','first_approved')",
            vec![text(&actor.id), text(id)],
        ),
        (
            "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
            Vec::new(),
        ),
        step_statement("extra_shift", id, "approved", "approved", Some(&actor), None)?,
        audit(&actor, "extra_shift.approved", "extra_shift", id, &row.status, "approved"),
    ];
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "extra_shift_approved",
            "اتعتمد لك تطبيق",
            "التطبيق اتعتمد وبيتضاف على مرتب الشهر",
            serde_json::json!({ "extra_shift_id": id }),
            &format!("extra_shift_approved:{id}"),
        )?);
    }
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("التطبيق اتحسم في نفس اللحظة"))?;

    http::json(&serde_json::json!({ "id": id, "status": "approved", "reference": row.reference }), 200)
}

/// `POST /v1/extra-shifts/:id/reject` — رفض بسبب.
pub async fn reject(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let body: ReasonBody = req.json().await.unwrap_or(ReasonBody { reason: None });
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or(ApiError::Validation("الرفض محتاج سبب"))?
        .to_string();
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.status != "pending" && row.status != "first_approved" {
        return Err(ApiError::Conflict("الطلب اتحسم قبل كده"));
    }
    let held = permissions_of(env, &actor.id).await?;
    let final_now = held.iter().any(|key| key == "extra_shifts.approve.final")
        || can_bypass(env, &actor, "extra_shifts").await?;
    if !final_now {
        if !held.iter().any(|key| key == "extra_shifts.approve.first") {
            return Err(ApiError::Forbidden("مش معاك صلاحية رفض التطبيق"));
        }
        let employee = employee(&db, &row.employee_id).await?;
        if !gs_owns(&actor, &employee) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
        if row.status != "pending" {
            return Err(ApiError::Conflict("التطبيق مستني اعتماد مدير التشغيل"));
        }
    }
    ensure_month_open(&db, &row.work_date).await?;

    let mut statements: Vec<Statement> = vec![
        (
            "UPDATE extra_shifts
                SET status = 'rejected', reject_reason = ?1
              WHERE id = ?2 AND status IN ('pending','first_approved')",
            vec![text(&reason), text(id)],
        ),
        (
            "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
            Vec::new(),
        ),
        step_statement("extra_shift", id, "rejected", "rejected", Some(&actor), Some(&reason))?,
        audit(&actor, "extra_shift.rejected", "extra_shift", id, &row.status, "rejected"),
    ];
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "extra_shift_rejected",
            "التطبيق اترفض",
            &format!("سبب الرفض: {reason}"),
            serde_json::json!({ "extra_shift_id": id }),
            &format!("extra_shift_rejected:{id}"),
        )?);
    }
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("التطبيق اتحسم في نفس اللحظة"))?;

    http::json(&serde_json::json!({ "id": id, "status": "rejected", "reason": reason }), 200)
}

/// `POST /v1/extra-shifts/:id/cancel` — إلغاء بسبب من مدير التشغيل.
pub async fn cancel(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    if !permissions.iter().any(|key| key == "extra_shifts.approve.final") {
        return Err(ApiError::Forbidden("إلغاء التطبيق لمدير التشغيل بس"));
    }
    let body: ReasonBody = req.json().await.unwrap_or(ReasonBody { reason: None });
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or(ApiError::Validation("الإلغاء محتاج سبب"))?
        .to_string();
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.status == "cancelled" || row.status == "rejected" {
        return Err(ApiError::Conflict("التطبيق ملغي أو مرفوض بالفعل"));
    }
    ensure_month_open(&db, &row.work_date).await?;

    // نقطة وقفة للاختبار: بين الفحص المسبق وجملة الإلغاء (بند ١٠).
    #[cfg(feature = "fault-injection")]
    crate::parts::money::common::cap_barrier(&req, env, &db).await?;

    let mut statements: Vec<Statement> = vec![
        (
            // بند ١٠ (حكم المراجع): شرط الشهر المفتوح جوه جملة الإلغاء نفسها.
            "UPDATE extra_shifts
                SET status = 'cancelled', reject_reason = ?1
              WHERE id = ?2 AND status IN ('pending','first_approved','approved')
                AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                 WHERE m.month = substr(?3, 1, 7) AND m.status <> 'open')",
            vec![text(&reason), text(id), text(&row.work_date)],
        ),
        (
            // حارس التعارض: action وentity_type عندهم NOT NULL — السطر القديم كان بيرمي 500.
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
             SELECT NULL, 'extra_shift.cancel_conflict', 'extra_shift', ?1 WHERE changes() = 0",
            vec![text(id)],
        ),
        step_statement("extra_shift", id, "cancelled", "cancelled", Some(&actor), Some(&reason))?,
        audit(&actor, "extra_shift.cancelled", "extra_shift", id, &row.status, "cancelled"),
    ];
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "extra_shift_cancelled",
            "التطبيق اتلغى",
            &format!("سبب الإلغاء: {reason}"),
            serde_json::json!({ "extra_shift_id": id }),
            &format!("extra_shift_cancelled:{id}"),
        )?);
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("التطبيق اتحسم في نفس اللحظة"))?;
    // 0 صف متأثر معناها الشهر اتقفل بعد الفحص المسبق ⇒ 409، مش نجاح كاذب.
    if changed.first().copied().unwrap_or(0) == 0 {
        return Err(ApiError::Conflict("التطبيق ملغي أو مرفوض — أو الشهر مقفول"));
    }

    http::json(&serde_json::json!({ "id": id, "status": "cancelled" }), 200)
}

#[derive(Deserialize)]
struct PriceBody {
    price_piasters: i64,
}

/// `POST /v1/extra-shifts/:id/price` — تعديل السعر في أي وقت (قرار ٣٠ ديسمبر)، وكل تعديل مسجل.
pub async fn set_price(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    if !permissions.iter().any(|key| key == "extra_shifts.price.edit") {
        return Err(ApiError::Forbidden("تعديل سعر التطبيق لمدير التشغيل بس"));
    }
    let body: PriceBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الطلب غير صحيحة"))?;
    if body.price_piasters < 0 || body.price_piasters > MAX_PRICE_PIASTERS {
        return Err(ApiError::Validation("السعر غير صالح"));
    }
    let db = db(env)?;
    let row = load(&db, id).await?;
    ensure_month_open(&db, &row.work_date).await?;

    // نقطة وقفة للاختبار: بين الفحص المسبق وجملة التحديث (بند ١٠).
    #[cfg(feature = "fault-injection")]
    super::common::cap_barrier(&req, env, &db).await?;

    let statements: Vec<Statement> = vec![
        (
            // بند ١٠ (حكم المراجع): شرط الشهر المفتوح جوه جملة التحديث نفسها.
            "UPDATE extra_shifts
                SET price_piasters = ?1, price_updated_by_user_id = ?2,
                    price_updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE id = ?3
                AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                 WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
            vec![number(body.price_piasters), text(&actor.id), text(id), text(&row.work_date)],
        ),
        (
            // حارس التعارض: audit_log.action وentity_type مش بيقبلوا NULL، فالسطر لازم
            // يحمل قيمهم — غير كده الصف اللي بيتكتب عند 0 تغيير بيرمي 500 بدل 409.
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
             SELECT NULL, 'extra_shift.price_conflict', 'extra_shift', ?1 WHERE changes() = 0",
            vec![text(id)],
        ),
        audit(
            &actor,
            "extra_shift.price_changed",
            "extra_shift",
            id,
            &format!("price:{}", row.price_piasters),
            &format!("price:{}", body.price_piasters),
        ),
    ];
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Internal("failed to update price"))?;
    // 0 صف متأثر معناها الشهر اتقفل بعد الفحص المسبق ⇒ 409، مش نجاح كاذب.
    if changed.first().copied().unwrap_or(0) == 0 {
        return Err(ApiError::Conflict("الشهر مقفول — تعديل السعر ممنوع"));
    }

    http::json(
        &serde_json::json!({ "id": id, "price_piasters": body.price_piasters, "status": row.status }),
        200,
    )
}

#[derive(Deserialize)]
struct ReasonBody {
    #[serde(default)]
    reason: Option<String>,
}

/// `GET /v1/extra-shifts` — نفس نطاق المصاريف.
pub async fn list(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let db = db(env)?;
    let url = req.url().map_err(|_| ApiError::Internal("failed to read query"))?;
    let pairs: std::collections::BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    let status = pairs.get("status").cloned().unwrap_or_default();
    let month = pairs.get("month").cloned().unwrap_or_default();

    // H-02: رؤية الكل بمفتاح العرض + نطاق مدير التشغيل/النائب — مش بمفتاح الاعتماد.
    let see_all = permissions.iter().any(|key| key == "extra_shifts.view")
        && matches!(actor.role_code.as_str(), "ops" | "deputy");
    let mut sql = format!(
        "SELECT {LIST_COLUMNS} FROM extra_shifts x JOIN employees m ON m.id = x.employee_id WHERE 1 = 1"
    );
    let mut values: Vec<wasm_bindgen::JsValue> = Vec::new();
    if !see_all {
        if actor.role_code == "gs" {
            sql.push_str(" AND m.supervisor_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        } else {
            sql.push_str(" AND x.employee_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        }
    }
    if !status.is_empty() {
        sql.push_str(&format!(" AND x.status = ?{}", values.len() + 1));
        values.push(text(&status));
    }
    if month.len() == 7 {
        sql.push_str(&format!(" AND substr(x.work_date, 1, 7) = ?{}", values.len() + 1));
        values.push(text(&month));
    }
    sql.push_str(" ORDER BY x.created_at DESC LIMIT 200");

    let rows = bound(&db, &sql, &values)?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read extra shifts"))?
        .results::<ShiftRow>()
        .map_err(|_| ApiError::Internal("failed to read extra shifts"))?;

    http::json(&serde_json::json!({ "extra_shifts": rows }), 200)
}

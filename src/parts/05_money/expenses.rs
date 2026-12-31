//! الجزء ٥ — المصاريف.
//!
//! القواعد (٨ و١١ و١٧ و٢٠ و٢٢ و٢٣ و٢٨ ديسمبر ٢٠٢٦):
//! - المصاريف هي السلفة الوحيدة، والوصف ثابت «مصاريف».
//! - الطلب من الموظف لنفسه أو من المشرف العام لموظفينه، ومدير التشغيل مايعملش طلب لغيره.
//! - طلب واحد في اليوم (`expenses.daily_limit`)، والمرفوض أو الملغي مايقفلش اليوم.
//! - تعديل أو إلغاء الموظف جوّه `expenses.edit_window_minutes` وقبل أول موافقة بس.
//! - اعتماد المشرف العام مبدئي، واعتماد مدير التشغيل نهائي، وحامل `final.expenses` بيتجاوز.
//! - اللي عمل الطلب مايعتمدوش، والمرفوض يفضل مرفوض.
//! - المتاح للطلب = الأساسي − الأرضية − الخصومات التانية، وبيتراجع في نفس معاملة الاعتماد.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::money::common::ensure_applied;
use crate::parts::attendance::approvals::can_bypass;
use crate::parts::attendance::settings::int_setting_checked;
use crate::parts::security::routes::{authenticate, bound, permissions_of, run_batch_n};

use super::cap;
use super::common::{
    audit, db, employee, employee_user_id, ensure_month_open, gs_owns, maybe, month_of, notify_roles,
    notify_user, number, reference, step_statement, supervisor_user_id, text, today_cairo, valid_date,
    Statement,
};

/// أقصى مبلغ لطلب واحد: ١٠٠ ألف جنيه (١٠ مليون قرش). حد تقني ضد الأخطاء، مش قاعدة عمل.
const MAX_AMOUNT_PIASTERS: i64 = 10_000_000;

#[derive(Deserialize, serde::Serialize)]
pub struct ExpenseRow {
    pub id: String,
    pub employee_id: String,
    pub employee_name: Option<String>,
    pub amount_piasters: i64,
    pub description: String,
    pub work_date: String,
    pub status: String,
    pub reference: Option<String>,
    pub requested_by_user_id: Option<String>,
    pub first_approved_at: Option<String>,
    pub approved_at: Option<String>,
    pub reject_reason: Option<String>,
    pub cancel_reason: Option<String>,
    pub created_at: String,
}

const COLUMNS: &str = "e.id, e.employee_id, NULL AS employee_name, e.amount_piasters, e.description,
     e.work_date, e.status, e.reference, e.requested_by_user_id, e.first_approved_at,
     e.approved_at, e.reject_reason, e.cancel_reason, e.created_at";

/// نفس الأعمدة مع اسم الموظف (القائمة بتربط على جدول الموظفين).
const LIST_COLUMNS: &str = "e.id, e.employee_id, m.name_ar AS employee_name, e.amount_piasters, e.description,
     e.work_date, e.status, e.reference, e.requested_by_user_id, e.first_approved_at,
     e.approved_at, e.reject_reason, e.cancel_reason, e.created_at";

async fn load(db: &worker::D1Database, id: &str) -> Result<ExpenseRow, ApiError> {
    bound(
        db,
        &format!("SELECT {COLUMNS} FROM expenses e WHERE e.id = ?1"),
        &[text(id)],
    )?
    .first::<ExpenseRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read expense"))?
    .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct CreateBody {
    #[serde(default)]
    employee_id: Option<String>,
    amount_piasters: i64,
    #[serde(default)]
    work_date: Option<String>,
}

/// `POST /v1/expenses` — طلب مصاريف.
pub async fn create(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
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
        return Err(ApiError::Validation("مينفعش تسجل مصاريف بتاريخ في المستقبل"));
    }

    let employee_id = match body.employee_id.clone() {
        Some(id) => id,
        None => actor
            .employee_id
            .clone()
            .ok_or(ApiError::Forbidden("الحساب ده مش مربوط بملف موظف"))?,
    };
    let employee = employee(&db, &employee_id).await?;
    let own = actor.employee_id.as_deref() == Some(employee_id.as_str());
    if own {
        if !permissions.iter().any(|key| key == "expenses.request.own") {
            return Err(ApiError::Forbidden("مش معاك صلاحية طلب مصاريف لنفسك"));
        }
    } else {
        if !permissions.iter().any(|key| key == "expenses.request.for_employee") {
            return Err(ApiError::Forbidden("مش معاك صلاحية طلب مصاريف لموظف تاني"));
        }
        if !gs_owns(&actor, &employee) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
    }
    if employee.status != "active" {
        return Err(ApiError::Forbidden("الموظف مش على رأس العمل"));
    }
    if body.amount_piasters <= 0 || body.amount_piasters > MAX_AMOUNT_PIASTERS {
        return Err(ApiError::Validation("المبلغ لازم يكون أكبر من صفر وأقل من ١٠٠ ألف جنيه"));
    }
    ensure_month_open(&db, &date).await?;

    let daily_limit = int_setting_checked(env, "expenses.daily_limit").await?;
    if cap::basic_salary(&db, &employee_id, &date).await?.is_none() {
        return Err(ApiError::Validation("ملف الموظف مفيهوش أساسي — مينفعش يتسجل مصاريف"));
    }
    let month = month_of(&date).to_string();
    if !cap::cap_allows(&db, body.amount_piasters, &employee_id, &month, None, None, &date).await? {
        return Err(ApiError::Validation("تم الوصول للحد الأقصى"));
    }
    #[cfg(feature = "fault-injection")]
    super::common::cap_barrier(&req, env, &db).await?;

    let id = crate::parts::security::session::uuid_like()?;
    let reference = reference("EXP")?;
    let mut statements: Vec<Statement> = vec![(
        concat!(
            "INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status,
                                   requested_by_user_id, reference)
             SELECT ?1, ?2, ?3, 'مصاريف', ?4, 'pending', ?5, ?6
              WHERE (SELECT count(*) FROM expenses
                      WHERE employee_id = ?2 AND work_date = ?4
                        AND status IN ('pending','first_approved','approved')) < ?7
                AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                 WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')
                AND ",
            crate::cap_sql!(8)
        ),
        {
            let mut values: Vec<wasm_bindgen::JsValue> = vec![
                text(&id),
                text(&employee_id),
                number(body.amount_piasters),
                text(&date),
                text(&actor.id),
                text(&reference),
                number(daily_limit),
            ];
            values.extend(cap::cap_values(
                body.amount_piasters,
                &employee_id,
                &month,
                None,
                None,
                &date,
            ));
            values
        },
    )];
    // حارس مباشرة بعد الإدخال الشرطي: صفر صفوف = الحد اليومي اتعدى، والمعاملة كلها ترجع.
    statements.push((
        "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'expenses.create_conflict', 'expense' WHERE changes() = 0",
        Vec::new(),
    ));
    statements.push(step_statement("expense", &id, "requested", "open", Some(&actor), None)?);
    statements.push(audit(
        &actor,
        "expense.requested",
        "expense",
        &id,
        "none",
        &format!("amount:{}", body.amount_piasters),
    ));
    let data = serde_json::json!({ "expense_id": id, "amount_piasters": body.amount_piasters });
    match supervisor_user_id(&db, &employee).await? {
        Some(supervisor) => statements.push(notify_user(
            &supervisor,
            Some(&employee_id),
            "expense_requested",
            "طلب مصاريف جديد",
            "فيه طلب مصاريف مستني موافقتك",
            data,
            &format!("expense_requested:{id}"),
        )?),
        None => statements.push(notify_roles(
            "ops,deputy",
            Some(&employee_id),
            "expense_requested",
            "طلب مصاريف جديد",
            "فيه طلب مصاريف مستني اعتمادك",
            data,
            &format!("expense_requested:{id}:"),
        )?),
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("طلب مصاريف واحد في اليوم"))?;
    ensure_applied(&changed, "طلب مصاريف واحد في اليوم")?;

    http::json(
        &serde_json::json!({
            "id": id,
            "employee_id": employee_id,
            "amount_piasters": body.amount_piasters,
            "work_date": date,
            "status": "pending",
            "reference": reference,
        }),
        201,
    )
}

#[derive(Deserialize)]
struct AmountBody {
    amount_piasters: i64,
}

/// `PATCH /v1/expenses/:id` — تعديل الموظف لمبلغ طلبه جوّه النافذة وقبل أول موافقة.
pub async fn edit(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let body: AmountBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الطلب غير صحيحة"))?;
    let db = db(env)?;
    let row = load(&db, id).await?;

    if actor.employee_id.as_deref() != Some(row.employee_id.as_str()) {
        return Err(ApiError::Forbidden("تقدر تعدل طلبك انت بس"));
    }
    if !permissions.iter().any(|key| key == "expenses.request.own") {
        return Err(ApiError::Forbidden("مش معاك صلاحية تعديل طلب مصاريف"));
    }
    if row.status != "pending" {
        return Err(ApiError::Conflict("الموظف ما يقدرش يعدل أي حاجة بعد ما الطلب اعتمد"));
    }
    if body.amount_piasters <= 0 || body.amount_piasters > MAX_AMOUNT_PIASTERS {
        return Err(ApiError::Validation("المبلغ لازم يكون أكبر من صفر وأقل من ١٠٠ ألف جنيه"));
    }
    ensure_month_open(&db, &row.work_date).await?;
    if cap::basic_salary(&db, &row.employee_id, &row.work_date).await?.is_none() {
        return Err(ApiError::Validation("ملف الموظف مفيهوش أساسي"));
    }
    let month = month_of(&row.work_date).to_string();
    if !cap::cap_allows(&db, body.amount_piasters, &row.employee_id, &month, Some(id), None, &row.work_date).await? {
        return Err(ApiError::Validation("تم الوصول للحد الأقصى"));
    }

    let window = int_setting_checked(env, "expenses.edit_window_minutes").await?;
    let statements: Vec<Statement> = vec![
        (
            concat!(
                "UPDATE expenses
                    SET amount_piasters = ?1
                  WHERE id = ?2 AND status = 'pending'
                    AND (strftime('%s','now') - strftime('%s', created_at)) < ?3
                    AND ",
                crate::cap_sql!(4)
            ),
            {
                let mut values: Vec<wasm_bindgen::JsValue> =
                    vec![number(body.amount_piasters), text(id), number(window * 60)];
                values.extend(cap::cap_values(
                    body.amount_piasters,
                    &row.employee_id,
                    &month,
                    Some(id),
                    None,
                    &row.work_date,
                ));
                values
            },
        ),
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'expenses.edit_conflict', 'expense' WHERE changes() = 0",
            Vec::new(),
        ),
        audit(
            &actor,
            "expense.edited",
            "expense",
            id,
            &format!("amount:{}", row.amount_piasters),
            &format!("amount:{}", body.amount_piasters),
        ),
    ];
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("مدة التعديل خلصت — الطلب اتقفل"))?;
    ensure_applied(&changed, "مدة التعديل خلصت — الطلب اتقفل")?;

    http::json(
        &serde_json::json!({
            "id": id,
            "amount_piasters": body.amount_piasters,
            "status": "pending",
            "edit_window_minutes": window,
        }),
        200,
    )
}

/// `POST /v1/expenses/:id/approve` — موافقة أولى من المشرف، أو اعتماد نهائي من ops.
pub async fn approve(req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let db = db(env)?;
    let row = load(&db, id).await?;

    if row.status != "pending" && row.status != "first_approved" {
        return Err(ApiError::Conflict("الطلب اتحسم قبل كده — المرفوض يفضل مرفوض"));
    }
    if row.requested_by_user_id.as_deref() == Some(actor.id.as_str()) {
        return Err(ApiError::Forbidden("ممنوع تعتمد طلبك انت"));
    }
    let employee = employee(&db, &row.employee_id).await?;
    let final_now = permissions.iter().any(|key| key == "expenses.approve.final")
        || can_bypass(env, &actor, "expenses").await?;

    if !final_now {
        if !permissions.iter().any(|key| key == "expenses.approve.first") {
            return Err(ApiError::Forbidden("مش معاك صلاحية الموافقة الأولى"));
        }
        if !gs_owns(&actor, &employee) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
        if row.status != "pending" {
            return Err(ApiError::Conflict("الطلب مستني اعتماد مدير التشغيل"));
        }
        ensure_month_open(&db, &row.work_date).await?;
        let mut statements: Vec<Statement> = vec![
            (
                "UPDATE expenses
                    SET status = 'first_approved', first_approved_by_user_id = ?1,
                        first_approved_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?2 AND status = 'pending'",
                vec![text(&actor.id), text(id)],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'expenses.approve_conflict', 'expense' WHERE changes() = 0",
                Vec::new(),
            ),
            step_statement("expense", id, "first_approved", "approved", Some(&actor), None)?,
            audit(&actor, "expense.first_approved", "expense", id, "pending", "first_approved"),
            notify_roles(
                "ops",
                Some(&row.employee_id),
                "expense_first_approved",
                "طلب مصاريف جاهز للاعتماد",
                "المشرف العام وافق على طلب مصاريف، ومستني اعتمادك",
                serde_json::json!({ "expense_id": id }),
                &format!("expense_first_approved:{id}:"),
            )?,
        ];
        statements.push(notify_user(
            &employee_user_id(&db, &row.employee_id)
                .await?
                .unwrap_or_else(|| actor.id.clone()),
            Some(&row.employee_id),
            "expense_first_approved",
            "طلب مصاريفك اتوافق عليه",
            "طلبك مستني اعتماد مدير التشغيل",
            serde_json::json!({ "expense_id": id }),
            &format!("expense_employee_first:{id}"),
        )?);
        let changed = run_batch_n(&db, statements)
            .await
            .map_err(|_| ApiError::Conflict("الطلب اتحسم في نفس اللحظة"))?;
        ensure_applied(&changed, "الطلب اتحسم في نفس اللحظة")?;
        return http::json(
            &serde_json::json!({
                "id": id,
                "status": "first_approved",
                "kind": "expenses",
                "decided_by_role": actor.role_code,
                "applied": false,
            }),
            202,
        );
    }

    // اعتماد نهائي: شرط السقف الموحّد (مصاريف + جزاءات معتمدة + تأخير) جوه نفس الجملة.
    ensure_month_open(&db, &row.work_date).await?;
    if cap::basic_salary(&db, &row.employee_id, &row.work_date).await?.is_none() {
        return Err(ApiError::Validation("ملف الموظف مفيهوش أساسي"));
    }
    let month = month_of(&row.work_date).to_string();
    // الجزء ٨: جدولة تذكير الاستلام جوه **نفس** معاملة الاعتماد. القيمة الناقصة = ٥٠٠ قبل أي كتابة،
    // وفشل الإدخال بيرجّع الاعتماد كله — يعني مفيش اعتماد من غير مهمة تذكير مسجلة.
    let reminder_hours =
        crate::parts::attendance::settings::int_setting_checked(env, "jobs.receipt_reminder_hours").await?;
    // نقطة وقفة للاختبار (بناء حقن الأعطال بس): بين قراءة الصف وجملة الاعتماد، عشان
    // اختبار بند ٢٣ يغيّر المبلغ في النص ويثبت إن الاعتماد ما بيمشيش على مبلغ قديم.
    #[cfg(feature = "fault-injection")]
    super::common::cap_barrier(&req, env, &db).await?;

    // بند ٢٣: المبلغ اللي اتقرا قبل المعاملة بيتثبت في شرط التحديث (compare-and-set)،
    // فلو الموظف عدّل المصروف بين قراءة ops وتنفيذ الاعتماد، الجملة ما بتطابقش صف
    // والحارس اللي بعدها بيرجّع المعاملة كلها (٤٠٩) بدل ما تعتمد مبلغ قديم بسقف قديم.
    let cap_values = cap::cap_values(
        row.amount_piasters,
        &row.employee_id,
        &month,
        Some(id),
        None,
        &row.work_date,
    );
    // `cap_sql!(3)` بياخد المعاملات ?3..?13 (١١ قيمة)، فالمبلغ بعدهم ?14.
    let mut statements: Vec<Statement> = vec![
        (
            concat!(
                "UPDATE expenses
                    SET status = 'approved', approved_by_user_id = ?1,
                        approved_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), reject_reason = NULL
                  WHERE id = ?2 AND status IN ('pending','first_approved')
                    AND ",
                crate::cap_sql!(3),
                " AND amount_piasters = ?14"
            ),
            {
                let mut values: Vec<wasm_bindgen::JsValue> = vec![text(&actor.id), text(id)];
                values.extend(cap_values);
                values.push(number(row.amount_piasters));
                values
            },
        ),
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'expenses.approve_conflict', 'expense' WHERE changes() = 0",
            Vec::new(),
        ),
        step_statement("expense", id, "approved", "approved", Some(&actor), None)?,
        audit(&actor, "expense.approved", "expense", id, &row.status, "approved"),
    ];
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "expense_approved",
            "تم اعتماد مصاريفك",
            "طلب المصاريف اتاعتمد وبيتخصم من مرتب الشهر",
            serde_json::json!({ "expense_id": id }),
            &format!("expense_approved:{id}"),
        )?);
        statements.push((
            "INSERT OR IGNORE INTO jobs (id, kind, payload_json, dedupe_key, status, run_after)
             VALUES (lower(hex(randomblob(16))), 'expense_receipt_reminder', ?1, ?2, 'pending', ?3)",
            vec![
                text(&serde_json::json!({
                    "user_id": user,
                    "employee_id": row.employee_id,
                    "expense_id": id,
                })
                .to_string()),
                text(&format!("expense_receipt_reminder:{id}")),
                text(&crate::parts::security::session::iso_after_minutes(reminder_hours * 60)),
            ],
        ));
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("تم الوصول للحد الأقصى"))?;
    ensure_applied(&changed, "تم الوصول للحد الأقصى")?;
    // الجزء ٨: دفع الإشعار اللي اتسجل في نفس المعاملة (التذكير نفسه اتجدول جوه المعاملة).
    // فشل الدفع ما يفشلش الاعتماد — الإشعار مسجل في القايمة، وماسح `queued` بيعيده بعدين.
    let _ = crate::parts::notifications::cron::after_expense(env, &db, id, true, &row.employee_id, Some(&req)).await;

    http::json(
        &serde_json::json!({
            "id": id,
            "status": "approved",
            "reference": row.reference,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct ReasonBody {
    #[serde(default)]
    reason: Option<String>,
}

/// `POST /v1/expenses/:id/reject` — رفض بسبب، والمرفوض يفضل مرفوض.
pub async fn reject(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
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
        return Err(ApiError::Conflict("الطلب اتحسم قبل كده — المرفوض يفضل مرفوض"));
    }
    let final_now = permissions.iter().any(|key| key == "expenses.approve.final")
        || can_bypass(env, &actor, "expenses").await?;
    if !final_now {
        if !permissions.iter().any(|key| key == "expenses.approve.first") {
            return Err(ApiError::Forbidden("مش معاك صلاحية رفض الطلب"));
        }
        let employee = employee(&db, &row.employee_id).await?;
        if !gs_owns(&actor, &employee) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
        if row.status != "pending" {
            return Err(ApiError::Conflict("الطلب مستني اعتماد مدير التشغيل"));
        }
    }
    ensure_month_open(&db, &row.work_date).await?;

    let mut statements: Vec<Statement> = vec![
        (
            "UPDATE expenses
                SET status = 'rejected', reject_reason = ?1
              WHERE id = ?2 AND status IN ('pending','first_approved')",
            vec![text(&reason), text(id)],
        ),
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'expenses.reject_conflict', 'expense' WHERE changes() = 0",
            Vec::new(),
        ),
        step_statement("expense", id, "rejected", "rejected", Some(&actor), Some(&reason))?,
        audit(&actor, "expense.rejected", "expense", id, &row.status, "rejected"),
    ];
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "expense_rejected",
            "طلب مصاريفك اترفض",
            &format!("سبب الرفض: {reason}"),
            serde_json::json!({ "expense_id": id }),
            &format!("expense_rejected:{id}"),
        )?);
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("الطلب اتحسم في نفس اللحظة"))?;
    ensure_applied(&changed, "الطلب اتحسم في نفس اللحظة")?;
    // الجزء ٨: دفع إشعار الرفض (مسجل في نفس المعاملة).
    let _ = crate::parts::notifications::cron::after_expense(env, &db, id, false, &row.employee_id, Some(&req)).await;

    http::json(&serde_json::json!({ "id": id, "status": "rejected", "reason": reason }), 200)
}

/// `POST /v1/expenses/:id/cancel` — الموظف جوّه النافذة، وops في أي وقت بسبب.
pub async fn cancel(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let body: ReasonBody = req.json().await.unwrap_or(ReasonBody { reason: None });
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.status != "pending" && row.status != "first_approved" {
        return Err(ApiError::Conflict("الطلب اتحسم قبل كده"));
    }
    ensure_month_open(&db, &row.work_date).await?;

    let ops_cancel = permissions.iter().any(|key| key == "expenses.cancel")
        && permissions.iter().any(|key| key == "expenses.approve.final");
    let mut statements: Vec<Statement> = Vec::new();
    if ops_cancel {
        let reason = body
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or(ApiError::Validation("الإلغاء محتاج سبب"))?
            .to_string();
        statements.push((
            "UPDATE expenses
                SET status = 'cancelled', cancelled_by_user_id = ?1,
                    cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
              WHERE id = ?3 AND status IN ('pending','first_approved')",
            vec![text(&actor.id), text(&reason), text(id)],
        ));
        statements.push((
            "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'expenses.cancel_conflict', 'expense' WHERE changes() = 0",
            Vec::new(),
        ));
        statements.push(step_statement("expense", id, "cancelled", "cancelled", Some(&actor), Some(&reason))?);
        statements.push(audit(&actor, "expense.cancelled", "expense", id, &row.status, "cancelled"));
        if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
            statements.push(notify_user(
                &user,
                Some(&row.employee_id),
                "expense_cancelled",
                "طلب مصاريفك اتلغى",
                &format!("سبب الإلغاء: {reason}"),
                serde_json::json!({ "expense_id": id }),
                &format!("expense_cancelled:{id}"),
            )?);
        }
    } else {
        if actor.employee_id.as_deref() != Some(row.employee_id.as_str()) {
            return Err(ApiError::Forbidden("تقدر تلغي طلبك انت بس"));
        }
        if row.status != "pending" {
            return Err(ApiError::Conflict("الموظف ما يقدرش يعدل أي حاجة بعد ما الطلب اعتمد"));
        }
        let window = int_setting_checked(env, "expenses.edit_window_minutes").await?;
        statements.push((
            "UPDATE expenses
                SET status = 'cancelled', cancelled_by_user_id = ?1,
                    cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
              WHERE id = ?3 AND status = 'pending'
                AND (strftime('%s','now') - strftime('%s', created_at)) < ?4",
            vec![
                text(&actor.id),
                text(body.reason.as_deref().unwrap_or("إلغاء من الموظف")),
                text(id),
                number(window * 60),
            ],
        ));
        statements.push((
            "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'expenses.cancel_conflict', 'expense' WHERE changes() = 0",
            Vec::new(),
        ));
        statements.push(audit(&actor, "expense.cancelled", "expense", id, "pending", "cancelled"));
    }
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("مدة التعديل خلصت — الطلب اتقفل"))?;
    ensure_applied(&changed, "مدة التعديل خلصت — الطلب اتقفل")?;

    http::json(&serde_json::json!({ "id": id, "status": "cancelled" }), 200)
}

/// `GET /v1/expenses` — ops ونائب المدير الكل، والمشرف موظفينه، والموظف طلباته.
pub async fn list(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let db = db(env)?;
    let url = req.url().map_err(|_| ApiError::Internal("failed to read query"))?;
    let pairs: std::collections::BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    let status = pairs.get("status").cloned().unwrap_or_default();
    let month = pairs.get("month").cloned().unwrap_or_default();

    let see_all = permissions.iter().any(|key| key == "expenses.approve.final");
    let mut sql = format!(
        "SELECT {LIST_COLUMNS} FROM expenses e JOIN employees m ON m.id = e.employee_id WHERE 1 = 1"
    );
    let mut values: Vec<wasm_bindgen::JsValue> = Vec::new();
    if !see_all {
        if actor.role_code == "gs" {
            sql.push_str(" AND m.supervisor_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        } else {
            sql.push_str(" AND e.employee_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        }
    }
    if !status.is_empty() {
        sql.push_str(&format!(" AND e.status = ?{}", values.len() + 1));
        values.push(text(&status));
    }
    if month.len() == 7 {
        sql.push_str(&format!(" AND substr(e.work_date, 1, 7) = ?{}", values.len() + 1));
        values.push(text(&month));
    }
    sql.push_str(" ORDER BY e.created_at DESC LIMIT 200");

    let rows = bound(&db, &sql, &values)?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read expenses"))?
        .results::<ExpenseRow>()
        .map_err(|_| ApiError::Internal("failed to read expenses"))?;

    // إجمالي الشهر بيتعرض لمدير التشغيل ونائب المدير بس.
    let total = if see_all {
        let month_total = if month.len() == 7 { month.clone() } else { today_cairo()?[..7].to_string() };
        Some(
            bound(
                &db,
                "SELECT COALESCE(SUM(amount_piasters), 0) AS total FROM expenses
                  WHERE status = 'approved' AND substr(work_date, 1, 7) = ?1",
                &[text(&month_total)],
            )?
            .first::<TotalRow>(None)
            .await
            .map_err(|_| ApiError::Internal("failed to sum expenses"))?
            .map(|row| row.total)
            .unwrap_or(0),
        )
    } else {
        None
    };

    http::json(&serde_json::json!({ "expenses": rows, "total_piasters": total }), 200)
}

#[derive(Deserialize)]
struct TotalRow {
    total: i64,
}

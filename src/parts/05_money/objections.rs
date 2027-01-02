//! الجزء ٥ — الاعتراضات.
//!
//! القواعد (٢٢ و٢٣ ديسمبر ٢٠٢٦):
//! - الموظف يعترض على **حركة معتمدة** بتاعته بس، وبعد تاريخها، ومرة واحدة لكل حركة.
//! - مدير التشغيل هو اللي يقرر: يلغي الحركة، يغيّر المبلغ، أو يسيبها زي ما هي.
//! - المشرف العام بيقرا اعتراضات موظفينه، وما بيقررش.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{authenticate, bound, permissions_of, run_batch_n};

use super::cap;
use super::common::{
    audit, db, employee_user_id, ensure_month_open, maybe, month_of, notify_roles, notify_user,
    number, reference, step_statement, text, today_cairo, Statement,
};

#[derive(Deserialize, serde::Serialize)]
pub struct ObjectionRow {
    pub id: String,
    pub employee_id: String,
    pub employee_name: Option<String>,
    pub target_type: String,
    pub target_id: String,
    pub text: String,
    pub status: String,
    pub reference: Option<String>,
    pub decided_by_user_id: Option<String>,
    pub decided_at: Option<String>,
    pub decision_reason: Option<String>,
    pub new_amount_piasters: Option<i64>,
    pub created_at: String,
}

const COLUMNS: &str = "o.id, o.employee_id, NULL AS employee_name, o.target_type, o.target_id, o.text,
     o.status, o.reference, o.decided_by_user_id, o.decided_at, o.decision_reason,
     o.new_amount_piasters, o.created_at";

const LIST_COLUMNS: &str = "o.id, o.employee_id, m.name_ar AS employee_name, o.target_type, o.target_id, o.text,
     o.status, o.reference, o.decided_by_user_id, o.decided_at, o.decision_reason,
     o.new_amount_piasters, o.created_at";

async fn load(db: &worker::D1Database, id: &str) -> Result<ObjectionRow, ApiError> {
    bound(
        db,
        &format!("SELECT {COLUMNS} FROM objections o WHERE o.id = ?1"),
        &[text(id)],
    )?
    .first::<ObjectionRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read objection"))?
    .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct CreateBody {
    target_type: String,
    target_id: String,
    text: String,
}

#[derive(Deserialize)]
struct TargetRow {
    employee_id: String,
    work_date: String,
    status: String,
    amount_piasters: i64,
    #[serde(default)]
    ops_approval_status: Option<String>,
}

/// الحركة المعتمد اللي ينفع يتعترض عليها.
async fn load_target(
    db: &worker::D1Database,
    target_type: &str,
    target_id: &str,
) -> Result<TargetRow, ApiError> {
    let sql = match target_type {
        "expense" => "SELECT employee_id, work_date, status, amount_piasters FROM expenses WHERE id = ?1",
        "penalty" => "SELECT employee_id, work_date, status, amount_piasters, ops_approval_status FROM penalties WHERE id = ?1",
        "bonus" => "SELECT employee_id, work_date, status, amount_piasters FROM bonuses WHERE id = ?1",
        "extra_shift" => "SELECT employee_id, work_date, status, price_piasters AS amount_piasters FROM extra_shifts WHERE id = ?1",
        _ => return Err(ApiError::Validation("نوع الحركة مش معروف")),
    };
    bound(db, sql, &[text(target_id)])?
        .first::<TargetRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read objection target"))?
        .ok_or(ApiError::NotFound)
}

/// `POST /v1/objections` — اعتراض الموظف على حركة معتمدة بتاعته.
pub async fn create(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "objections.create").await?;
    let body: CreateBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الاعتراض غير صحيحة"))?;
    let employee_id = actor
        .employee_id
        .clone()
        .ok_or(ApiError::Forbidden("الحساب ده مش مربوط بملف موظف"))?;
    let text_value = body.text.trim().to_string();
    if text_value.chars().count() < 3 {
        return Err(ApiError::Validation("الاعتراض محتاج كلام مكتوب"));
    }
    let db = db(env)?;
    let target = load_target(&db, &body.target_type, &body.target_id).await?;
    if target.employee_id != employee_id {
        return Err(ApiError::Forbidden("تقدر تعترض على حركاتك انت بس"));
    }
    let approved = match body.target_type.as_str() {
        "expense" | "extra_shift" => target.status == "approved",
        // جزاء المشرف اللي لسه مستني اعتماد ops مش حركة معتمدة، فمايتعترضش عليه.
        "penalty" => {
            target.status == "active"
                && !matches!(target.ops_approval_status.as_deref(), Some("pending") | Some("rejected"))
        }
        "bonus" => target.status == "active",
        _ => false,
    };
    if !approved {
        return Err(ApiError::Conflict("ممنوع الاعتراض علي طلب مش معتمد"));
    }
    let today = today_cairo()?;
    if target.work_date > today {
        return Err(ApiError::Validation("مينفعش تعترض على حركة بتاريخ في المستقبل"));
    }

    let id = crate::parts::security::session::uuid_like()?;
    let reference = reference("OBJ")?;
    let mut statements: Vec<Statement> = vec![
        (
            "INSERT INTO objections (id, employee_id, target_type, target_id, text, status, reference)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
            vec![
                text(&id),
                text(&employee_id),
                text(&body.target_type),
                text(&body.target_id),
                text(&text_value),
                text(&reference),
            ],
        ),
        step_statement("objection", &id, "requested", "open", Some(&actor), None)?,
        audit(&actor, "objection.created", "objection", &id, "none", &body.target_type),
        notify_roles(
            "ops",
            Some(&employee_id),
            "objection_created",
            "اعتراض جديد",
            "فيه اعتراض من موظف مستني قرارك",
            serde_json::json!({ "objection_id": id, "target_type": body.target_type }),
            &format!("objection_created:{id}:"),
        )?,
    ];
    statements.push(notify_user(
        &employee_user_id(&db, &employee_id)
            .await?
            .unwrap_or_else(|| actor.id.clone()),
        Some(&employee_id),
        "objection_created",
        "اعتراضك اتسجل",
        "اعتراضك وصل لمدير التشغيل ومستني القرار",
        serde_json::json!({ "objection_id": id }),
        &format!("objection_employee:{id}"),
    )?);
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("فيه اعتراض مسجل على الحركة دي بالفعل"))?;

    http::json(
        &serde_json::json!({
            "id": id,
            "status": "pending",
            "reference": reference,
            "target_type": body.target_type,
            "target_id": body.target_id,
        }),
        201,
    )
}

#[derive(Deserialize)]
struct DecideBody {
    decision: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    new_amount_piasters: Option<i64>,
}

/// `POST /v1/objections/:id/decide` — قرار مدير التشغيل في الاعتراض.
pub async fn decide(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = crate::parts::security::routes::require(&req, env, "objections.decide").await?;
    let body: DecideBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات القرار غير صحيحة"))?;
    let db = db(env)?;
    let row = load(&db, id).await?;
    if row.status != "pending" {
        return Err(ApiError::Conflict("الاعتراض اتحسم قبل كده"));
    }
    let reason = body.reason.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let target = load_target(&db, &row.target_type, &row.target_id).await?;
    ensure_month_open(&db, &target.work_date).await?;

    // نقطة وقفة للاختبار: بين الفحص المسبق وجملة الكتابة (بند ١٠).
    #[cfg(feature = "fault-injection")]
    crate::parts::money::common::cap_barrier(&req, env, &db).await?;

    let (status, decision) = match body.decision.as_str() {
        "kept" => ("kept", "kept"),
        "rejected" => ("rejected", "rejected"),
        "amount_changed" => ("amount_changed", "changed"),
        "cancelled_target" => ("cancelled_target", "cancelled"),
        _ => return Err(ApiError::Validation("القرار مش معروف")),
    };

    let mut statements: Vec<Statement> = Vec::new();
    let mut new_amount: Option<i64> = None;

    if status == "amount_changed" {
        let amount = body
            .new_amount_piasters
            .ok_or(ApiError::Validation("تغيير المبلغ محتاج المبلغ الجديد"))?;
        if amount <= 0 {
            return Err(ApiError::Validation("المبلغ الجديد لازم يكون أكبر من صفر"));
        }
        new_amount = Some(amount);
        let table = match row.target_type.as_str() {
            "expense" => "expenses",
            "penalty" => "penalties",
            "bonus" => "bonuses",
            "extra_shift" => "extra_shifts",
            _ => return Err(ApiError::Validation("نوع الحركة مش معروف")),
        };
        // تغيير المبلغ بيتقيد بالسقف في نفس الجملة (مصاريف وجزاء)، ومفيش حساب سقف في Rust.
        let sql: &'static str = match row.target_type.as_str() {
            // بند ١٠ (حكم المراجع): شرط «الشهر مفتوح» جوه كل جملة تحديث، مش فحص مسبق بس.
            "expense" => concat!(
                "UPDATE expenses SET amount_piasters = ?1
                  WHERE id = ?2 AND status = 'approved'
                    AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                     WHERE m.month = substr(?14, 1, 7) AND m.status <> 'open')
                    AND ",
                crate::cap_sql!(3)
            ),
            "penalty" => concat!(
                "UPDATE penalties SET amount_piasters = ?1
                  WHERE id = ?2 AND status = 'active'
                    AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                     WHERE m.month = substr(?14, 1, 7) AND m.status <> 'open')
                    AND ",
                crate::cap_sql!(3)
            ),
            "bonus" => "UPDATE bonuses SET amount_piasters = ?1 WHERE id = ?2 AND status = 'active'
                          AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                           WHERE m.month = substr(?3, 1, 7) AND m.status <> 'open')",
            _ => "UPDATE extra_shifts SET price_piasters = ?1 WHERE id = ?2 AND status = 'approved'
                    AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                     WHERE m.month = substr(?3, 1, 7) AND m.status <> 'open')",
        };
        let mut values: Vec<wasm_bindgen::JsValue> = vec![number(amount), text(&row.target_id)];
        if row.target_type == "expense" || row.target_type == "penalty" {
            if cap::basic_salary(&db, &target.employee_id, &target.work_date).await?.is_none() {
                return Err(ApiError::Validation("ملف الموظف مفيهوش أساسي"));
            }
            let month = month_of(&target.work_date).to_string();
            values.extend(cap::cap_values(
                amount,
                &target.employee_id,
                &month,
                Some(&row.target_id),
                Some(&row.target_id),
                &target.work_date,
            ));
            // ?14 = تاريخ العمل (شرط الشهر المفتوح).
            values.push(text(&target.work_date));
        } else {
            // bonus/extra: الجملة مفيهاش قيم سقف، فتاريخ العمل هو ?3.
            values.push(text(&target.work_date));
        }
        statements.push((sql, values));
        statements.push((
            "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
            Vec::new(),
        ));
    }

    // بند ٦٤ (قرار محمد ٣١ ديسمبر ٢٠٢٦): إلغاء حركة مالية لازم يكون ليه **سبب مكتوب**
    // حقيقي. قبل كده كان السبب اختياري والكود بيحط نص افتراضي «إلغاء بقرار في الاعتراض»،
    // فكان ops يقدر يلغي مصروف ٥٠٠٠ جنيه من غير ما يسجّل السبب الفعلي.
    if status == "cancelled_target" {
        let Some(cancel_reason) = reason else {
            return Err(ApiError::Validation(
                "إلغاء حركة مالية لازم يكون ليه سبب مكتوب — السبب مطلوب ومينفعش يكون فاضي",
            ));
        };
        let sql: &'static str = match row.target_type.as_str() {
            "expense" => "UPDATE expenses SET status = 'cancelled', cancelled_by_user_id = ?1,
                            cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
                           WHERE id = ?3 AND status IN ('pending','first_approved','approved')
                             AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                              WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
            "penalty" => "UPDATE penalties SET status = 'cancelled', cancelled_by_user_id = ?1,
                            cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
                           WHERE id = ?3 AND status = 'active'
                             AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                              WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
            "bonus" => "UPDATE bonuses SET status = 'cancelled', cancelled_by_user_id = ?1,
                            cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
                           WHERE id = ?3 AND status = 'active'
                             AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                              WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
            _ => "UPDATE extra_shifts SET status = 'cancelled', reject_reason = ?2
                    WHERE id = ?3 AND status IN ('pending','first_approved','approved')
                      AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                       WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
        };
        statements.push((
            sql,
            vec![
                text(&actor.id),
                text(cancel_reason),
                text(&row.target_id),
                text(&target.work_date),
            ],
        ));
        statements.push((
            "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
            Vec::new(),
        ));
        // سطر تدقيق للإلغاء نفسه: مين، إمتى (وقت الصف)، السبب، والقيمة قبل وبعد.
        statements.push((
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
             VALUES (?1, 'money.cancelled_by_objection', ?2, ?3, ?4, ?5)",
            vec![
                text(&actor.id),
                text(&row.target_type),
                text(&row.target_id),
                text(&serde_json::json!({
                    "status": target.status,
                    "amount_piasters": target.amount_piasters,
                })
                .to_string()),
                text(&serde_json::json!({
                    "status": "cancelled",
                    "amount_piasters": target.amount_piasters,
                    "reason": cancel_reason,
                    "objection_id": id,
                })
                .to_string()),
            ],
        ));
    }

    statements.push((
        "UPDATE objections
            SET status = ?1, decided_by_user_id = ?2, decided_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                decision_reason = ?3, new_amount_piasters = ?4
          WHERE id = ?5 AND status = 'pending'",
        vec![
            text(status),
            text(&actor.id),
            maybe(reason),
            match new_amount {
                Some(amount) => number(amount),
                None => wasm_bindgen::JsValue::NULL,
            },
            text(id),
        ],
    ));
    statements.push((
        "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
        Vec::new(),
    ));
    statements.push(step_statement("objection", id, "decided", decision, Some(&actor), reason)?);
    statements.push(audit(&actor, "objection.decided", "objection", id, "pending", status));
    if let Some(user) = employee_user_id(&db, &row.employee_id).await? {
        statements.push(notify_user(
            &user,
            Some(&row.employee_id),
            "objection_decided",
            "قرار في اعتراضك",
            "مدير التشغيل حسم الاعتراض",
            serde_json::json!({ "objection_id": id, "decision": status }),
            &format!("objection_decided:{id}"),
        )?);
    }
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("الاعتراض اتحسم في نفس اللحظة"))?;

    http::json(
        &serde_json::json!({
            "id": id,
            "status": status,
            "new_amount_piasters": new_amount,
            "target_type": row.target_type,
            "target_id": row.target_id,
        }),
        200,
    )
}

/// `GET /v1/me/objections` — اعتراضاتي أنا بس، من غير أي شرط مفتاح عرض.
/// الموظف مفتاحه `objections.view` موجود أصلاً، بس المسار ده لصاحبه تحديدًا
/// فمايحتاجش مفتاح: هو بيشوف حاجة واحدة بس — اعتراضاته.
pub async fn list_own(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let employee_id = actor
        .employee_id
        .clone()
        .ok_or(ApiError::Forbidden("الحساب ده مش مربوط بملف موظف"))?;
    let db = db(env)?;
    let rows = bound(
        &db,
        &format!(
            "SELECT {LIST_COLUMNS} FROM objections o JOIN employees m ON m.id = o.employee_id
              WHERE o.employee_id = ?1 ORDER BY o.created_at DESC LIMIT 200"
        ),
        &[text(&employee_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read objections"))?
    .results::<ObjectionRow>()
    .map_err(|_| ApiError::Internal("failed to read objections"))?;
    http::json(&serde_json::json!({ "objections": rows }), 200)
}

/// `GET /v1/objections` — الموظف اعتراضاته، والمشرف اعتراضات موظفينه، وops الكل.
pub async fn list(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    if !permissions.iter().any(|key| key == "objections.view") {
        return Err(ApiError::Forbidden("مش معاك صلاحية عرض الاعتراضات"));
    }
    let db = db(env)?;
    let mut sql = format!(
        "SELECT {LIST_COLUMNS} FROM objections o JOIN employees m ON m.id = o.employee_id WHERE 1 = 1"
    );
    let mut values: Vec<wasm_bindgen::JsValue> = Vec::new();
    let see_all = permissions.iter().any(|key| key == "objections.decide");
    if !see_all {
        if actor.role_code == "gs" {
            sql.push_str(" AND m.supervisor_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        } else {
            sql.push_str(" AND o.employee_id = ?1");
            values.push(maybe(actor.employee_id.as_deref()));
        }
    }
    sql.push_str(" ORDER BY o.created_at DESC LIMIT 200");

    let rows = bound(&db, &sql, &values)?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read objections"))?
        .results::<ObjectionRow>()
        .map_err(|_| ApiError::Internal("failed to read objections"))?;
    http::json(&serde_json::json!({ "objections": rows }), 200)
}

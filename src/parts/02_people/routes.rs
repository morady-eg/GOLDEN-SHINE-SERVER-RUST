//! مسارات الموظفين. بند ٣: كود الموظف — توليد على السيرفر وحجز دائم.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use worker::*;

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{authenticate, bound, permissions_of, require, run_batch_n};
use crate::parts::security::{field_crypto, mobile};

#[derive(Deserialize)]
struct CreateBody {
    name_ar: String,
    mobile: String,
    national_id: String,
    job_id: String,
    shift_id: String,
    hired_at: String,
    site_id: Option<String>,
    supervisor_id: Option<String>,
    weekly_off_day: Option<i64>,
    /// ممنوع: الكود بيتولّد على السيرفر. أي قيمة هنا = 422.
    code: Option<String>,
    /// ممنوع: القسم بيتنسخ من الوظيفة. أي قيمة هنا = 422.
    department: Option<String>,
}

#[derive(Serialize)]
struct CreatedEmployee {
    id: String,
    code: String,
    name_ar: String,
    department: String,
    status: String,
}

#[derive(Deserialize)]
struct DepartmentRow {
    department: String,
}

#[derive(Deserialize)]
struct IdRow {
    id: String,
}

#[derive(Deserialize)]
struct CountRow {
    c: i64,
}

#[derive(Deserialize)]
struct CodeRow {
    code: String,
}

/// `POST /v1/employees` — إنشاء موظف بكود مولَّد على السيرفر.
pub async fn create_employee(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.create").await?;
    let mut body: CreateBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الموظف غير صحيحة"))?;

    // H-04 (المراجعة الشاملة): المشرف العام بينشئ موظف تحت إشرافه **هو** بس،
    // حتى لو المفتاح اتمنح له فرديًا. ops/deputy ما اتغيروش.
    if actor.role_code == "gs" {
        let own = actor
            .employee_id
            .clone()
            .ok_or(ApiError::Forbidden("حساب المشرف مش مربوط بملف موظف"))?;
        if let Some(sent) = body.supervisor_id.as_deref().filter(|value| !value.is_empty()) {
            if sent != own {
                return Err(ApiError::Forbidden("المشرف العام بينشئ موظف تحت إشرافه هو بس"));
            }
        }
        body.supervisor_id = Some(own);
    }

    // ١) الكود من العميل مرفوض — حتى لو NULL صريح.
    if body.code.is_some() {
        return Err(ApiError::Validation("كود الموظف بيتولّد على السيرفر ومينفعش يتبعت"));
    }
    if body.department.is_some() {
        return Err(ApiError::Validation("القسم بيتنسخ من الوظيفة ومينفعش يتبعت"));
    }

    // ٢) تحقق الحقول الإجبارية.
    let name = body.name_ar.trim().to_string();
    if name.chars().count() < 3 || name.chars().count() > 80 {
        return Err(ApiError::Validation("اسم الموظف لازم يكون بين ٣ و٨٠ حرف"));
    }
    let mobile_normalized = mobile::normalize(&body.mobile)?;
    let national = field_crypto::normalize(&body.national_id);
    if national.chars().count() != 14 {
        return Err(ApiError::Validation("الرقم القومي لازم ١٤ رقم"));
    }
    if let Some(day) = body.weekly_off_day {
        if !(0..=6).contains(&day) {
            return Err(ApiError::Validation("يوم الراحة لازم يكون من ٠ لـ٦"));
        }
    }
    if !valid_date(&body.hired_at) {
        return Err(ApiError::Validation("تاريخ التعيين غير صحيح"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    // ٣) الوظيفة بتحدد القسم — والقسم مش بيتاخد من العميل.
    let department = bound(
        &db,
        "SELECT department FROM job_titles WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(&body.job_id)],
    )?
    .first::<DepartmentRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read job title"))?
    .map(|row| row.department)
    .ok_or(ApiError::Validation("الوظيفة مش موجودة"))?;

    ensure_exists(
        &db,
        "SELECT id FROM shifts WHERE id = ?1 AND active = 1",
        &body.shift_id,
        "الوردية مش موجودة أو مقفولة",
    )
    .await?;
    if let Some(site_id) = body.site_id.as_deref().filter(|value| !value.is_empty()) {
        ensure_exists(
            &db,
            "SELECT id FROM sites WHERE id = ?1 AND status = 'active'",
            site_id,
            "الموقع مش موجود أو مقفول",
        )
        .await?;
    }
    if let Some(supervisor_id) = body.supervisor_id.as_deref().filter(|value| !value.is_empty()) {
        ensure_exists(
            &db,
            "SELECT id FROM employees WHERE id = ?1",
            supervisor_id,
            "المشرف مش موجود",
        )
        .await?;
    }

    // ٤) التكرار بيتفحص على البصمة، مش على النص.
    let mobile_index = mobile::blind_index(env, &body.mobile)?;
    let national_index = field_crypto::blind_index(env, &national)?;
    let duplicate = bound(
        &db,
        "SELECT count(*) AS c FROM employees
          WHERE mobile_hash = ?1 OR national_id_hash = ?2",
        &[
            wasm_bindgen::JsValue::from_str(&mobile_index),
            wasm_bindgen::JsValue::from_str(&national_index),
        ],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check duplicates"))?
    .map(|row| row.c)
    .unwrap_or(0);
    if duplicate > 0 {
        return Err(ApiError::Conflict("الموبايل أو الرقم القومي مستخدم بالفعل"));
    }

    // ٥) الكود بيتحجز **جوه** نفس معاملة الإنشاء: لو أي خطوة بعديه فشلت، الحجز
    // بيرجع معاها (مفيش كود محجوز من غير موظف). تعارض الكود = إعادة المحاولة.
    let mobile_encrypted = field_crypto::encrypt(env, &mobile_normalized)?;
    let national_encrypted = field_crypto::encrypt(env, &national)?;

    let mut code = String::new();
    let mut employee_id = String::new();
    let mut created = false;
    for _ in 0..8 {
        code = super::code::candidate()?;
        employee_id = crate::parts::security::session::uuid_like()?;
        let result = run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO employee_code_reservations (code, employee_id)
                 SELECT ?1, ?2
                  WHERE EXISTS (SELECT 1 FROM shifts WHERE id = ?3 AND active = 1)
                    AND (?4 IS NULL OR EXISTS (SELECT 1 FROM sites WHERE id = ?4 AND status = 'active'))",
                vec![
                    wasm_bindgen::JsValue::from_str(&code),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(&body.shift_id),
                    opt(&body.site_id),
                ],
            ),
            (
                "INSERT INTO employees (id, code, name_ar, job_id, department, site_id, shift_id,
                                        supervisor_id, weekly_off_day, status, hired_at,
                                        national_id_enc, national_id_hash, mobile_enc, mobile_hash)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'active', ?10, ?11, ?12, ?13, ?14
                  WHERE EXISTS (SELECT 1 FROM employee_code_reservations WHERE code = ?2 AND employee_id = ?1)",
                vec![
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(&code),
                    wasm_bindgen::JsValue::from_str(&name),
                    wasm_bindgen::JsValue::from_str(&body.job_id),
                    wasm_bindgen::JsValue::from_str(&department),
                    opt(&body.site_id),
                    wasm_bindgen::JsValue::from_str(&body.shift_id),
                    opt(&body.supervisor_id),
                    match body.weekly_off_day {
                        Some(day) => wasm_bindgen::JsValue::from_f64(day as f64),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                    wasm_bindgen::JsValue::from_str(&body.hired_at),
                    wasm_bindgen::JsValue::from_str(&national_encrypted),
                    wasm_bindgen::JsValue::from_str(&national_index),
                    wasm_bindgen::JsValue::from_str(&mobile_encrypted),
                    wasm_bindgen::JsValue::from_str(&mobile_index),
                ],
            ),
            (
                "INSERT INTO employee_status_history (id, employee_id, status, effective_at, changed_by_user_id)
                 SELECT ?1, ?2, 'active', ?3, ?4 WHERE EXISTS (SELECT 1 FROM employees WHERE id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(&crate::parts::security::session::uuid_like()?),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(&body.hired_at),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ),
            if crate::parts::security::routes::fault(&req, cfg, "employee_tx")? {
                // عطل محقون: الجملة دي بتفشل، فالمعاملة كلها بترجع — والحجز معاها.
                ("INSERT INTO audit_log (actor_user_id) VALUES (NULL)", Vec::new())
            } else {
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'employee.create', 'employee', ?3, 'none', 'created'
                 WHERE EXISTS (SELECT 1 FROM employees WHERE id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                ],
            )
            },
        ],
    )
    .await;
        if let Ok(changes) = &result {
            // الحجز نفسه مش بيتكتب لو الموقع أو الوردية اتقفلوا في نفس اللحظة (شرط في الـSQL).
            if changes.first().copied().unwrap_or(0) == 0 {
                return Err(ApiError::Validation("الموقع أو الوردية اتقفلوا — جرّب تاني"));
            }
            created = true;
            break;
        }
        if !reservation_taken(&db, &code).await? {
            return Err(ApiError::Internal("failed to create employee"));
        }
    }
    if !created {
        return Err(ApiError::Internal("failed to allocate employee code"));
    }

    http::json(
        &CreatedEmployee {
            id: employee_id,
            code,
            name_ar: name,
            department,
            status: "active".to_string(),
        },
        201,
    )
}

fn opt(value: &Option<String>) -> wasm_bindgen::JsValue {
    match value.as_deref() {
        Some(text) if !text.is_empty() => wasm_bindgen::JsValue::from_str(text),
        _ => wasm_bindgen::JsValue::NULL,
    }
}

async fn ensure_exists(
    db: &worker::D1Database,
    sql: &str,
    id: &str,
    message: &'static str,
) -> Result<(), ApiError> {
    let found = bound(db, sql, &[wasm_bindgen::JsValue::from_str(id)])?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read reference row"))?;
    match found {
        Some(_) => Ok(()),
        None => Err(ApiError::Validation(message)),
    }
}

// ---------------------------------------------------------------------------
// بند ٥: قراءة ملف الموظف بفلترة الحقول حسب الصلاحية + missing_fields
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ProfileRow {
    id: String,
    code: String,
    name_ar: String,
    job_id: String,
    department: String,
    site_id: Option<String>,
    shift_id: String,
    supervisor_id: Option<String>,
    weekly_off_day: Option<i64>,
    status: String,
    hired_at: String,
    left_at: Option<String>,
    mobile_enc: String,
    national_id_enc: String,
}

#[derive(Deserialize)]
struct SalaryRow {
    basic_piasters: i64,
    extra_shift_price_piasters: i64,
    effective_from: String,
}

#[derive(Deserialize)]
struct FlagRow {
    c: i64,
}

/// `GET /v1/employees/:id`
///
/// الفلترة في السيرفر: الحقل الممنوع بيتشال من الرد خالص (مش بيتقفل في التطبيق).
/// - ops وdeputy: كل حاجة.
/// - gs (المشرف العام): موظفينه بس، ومن غير رقم قومي ولا بطاقة ولا موبايل.
/// - employee: ملفه بس، ومن غير مرتب.
pub async fn get_employee(req: &Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    let row = bound(
        &db,
        "SELECT id, code, name_ar, job_id, department, site_id, shift_id, supervisor_id,
                weekly_off_day, status, hired_at, left_at, mobile_enc, national_id_enc
         FROM employees WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<ProfileRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .ok_or(ApiError::NotFound)?;

    let is_self = actor.employee_id.as_deref() == Some(row.id.as_str());
    let is_full = matches!(actor.role_code.as_str(), "ops" | "deputy");
    let supervises = actor.employee_id.as_deref().is_some()
        && row.supervisor_id.as_deref() == actor.employee_id.as_deref();
    // بند ٥٦: تطابق المعرّف لوحده مش كفاية — المشرف لازم يكون نشط ووظيفته لسه بتسمح بالإشراف.
    // من غير الفحص ده، مشرف اتحوّل suspended/left (أو وظيفته اتغيّرت) كان لسه بيقرا ملفات موظفينه.
    let supervisor_eligible = if actor.role_code == "gs" {
        match actor.employee_id.as_deref() {
            Some(own) => {
                #[derive(Deserialize)]
                struct EligibilityRow {
                    status: String,
                    can_supervise: i64,
                }
                bound(
                    &db,
                    "SELECT e.status AS status,
                            COALESCE((SELECT f.can_supervise FROM job_title_flags f WHERE f.job_id = e.job_id), 0)
                              AS can_supervise
                       FROM employees e WHERE e.id = ?1",
                    &[wasm_bindgen::JsValue::from_str(own)],
                )?
                .first::<EligibilityRow>(None)
                .await
                .map_err(|_| ApiError::Internal("failed to read supervisor eligibility"))?
                .map(|value| value.status == "active" && value.can_supervise == 1)
                .unwrap_or(false)
            }
            None => false,
        }
    } else {
        true
    };
    // C-01 (المراجعة الشاملة): مفتاح `employees.view` لازم يتحكم في العرض فعلاً،
    // وإلا سحب الصلاحية من شخص بعينه مايبقاش له أثر. صاحب الملف نفسه مش محتاج
    // المفتاح (دور الموظف مش حامله)، وده بيخليه يقرا ملفه زي ما هو.
    if !is_self && !permissions.iter().any(|key| key == "employees.view") {
        return Err(ApiError::Forbidden("مش معاك صلاحية عرض ملفات الموظفين"));
    }
    let can_view = is_full || is_self || (actor.role_code == "gs" && supervises && supervisor_eligible);
    if !can_view {
        return Err(ApiError::Forbidden("مش مسموح تشوف ملف الموظف ده"));
    }

    // الصورة والبطاقة والمرتب: موجودين ولا لأ (من غير ما نرجّع محتواهم هنا).
    let photo = count(&db, "SELECT count(*) AS c FROM employee_photos WHERE employee_id = ?1", id).await? > 0;
    let cards = count(&db, "SELECT count(*) AS c FROM employee_id_cards WHERE employee_id = ?1", id).await?;
    let salary_rows = count(&db, "SELECT count(*) AS c FROM employee_salaries WHERE employee_id = ?1", id).await?;
    let salary_visible = permissions.iter().any(|key| key == "employees.salary.view");

    let mut missing: Vec<&str> = Vec::new();
    if !photo {
        missing.push("photo");
    }
    if cards < 2 {
        missing.push("id_cards");
    }
    if salary_rows == 0 {
        missing.push("salary");
    }
    if row.site_id.is_none() {
        missing.push("site");
    }
    if row.supervisor_id.is_none() {
        missing.push("supervisor");
    }

    let mut view = serde_json::json!({
        "id": row.id,
        "code": row.code,
        "name_ar": row.name_ar,
        "job_id": row.job_id,
        "department": row.department,
        "site_id": row.site_id,
        "shift_id": row.shift_id,
        "supervisor_id": row.supervisor_id,
        "weekly_off_day": row.weekly_off_day,
        "status": row.status,
        "hired_at": row.hired_at,
        "left_at": row.left_at,
        "photo": photo,
        "id_cards": if actor.role_code == "gs" { serde_json::Value::Null } else { serde_json::json!(cards) },
        "missing_fields": missing,
    });

    // الموبايل والرقم القومي: ops وdeputy والموظف نفسه بس.
    if is_full || is_self {
        if let Ok(mobile) = field_crypto::decrypt(env, &row.mobile_enc) {
            view["mobile"] = serde_json::json!(mobile);
        }
        if let Ok(national) = field_crypto::decrypt(env, &row.national_id_enc) {
            view["national_id"] = serde_json::json!(national);
        }
    }

    // المرتب: بصلاحية `employees.salary.view` — والموظف نفسه مش بيشوفه.
    if salary_visible && !is_self {
        let salary = bound(
            &db,
            "SELECT basic_piasters, extra_shift_price_piasters, effective_from
             FROM employee_salaries WHERE employee_id = ?1
             ORDER BY effective_from DESC LIMIT 1",
            &[wasm_bindgen::JsValue::from_str(id)],
        )?
        .first::<SalaryRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read salary"))?;
        if let Some(salary) = salary {
            view["salary"] = serde_json::json!({
                "basic_piasters": salary.basic_piasters,
                "extra_shift_price_piasters": salary.extra_shift_price_piasters,
                "effective_from": salary.effective_from,
            });
        }
    }

    http::json(&view, 200)
}

async fn count(db: &worker::D1Database, sql: &str, id: &str) -> Result<i64, ApiError> {
    let row = bound(db, sql, &[wasm_bindgen::JsValue::from_str(id)])?
        .first::<FlagRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to count rows"))?;
    Ok(row.map(|value| value.c).unwrap_or(0))
}

// ---------------------------------------------------------------------------
// بند ٦: تعديل الملف (PATCH) + سجل التغييرات + التدقيق
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct PatchBody {
    name_ar: Option<String>,
    job_id: Option<String>,
    site_id: Option<String>,
    shift_id: Option<String>,
    supervisor_id: Option<String>,
    weekly_off_day: Option<i64>,
    hired_at: Option<String>,
    /// ممنوع: الكود ما بيتغيرش.
    code: Option<String>,
    /// ممنوع: القسم بيتنسخ من الوظيفة.
    department: Option<String>,
    /// ممنوع هنا: الموبايل والرقم القومي ليهم مساراتهم المشفّرة.
    mobile: Option<String>,
    national_id: Option<String>,
}

/// `PATCH /v1/employees/:id`
pub async fn patch_employee(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.edit").await?;
    let body: PatchBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات التعديل غير صحيحة"))?;

    if body.code.is_some() {
        return Err(ApiError::Validation("كود الموظف ما بيتغيرش"));
    }
    if body.department.is_some() {
        return Err(ApiError::Validation("القسم بيتنسخ من الوظيفة ومينفعش يتبعت"));
    }
    if body.mobile.is_some() || body.national_id.is_some() {
        return Err(ApiError::Validation("الموبايل والرقم القومي ليهم مساراتهم المشفّرة"));
    }
    if let Some(day) = body.weekly_off_day {
        if !(0..=6).contains(&day) {
            return Err(ApiError::Validation("يوم الراحة لازم يكون من ٠ لـ٦"));
        }
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let current = bound(
        &db,
        "SELECT id, name_ar, job_id, department, site_id, shift_id, supervisor_id,
                weekly_off_day, hired_at FROM employees WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<CurrentRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .ok_or(ApiError::NotFound)?;

    // H-04: المشرف العام يعدّل موظفينه بس، وممنوع يغيّر مشرف الموظف أو ينقله لمشرف تاني.
    if actor.role_code == "gs" {
        let own = actor
            .employee_id
            .clone()
            .ok_or(ApiError::Forbidden("حساب المشرف مش مربوط بملف موظف"))?;
        if current.supervisor_id.as_deref() != Some(own.as_str()) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
        if body.supervisor_id.is_some() {
            return Err(ApiError::Forbidden("المشرف العام مايغيّرش مشرف الموظف"));
        }
    }

    // H-05: تعديل تاريخي في ملف الموظف (تعيين/حالة) بعد قفل أي شهر ممنوع — التريجرز
    // في 0075 بتحرس جداول الحركات والحضور والراحة، والموظف نفسه مش من الجداول دي.
    if body.hired_at.is_some() {
        #[derive(Deserialize)]
        struct ClosedRow {
            c: i64,
        }
        let closed = bound(
            &db,
            "SELECT count(*) AS c FROM payroll_months WHERE status <> 'open'",
            &[],
        )?
        .first::<ClosedRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read payroll months"))?
        .map(|row| row.c)
        .unwrap_or(0);
        if closed > 0 {
            return Err(ApiError::Conflict(
                "فيه شهر مرتب مقفول — افتحه قبل تعديل تاريخ التعيين",
            ));
        }
    }

    // بند ٤-١ (تكملة): تعديل موقع الموظف أو ورديته فعل حساس — بيروح لطلب موافقة
    // مدير التشغيل إلا لو اللي بيعمل التعديل معاه مفتاح التجاوز بتاع النوع ده.
    // مفيش تعديل بيتنفّذ قبل الاعتماد، والرد بيقول `pending_approval` + معرّف الطلب.
    let site_differs = body
        .site_id
        .as_deref()
        .map(|value| Some(value) != current.site_id.as_deref())
        .unwrap_or(false);
    let shift_differs = body
        .shift_id
        .as_deref()
        .map(|value| value != current.shift_id)
        .unwrap_or(false);
    let mut pending: Vec<(&str, serde_json::Value)> = Vec::new();
    if site_differs && !crate::parts::attendance::approvals::can_bypass(env, &actor, "site_transfer").await? {
        pending.push((
            "site_transfer",
            serde_json::json!({ "site_id": body.site_id, "from_site_id": current.site_id }),
        ));
    }
    if shift_differs && !crate::parts::attendance::approvals::can_bypass(env, &actor, "work_time_change").await? {
        pending.push((
            "work_time_change",
            serde_json::json!({ "shift_id": body.shift_id, "from_shift_id": current.shift_id }),
        ));
    }
    if !pending.is_empty() {
        // نفس فحوص المسار المباشر: الموقع/الوردية لازم يكونوا موجودين وسارين.
        if let Some(site_id) = body.site_id.as_deref().filter(|value| !value.is_empty()) {
            ensure_exists(
                &db,
                "SELECT id FROM sites WHERE id = ?1 AND status = 'active'",
                site_id,
                "الموقع مش موجود أو مقفول",
            )
            .await?;
        }
        if let Some(shift_id) = body.shift_id.as_deref() {
            ensure_exists(
                &db,
                "SELECT id FROM shifts WHERE id = ?1 AND active = 1",
                shift_id,
                "الوردية مش موجودة أو مقفولة",
            )
            .await?;
        }
        // الطلب بيحمل نوع واحد؛ تعديلات تانية في نفس النداء كانت هتضيع، فبنرفضها بوضوح.
        let mixed = body.name_ar.is_some()
            || body.job_id.is_some()
            || body.supervisor_id.is_some()
            || body.weekly_off_day.is_some()
            || body.hired_at.is_some();
        if mixed {
            return Err(ApiError::Validation(
                "نقل الموقع أو تغيير الوردية بيروح لوحده في طلب موافقة — ابعت باقي التعديلات في نداء منفصل",
            ));
        }
        let mut request_ids: Vec<String> = Vec::new();
        for (kind, payload) in pending {
            let request_id =
                crate::parts::attendance::approvals::create_request(env, &actor, kind, Some(id), Some(id), &payload).await?;
            request_ids.push(request_id);
        }
        return http::json(
            &serde_json::json!({
                "status": "pending_approval",
                "request_ids": request_ids,
                "employee_id": id,
            }),
            202,
        );
    }

    // التغييرات المسموحة بس، وكل واحد بيتحسب لوحده عشان السجل.
    let mut changes: Vec<(&str, Option<String>, Option<String>)> = Vec::new();
    if let Some(name) = body.name_ar.as_deref() {
        let name = name.trim();
        if name.chars().count() < 3 || name.chars().count() > 80 {
            return Err(ApiError::Validation("اسم الموظف لازم يكون بين ٣ و٨٠ حرف"));
        }
        if name != current.name_ar {
            changes.push(("name_ar", Some(current.name_ar.clone()), Some(name.to_string())));
        }
    }

    let mut department = current.department.clone();
    if let Some(job_id) = body.job_id.as_deref() {
        let job = bound(
            &db,
            "SELECT department FROM job_titles WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(job_id)],
        )?
        .first::<DepartmentRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read job title"))?
        .ok_or(ApiError::Validation("الوظيفة مش موجودة"))?;
        if job_id != current.job_id {
            changes.push(("job_id", Some(current.job_id.clone()), Some(job_id.to_string())));
        }
        department = job.department;
    }

    if let Some(site_id) = body.site_id.as_deref() {
        if !site_id.is_empty() {
            ensure_exists(
                &db,
                "SELECT id FROM sites WHERE id = ?1 AND status = 'active'",
                site_id,
                "الموقع مش موجود أو مقفول",
            )
            .await?;
        }
        if Some(site_id) != current.site_id.as_deref() {
            changes.push(("site_id", current.site_id.clone(), Some(site_id.to_string())));
        }
    }
    if let Some(shift_id) = body.shift_id.as_deref() {
        ensure_exists(
            &db,
            "SELECT id FROM shifts WHERE id = ?1 AND active = 1",
            shift_id,
            "الوردية مش موجودة أو مقفولة",
        )
        .await?;
        if shift_id != current.shift_id {
            changes.push(("shift_id", Some(current.shift_id.clone()), Some(shift_id.to_string())));
        }
    }
    if let Some(supervisor_id) = body.supervisor_id.as_deref() {
        if !supervisor_id.is_empty() {
            ensure_exists(
                &db,
                "SELECT id FROM employees WHERE id = ?1",
                supervisor_id,
                "المشرف مش موجود",
            )
            .await?;
        }
        if Some(supervisor_id) != current.supervisor_id.as_deref() {
            changes.push(("supervisor_id", current.supervisor_id.clone(), Some(supervisor_id.to_string())));
        }
    }
    if let Some(day) = body.weekly_off_day {
        if Some(day) != current.weekly_off_day {
            changes.push((
                "weekly_off_day",
                current.weekly_off_day.map(|value| value.to_string()),
                Some(day.to_string()),
            ));
        }
    }
    if let Some(hired_at) = body.hired_at.as_deref() {
        if !valid_date(hired_at) {
            return Err(ApiError::Validation("تاريخ التعيين غلط — لازم YYYY-MM-DD أو تاريخ ووقت"));
        }
        if hired_at != current.hired_at {
            changes.push(("hired_at", Some(current.hired_at.clone()), Some(hired_at.to_string())));
        }
    }

    if changes.is_empty() {
        return http::json(&serde_json::json!({ "id": current.id, "changed": Vec::<String>::new() }), 200);
    }

    // كل التغييرات + سجلها + التدقيق في معاملة واحدة.
    let mut statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
    let set_name = body.name_ar.as_deref().map(str::trim);
    // الشرط جوه جملة الـUPDATE نفسها: الموقع/الوردية لازم يكونوا لسه نشطين في لحظة الكتابة.
    let final_site = if body.site_id.is_some() { body.site_id.clone() } else { current.site_id.clone() };
    let final_shift = body.shift_id.clone().unwrap_or_else(|| current.shift_id.clone());
    statements.push((
        "UPDATE employees SET
            name_ar = coalesce(?1, name_ar),
            job_id = coalesce(?2, job_id),
            department = coalesce(?3, department),
            site_id = CASE WHEN ?10 = 1 THEN ?4 ELSE site_id END,
            shift_id = coalesce(?5, shift_id),
            supervisor_id = CASE WHEN ?11 = 1 THEN ?6 ELSE supervisor_id END,
            weekly_off_day = CASE WHEN ?7 IS NULL THEN weekly_off_day ELSE ?7 END,
            hired_at = coalesce(?8, hired_at),
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
          WHERE id = ?9
            AND EXISTS (SELECT 1 FROM shifts WHERE id = ?12 AND active = 1)
            AND (?13 IS NULL OR EXISTS (SELECT 1 FROM sites WHERE id = ?13 AND status = 'active'))",
        vec![
            opt(&set_name.map(str::to_string)),
            opt(&body.job_id),
            wasm_bindgen::JsValue::from_str(&department),
            opt(&body.site_id),
            opt(&body.shift_id),
            opt(&body.supervisor_id),
            match body.weekly_off_day {
                Some(day) => wasm_bindgen::JsValue::from_f64(day as f64),
                None => wasm_bindgen::JsValue::NULL,
            },
            opt(&body.hired_at),
            wasm_bindgen::JsValue::from_str(&current.id),
            wasm_bindgen::JsValue::from_f64(if body.site_id.is_some() { 1.0 } else { 0.0 }),
            wasm_bindgen::JsValue::from_f64(if body.supervisor_id.is_some() { 1.0 } else { 0.0 }),
            wasm_bindgen::JsValue::from_str(&final_shift),
            opt(&final_site),
        ],
    ));

    for (field, old, new) in &changes {
        statements.push((
            "INSERT INTO employee_profile_events (id, employee_id, field, old_value, new_value, actor_user_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            vec![
                wasm_bindgen::JsValue::from_str(&crate::parts::security::session::uuid_like()?),
                wasm_bindgen::JsValue::from_str(&current.id),
                wasm_bindgen::JsValue::from_str(field),
                opt(old),
                opt(new),
                wasm_bindgen::JsValue::from_str(&actor.id),
            ],
        ));
    }

    // لو الـUPDATE مالوش صف (الموقع/الوردية اتقفلوا في نفس اللحظة) بنفشل المعاملة كلها.
    statements.insert(
        1,
        (
            "INSERT INTO guard_abort (marker)
             SELECT 'state_changed' WHERE NOT EXISTS (
               SELECT 1 FROM employees WHERE id = ?1
                 AND EXISTS (SELECT 1 FROM shifts WHERE id = ?2 AND active = 1)
                 AND (?3 IS NULL OR EXISTS (SELECT 1 FROM sites WHERE id = ?3 AND status = 'active'))
             )",
            vec![
                wasm_bindgen::JsValue::from_str(&current.id),
                wasm_bindgen::JsValue::from_str(&final_shift),
                opt(&final_site),
            ],
        ),
    );
    let fields: Vec<String> = changes.iter().map(|(field, _, _)| (*field).to_string()).collect();
    statements.push((
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         SELECT ?1, ?2, 'employee.update', 'employee', ?3, ?4, ?5
         WHERE EXISTS (SELECT 1 FROM employees WHERE id = ?3)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&actor.role_code),
            wasm_bindgen::JsValue::from_str(&current.id),
            wasm_bindgen::JsValue::from_str(&fields.join(",")),
            wasm_bindgen::JsValue::from_str(&fields.join(",")),
        ],
    ));

    if run_batch_n(&db, statements).await.is_err() {
        // الفشل هنا معناه إن الشرط جوه الـUPDATE مالقاش صف: الموقع/الوردية اتقفلوا في نفس اللحظة.
        let site_ok = match final_site.as_deref() {
            Some(site) => bound(
                &db,
                "SELECT id FROM sites WHERE id = ?1 AND status = 'active'",
                &[wasm_bindgen::JsValue::from_str(site)],
            )?
            .first::<IdRow>(None)
            .await
            .map_err(|_| ApiError::Internal("failed to read site"))?
            .is_some(),
            None => true,
        };
        let shift_ok = bound(
            &db,
            "SELECT id FROM shifts WHERE id = ?1 AND active = 1",
            &[wasm_bindgen::JsValue::from_str(&final_shift)],
        )?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read shift"))?
        .is_some();
        if !site_ok || !shift_ok {
            return Err(ApiError::Validation("الموقع أو الوردية اتقفلوا — جرّب تاني"));
        }
        return Err(ApiError::Internal("failed to update employee"));
    }

    http::json(&serde_json::json!({ "id": current.id, "changed": fields, "department": department }), 200)
}

#[derive(Deserialize)]
struct CurrentRow {
    id: String,
    name_ar: String,
    job_id: String,
    department: String,
    site_id: Option<String>,
    shift_id: String,
    supervisor_id: Option<String>,
    weekly_off_day: Option<i64>,
    hired_at: String,
}

// ---------------------------------------------------------------------------
// بند ٧: حالة الموظف (active / suspended / left) بانتقالات مسموحة وعلامة فريدة
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct StatusBody {
    status: String,
    reason: Option<String>,
    /// علامة الطلب: نفس العلامة مرتين = نفس الانتقال، مش انتقال جديد.
    op_id: String,
}

#[derive(Deserialize)]
struct StatusRow {
    status: String,
}

#[derive(Deserialize)]
struct StatusRow2 {
    supervisor_id: Option<String>,
}

/// `POST /v1/employees/:id/status`
pub async fn set_employee_status(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.edit").await?;
    let body: StatusBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الحالة غير صحيحة"))?;

    let target = body.status.as_str();
    if !matches!(target, "active" | "suspended" | "left") {
        return Err(ApiError::Validation("حالة غير معروفة"));
    }
    let op_id = body.op_id.trim();
    if op_id.len() < 8 {
        return Err(ApiError::Validation("علامة الطلب ناقصة"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let current = bound(
        &db,
        "SELECT status FROM employees WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .ok_or(ApiError::NotFound)?;

    // H-04: المشرف العام بيغيّر حالة موظفينه بس.
    if actor.role_code == "gs" {
        let own = actor
            .employee_id
            .clone()
            .ok_or(ApiError::Forbidden("حساب المشرف مش مربوط بملف موظف"))?;
        let supervised = bound(
            &db,
            "SELECT supervisor_id FROM employees WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(id)],
        )?
        .first::<StatusRow2>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read employee"))?
        .and_then(|row| row.supervisor_id);
        if supervised.as_deref() != Some(own.as_str()) {
            return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
        }
    }

    // H-05: تغيير الحالة بيأثر في المرتب (الانصراف يقفل الأيام اللي بعده)، فلو فيه
    // شهر مرتب مقفول التغيير بيترفض بنفس رسالة حارس الشهر.
    {
        #[derive(Deserialize)]
        struct ClosedRow {
            c: i64,
        }
        let closed = bound(
            &db,
            "SELECT count(*) AS c FROM payroll_months WHERE status <> 'open'",
            &[],
        )?
        .first::<ClosedRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read payroll months"))?
        .map(|row| row.c)
        .unwrap_or(0);
        if closed > 0 {
            return Err(ApiError::Conflict(
                "فيه شهر مرتب مقفول — افتحه قبل تغيير حالة الموظف",
            ));
        }
    }

    // الانتقالات المسموحة بس. `left` نهائية.
    let allowed = match current.status.as_str() {
        "active" => matches!(target, "suspended" | "left"),
        "suspended" => matches!(target, "active" | "left"),
        _ => false,
    };
    if !allowed {
        return Err(ApiError::Conflict("الانتقال ده مش مسموح"));
    }

    let effective_at = crate::parts::security::session::now_iso();
    let result = run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO employee_status_history (id, employee_id, status, effective_at, reason, changed_by_user_id, op_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                vec![
                    wasm_bindgen::JsValue::from_str(&crate::parts::security::session::uuid_like()?),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(target),
                    wasm_bindgen::JsValue::from_str(&effective_at),
                    opt(&body.reason),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(op_id),
                ],
            ),
            (
                "UPDATE employees SET status = ?1, left_at = CASE WHEN ?1 = 'left' THEN ?2 ELSE left_at END,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE id = ?3 AND status = ?4",
                vec![
                    wasm_bindgen::JsValue::from_str(target),
                    wasm_bindgen::JsValue::from_str(&effective_at),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&current.status),
                ],
            ),
            // بند ٥٦: موظف مش نشط ما يفضلش مشرف على أي موقع. صفوف الإشراف بتتشال
            // مع تغيير الحالة، والفحص في `scope_site_ids` بيمسك لو الوظيفة اتغيرت.
            (
                "DELETE FROM site_supervisors WHERE employee_id = ?1 AND ?2 <> 'active'",
                vec![
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(target),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'employee.status', 'employee', ?3, ?4, ?5
                 WHERE EXISTS (SELECT 1 FROM employees WHERE id = ?3 AND status = ?5)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&current.status),
                    wasm_bindgen::JsValue::from_str(target),
                ],
            ),
        ],
    )
    .await;
    if result.is_err() {
        return Err(ApiError::Conflict("الانتقال ده اتسجل قبل كده"));
    }

    http::json(&serde_json::json!({ "id": id, "status": target }), 200)
}

// ---------------------------------------------------------------------------
// بند ٨: المرتب بتاريخ سريان — من أول الشهر اللي بعد التعديل
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SalaryBody {
    basic_piasters: i64,
    extra_shift_price_piasters: Option<i64>,
}

/// `POST /v1/employees/:id/salary`
pub async fn set_salary(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.salary.edit").await?;

    // الموظف نفسه ممنوع يعدّل مرتبه (حتى لو عنده الصلاحية بالغلط).
    if actor.employee_id.as_deref() == Some(id) {
        return Err(ApiError::Forbidden("ممنوع تعدّل مرتبك بنفسك"));
    }

    // تاريخ السريان بيتحدد من السيرفر (أول مرتب = الشهر الحالي، وأي تعديل = الشهر اللي بعده)،
    // فأي محاولة تحديده من الجسم بترفض صراحةً. قبل كده كان الحقل بيتجاهَل بصمت، وده فخ:
    // اللي بيبعت تاريخ قديم كان بيفتكر إنه اتسجّل وهو ما اتسجّلش.
    let raw: serde_json::Value = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات المرتب غير صحيحة"))?;
    if raw.get("effective_from").is_some() || raw.get("effective_date").is_some() {
        return Err(ApiError::Validation(
            "تاريخ سريان المرتب بيتحدد من السيرفر (أول مرتب = الشهر الحالي، وأي تعديل = الشهر اللي بعده) — مينفعش يتحدد من الطلب",
        ));
    }
    let body: SalaryBody = serde_json::from_value(raw)
        .map_err(|_| ApiError::Validation("بيانات المرتب غير صحيحة"))?;
    if body.basic_piasters < 0 || body.extra_shift_price_piasters.unwrap_or(0) < 0 {
        return Err(ApiError::Validation("قيم المرتب لازم تكون موجبة"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let exists = bound(
        &db,
        "SELECT id FROM employees WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }

    // أول مرتب للموظف بيسري من أول الشهر الحالي (عشان يتحسب في مرتب الشهر الجاري)،
    // وأي تعديل بعد كده بيسري من أول الشهر اللي بعده — قاعدة ٢٠ ديسمبر ٢٠٢٦.
    let has_salary = bound(
        &db,
        "SELECT id FROM employee_salaries WHERE employee_id = ?1 LIMIT 1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read salary history"))?
    .is_some();
    let effective_from = if has_salary {
        next_month_first_day()?
    } else {
        current_month_first_day()?
    };
    let result = run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO employee_salaries (id, employee_id, basic_piasters, extra_shift_price_piasters,
                                                effective_from, created_by_user_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                vec![
                    wasm_bindgen::JsValue::from_str(&crate::parts::security::session::uuid_like()?),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_f64(body.basic_piasters as f64),
                    wasm_bindgen::JsValue::from_f64(body.extra_shift_price_piasters.unwrap_or(0) as f64),
                    wasm_bindgen::JsValue::from_str(&effective_from),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'employee.salary', 'employee', ?3, 'none', ?4
                 WHERE EXISTS (SELECT 1 FROM employee_salaries WHERE employee_id = ?3 AND effective_from = ?4)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&effective_from),
                ],
            ),
        ],
    )
    .await;
    if result.is_err() {
        return Err(ApiError::Conflict("فيه مرتب مسجّل بنفس تاريخ السريان"));
    }

    http::json(
        &serde_json::json!({
            "employee_id": id,
            "effective_from": effective_from,
            "basic_piasters": body.basic_piasters,
            "extra_shift_price_piasters": body.extra_shift_price_piasters.unwrap_or(0),
        }),
        201,
    )
}

/// أول يوم في الشهر الحالي **بتوقيت القاهرة** — بصيغة YYYY-MM-DD.
///
/// التوقيت مهم: آخر ساعات الشهر في القاهرة بتوافق الشهر اللي بعده في UTC.
fn current_month_first_day() -> Result<String, ApiError> {
    let today = crate::parts::attendance::leaves::today_cairo()?;
    Ok(format!("{}-01", &today[0..7]))
}

/// أول يوم في الشهر اللي بعد الشهر الحالي **بتوقيت القاهرة** — بصيغة YYYY-MM-DD.
fn next_month_first_day() -> Result<String, ApiError> {
    let today = crate::parts::attendance::leaves::today_cairo()?;
    Ok(next_month_first_day_for(&today))
}

/// أول يوم في الشهر اللي بعد تاريخ محلي (`YYYY-MM-DD`) — دالة نقية عشان تتختبر.
fn next_month_first_day_for(local_date: &str) -> String {
    let year: i32 = local_date.get(0..4).and_then(|part| part.parse().ok()).unwrap_or(2026);
    let month: i32 = local_date.get(5..7).and_then(|part| part.parse().ok()).unwrap_or(1);
    let (year, month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    format!("{year:04}-{month:02}-01")
}

// ---------------------------------------------------------------------------
// بند ٩ + ١٠: صورة الموظف وبطاقة الرقم القومي
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ImageBody {
    mime_type: String,
    /// الصورة بترميز base64 (حد أقصى ٢٥٦ كيلو بعد الفك).
    data: String,
}

/// `PUT /v1/employees/:id/photo` — صورة واحدة، والقديمة بتتشال.
pub async fn put_photo(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = authenticate(&req, env).await?;
    let is_self = actor.employee_id.as_deref() == Some(id);
    let permissions = permissions_of(env, &actor.id).await?;
    let can_edit = permissions.iter().any(|key| key == "employees.edit");
    if !(is_self || can_edit || matches!(actor.role_code.as_str(), "ops" | "deputy")) {
        return Err(ApiError::Forbidden("مش مسموح ترفع صورة للموظف ده"));
    }

    let body: ImageBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الصورة غير صحيحة"))?;
    let image = super::media::decode(&body.mime_type, &body.data)?;

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let exists = bound(&db, "SELECT id FROM employees WHERE id = ?1", &[wasm_bindgen::JsValue::from_str(id)])?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read employee"))?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }

    // بصمة الصورة القديمة بتتسجل في التدقيق قبل الاستبدال.
    let previous = bound(
        &db,
        "SELECT sha256 FROM employee_photos WHERE employee_id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<ShaRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read photo"))?
    .map(|row| row.sha256)
    .unwrap_or_else(|| "none".to_string());

    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO employee_photos (employee_id, mime_type, byte_size, sha256, image, uploaded_by_user_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(employee_id) DO UPDATE SET
                   mime_type = excluded.mime_type, byte_size = excluded.byte_size,
                   sha256 = excluded.sha256, image = excluded.image,
                   uploaded_by_user_id = excluded.uploaded_by_user_id,
                   uploaded_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
                vec![
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&body.mime_type),
                    wasm_bindgen::JsValue::from_f64(image.bytes.len() as f64),
                    wasm_bindgen::JsValue::from_str(&image.sha256),
                    js_sys::Uint8Array::from(image.bytes.as_slice()).into(),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'employee.photo', 'employee', ?3, ?4, ?5
                 WHERE EXISTS (SELECT 1 FROM employee_photos WHERE employee_id = ?3 AND sha256 = ?5)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&previous),
                    wasm_bindgen::JsValue::from_str(&image.sha256),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to store photo"))?;

    http::json(&serde_json::json!({ "employee_id": id, "sha256": image.sha256 }), 200)
}

#[derive(Deserialize)]
struct ShaRow {
    sha256: String,
}

/// `PUT /v1/employees/:id/id-cards/:side` — وجه وضهر، اختيارية.
/// المشرف العام ممنوع منها حتى لموظفيه.
pub async fn put_id_card(mut req: Request, env: &Env, id: &str, side: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.edit").await?;
    if actor.role_code == "gs" {
        return Err(ApiError::Forbidden("بطاقة الرقم القومي ممنوعة على المشرف العام"));
    }
    if !matches!(side, "front" | "back") {
        return Err(ApiError::Validation("الوجه لازم يكون front أو back"));
    }
    let body: ImageBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الصورة غير صحيحة"))?;
    let image = super::media::decode(&body.mime_type, &body.data)?;

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let exists = bound(&db, "SELECT id FROM employees WHERE id = ?1", &[wasm_bindgen::JsValue::from_str(id)])?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read employee"))?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }

    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO employee_id_cards (employee_id, side, mime_type, byte_size, sha256, image, uploaded_by_user_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(employee_id, side) DO UPDATE SET
                   mime_type = excluded.mime_type, byte_size = excluded.byte_size,
                   sha256 = excluded.sha256, image = excluded.image,
                   uploaded_by_user_id = excluded.uploaded_by_user_id,
                   uploaded_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
                vec![
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(side),
                    wasm_bindgen::JsValue::from_str(&body.mime_type),
                    wasm_bindgen::JsValue::from_f64(image.bytes.len() as f64),
                    wasm_bindgen::JsValue::from_str(&image.sha256),
                    js_sys::Uint8Array::from(image.bytes.as_slice()).into(),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'employee.id_card', 'employee', ?3, ?4, ?5
                 WHERE EXISTS (SELECT 1 FROM employee_id_cards WHERE employee_id = ?3 AND side = ?4)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(side),
                    wasm_bindgen::JsValue::from_str(&image.sha256),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to store id card"))?;

    http::json(&serde_json::json!({ "employee_id": id, "side": side, "sha256": image.sha256 }), 200)
}

// ---------------------------------------------------------------------------
// بند ١١: المسميات والمواقع والورديات، وإغلاق الموقع (بدون حذف)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct JobTitleBody {
    name_ar: String,
    department: String,
}

/// `POST /v1/job-titles`
pub async fn create_job_title(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    require(&req, env, "employees.edit").await?;
    let body: JobTitleBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الوظيفة غير صحيحة"))?;
    let name = body.name_ar.trim();
    let department = body.department.trim();
    if !(2..=60).contains(&name.chars().count()) || !(2..=60).contains(&department.chars().count()) {
        return Err(ApiError::Validation("اسم الوظيفة والقسم لازم يكونوا بين ٢ و٦٠ حرف"));
    }
    let db = env.d1("DB").map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let id = crate::parts::security::session::uuid_like()?;
    let result = run_batch_n(
        &db,
        vec![(
            "INSERT INTO job_titles (id, name_ar, department) VALUES (?1, ?2, ?3)",
            vec![
                wasm_bindgen::JsValue::from_str(&id),
                wasm_bindgen::JsValue::from_str(name),
                wasm_bindgen::JsValue::from_str(department),
            ],
        )],
    )
    .await;
    if result.is_err() {
        return Err(ApiError::Conflict("فيه وظيفة بنفس الاسم"));
    }
    http::json(&serde_json::json!({ "id": id, "name_ar": name, "department": department }), 201)
}


// ---------------------------------------------------------------------------
// بند ١٢: حذف الموظف نهائيًا — كل حاجة في معاملة واحدة، والكود يفضل محجوز
// ---------------------------------------------------------------------------

/// `DELETE /v1/employees/:id`
pub async fn delete_employee(req: &Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.delete").await?;
    let db = env.d1("DB").map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let exists = bound(&db, "SELECT id FROM employees WHERE id = ?1", &[wasm_bindgen::JsValue::from_str(id)])?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read employee"))?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }

    // الترتيب: الأبناء الأول، وبعدين الموظف، وحساب الدخول بيتقفل ويتفضّى (مش بيتحذف
    // عشان سجل التدقيق يفضل مفهوم). الحجز في `employee_code_reservations` ما بيتلمسش.
    run_batch_n(
        &db,
        vec![
            ("DELETE FROM employee_salaries WHERE employee_id = ?1", vec![wasm_bindgen::JsValue::from_str(id)]),
            ("DELETE FROM employee_status_history WHERE employee_id = ?1", vec![wasm_bindgen::JsValue::from_str(id)]),
            ("DELETE FROM employee_id_cards WHERE employee_id = ?1", vec![wasm_bindgen::JsValue::from_str(id)]),
            ("DELETE FROM employee_photos WHERE employee_id = ?1", vec![wasm_bindgen::JsValue::from_str(id)]),
            ("DELETE FROM employee_profile_events WHERE employee_id = ?1", vec![wasm_bindgen::JsValue::from_str(id)]),
            ("UPDATE site_supervisors SET employee_id = NULL WHERE employee_id = ?1", vec![wasm_bindgen::JsValue::from_str(id)]),
            (
                "UPDATE users SET status = 'disabled', mobile_enc = NULL, mobile_hash = NULL,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE employee_id = ?1",
                vec![wasm_bindgen::JsValue::from_str(id)],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'employee.delete', 'employee', ?3, 'deleted', 'code_reserved'
                 WHERE EXISTS (SELECT 1 FROM employees WHERE id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(id),
                ],
            ),
            ("DELETE FROM employees WHERE id = ?1", vec![wasm_bindgen::JsValue::from_str(id)]),
        ],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to delete employee"))?;

    http::json(&serde_json::json!({ "id": id, "deleted": true, "code_reserved": true }), 200)
}

// ---------------------------------------------------------------------------
// بند ١٣: استيراد الموظفين — كل الصفوف أو مفيش، وتقرير أخطاء قبل أي كتابة
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ImportBody {
    /// صفوف الاستيراد: كل صف فيه name_ar, mobile, national_id, job, shift, hired_at,
    /// واختياري site, supervisor_code, weekly_off_day. `job`/`shift`/`site` ممكن
    /// يكونوا معرّف أو اسم.
    rows: Vec<ImportRow>,
    /// فحص بس من غير أي كتابة.
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, Clone)]
struct ImportRow {
    name_ar: String,
    mobile: String,
    national_id: String,
    job: String,
    shift: String,
    hired_at: String,
    site: Option<String>,
    supervisor_code: Option<String>,
    weekly_off_day: Option<i64>,
}

#[derive(Serialize)]
struct ImportError {
    row: usize,
    field: String,
    reason: String,
}

#[derive(Deserialize)]
struct NameRow {
    id: String,
}

/// `POST /v1/employees/import`
pub async fn import_employees(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.create").await?;
    // H-04 (المراجعة الشاملة): المشرف العام بيستورد تحت إشرافه هو بس — نفس قاعدة الإنشاء
    // المفرد. `supervisor_code` بتاعه هو المسموح، وأي كود تاني بيترفض قبل أي كتابة.
    let gs_own: Option<String> = if actor.role_code == "gs" {
        Some(
            actor
                .employee_id
                .clone()
                .ok_or(ApiError::Forbidden("حساب المشرف مش مربوط بملف موظف"))?,
        )
    } else {
        None
    };
    let body: ImportBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("ملف الاستيراد غير صحيح"))?;
    if body.rows.is_empty() {
        return Err(ApiError::Validation("الملف فاضي"));
    }
    if body.rows.len() > 500 {
        return Err(ApiError::Validation("حد الاستيراد ٥٠٠ صف في المرة"));
    }

    let db = env.d1("DB").map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let mut errors: Vec<ImportError> = Vec::new();
    let mut seen_mobiles: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut seen_nationals: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut prepared: Vec<Prepared> = Vec::new();

    for (index, row) in body.rows.iter().enumerate() {
        let row_number = index + 1;
        let mut ok = true;

        let name = row.name_ar.trim().to_string();
        if !(3..=80).contains(&name.chars().count()) {
            errors.push(ImportError { row: row_number, field: "name_ar".into(), reason: "الاسم لازم بين ٣ و٨٠ حرف".into() });
            ok = false;
        }

        let mobile = match mobile::normalize(&row.mobile) {
            Ok(value) => Some(value),
            Err(_) => {
                errors.push(ImportError { row: row_number, field: "mobile".into(), reason: "رقم موبايل غير صحيح".into() });
                ok = false;
                None
            }
        };
        let national = field_crypto::normalize(&row.national_id);
        if national.chars().count() != 14 {
            errors.push(ImportError { row: row_number, field: "national_id".into(), reason: "الرقم القومي لازم ١٤ رقم".into() });
            ok = false;
        }

        let mut mobile_index = None;
        let mut national_index = None;
        if let Some(mobile) = mobile.as_deref() {
            mobile_index = Some(mobile::blind_index(env, mobile)?);
            if !seen_mobiles.insert(mobile_index.clone().unwrap_or_default()) {
                errors.push(ImportError { row: row_number, field: "mobile".into(), reason: "مكرر جوه الملف".into() });
                ok = false;
            }
        }
        if national.chars().count() == 14 {
            national_index = Some(field_crypto::blind_index(env, &national)?);
            if !seen_nationals.insert(national_index.clone().unwrap_or_default()) {
                errors.push(ImportError { row: row_number, field: "national_id".into(), reason: "مكرر جوه الملف".into() });
                ok = false;
            }
        }

        let job = resolve(&db, "job_titles", &row.job).await?;
        let job = match job {
            Some((id, department)) => Some((id, department)),
            None => {
                errors.push(ImportError { row: row_number, field: "job".into(), reason: "الوظيفة مش موجودة".into() });
                ok = false;
                None
            }
        };
        let shift = resolve(&db, "shifts", &row.shift).await?.map(|(id, _)| id);
        if shift.is_none() {
            errors.push(ImportError { row: row_number, field: "shift".into(), reason: "الوردية مش موجودة".into() });
            ok = false;
        }
        let mut site_id = None;
        if let Some(site) = row.site.as_deref().filter(|value| !value.trim().is_empty()) {
            site_id = resolve(&db, "sites", site).await?.map(|(id, _)| id);
            if site_id.is_none() {
                errors.push(ImportError { row: row_number, field: "site".into(), reason: "الموقع مش موجود".into() });
                ok = false;
            }
        }
        let mut supervisor_id = gs_own.clone();
        if let (Some(own), Some(code)) = (gs_own.as_deref(), row.supervisor_code.as_deref().filter(|value| !value.trim().is_empty())) {
            // المشرف العام: كود غيره مرفوض، وكوده مقبول (وهو المفروض أصلاً).
            let found = bound(
                &db,
                "SELECT id FROM employees WHERE code = ?1",
                &[wasm_bindgen::JsValue::from_str(code.trim())],
            )?
            .first::<IdRow>(None)
            .await
            .map_err(|_| ApiError::Internal("failed to read supervisor"))?;
            if found.map(|value| value.id).as_deref() != Some(own) {
                errors.push(ImportError {
                    row: row_number,
                    field: "supervisor_code".into(),
                    reason: "المشرف العام بيستورد تحت إشرافه هو بس".into(),
                });
                ok = false;
            }
        } else if let Some(code) = row.supervisor_code.as_deref().filter(|value| !value.trim().is_empty()) {
            let found = bound(
                &db,
                "SELECT id FROM employees WHERE code = ?1",
                &[wasm_bindgen::JsValue::from_str(code.trim())],
            )?
            .first::<IdRow>(None)
            .await
            .map_err(|_| ApiError::Internal("failed to read supervisor"))?;
            supervisor_id = found.map(|value| value.id);
            if supervisor_id.is_none() {
                errors.push(ImportError { row: row_number, field: "supervisor_code".into(), reason: "كود المشرف مش موجود".into() });
                ok = false;
            }
        }
        if let Some(day) = row.weekly_off_day {
            if !(0..=6).contains(&day) {
                errors.push(ImportError { row: row_number, field: "weekly_off_day".into(), reason: "يوم الراحة لازم من ٠ لـ٦".into() });
                ok = false;
            }
        }
        // نفس قواعد الـtrigger: التاريخ الغلط بيتكشف هنا، مش بعد حجز الأكواد.
        if !valid_date(&row.hired_at) {
            errors.push(ImportError { row: row_number, field: "hired_at".into(), reason: "تاريخ التعيين غير صحيح".into() });
            ok = false;
        }

        // التكرار مع الموجود في القاعدة (على البصمة).
        if let (Some(mobile_index), Some(national_index)) = (mobile_index.as_deref(), national_index.as_deref()) {
            let duplicate = bound(
                &db,
                "SELECT count(*) AS c FROM employees WHERE mobile_hash = ?1 OR national_id_hash = ?2",
                &[
                    wasm_bindgen::JsValue::from_str(mobile_index),
                    wasm_bindgen::JsValue::from_str(national_index),
                ],
            )?
            .first::<CountRow>(None)
            .await
            .map_err(|_| ApiError::Internal("failed to check duplicates"))?
            .map(|value| value.c)
            .unwrap_or(0);
            if duplicate > 0 {
                errors.push(ImportError { row: row_number, field: "mobile".into(), reason: "الموبايل أو الرقم القومي موجود بالفعل".into() });
                ok = false;
            }
        }

        if ok {
            if let (Some(mobile), Some(mobile_index), Some(national_index), Some((job_id, department)), Some(shift_id)) =
                (mobile.as_deref(), mobile_index, national_index, job, shift)
            {
                prepared.push(Prepared {
                    name_ar: name,
                    mobile: mobile.to_string(),
                    mobile_index,
                    national_index,
                    national_id: national.clone(),
                    job_id,
                    department,
                    shift_id,
                    site_id,
                    supervisor_id,
                    weekly_off_day: row.weekly_off_day,
                    hired_at: row.hired_at.clone(),
                });
            }
        }
    }

    // كل الصفوف أو مفيش: أي خطأ = مفيش أي كتابة.
    if !errors.is_empty() {
        return http::json(
            &serde_json::json!({ "ok": false, "total": body.rows.len(), "valid": prepared.len(), "errors": errors }),
            422,
        );
    }
    if body.dry_run {
        return http::json(
            &serde_json::json!({ "ok": true, "dry_run": true, "total": body.rows.len(), "valid": prepared.len(), "errors": Vec::<ImportError>::new() }),
            200,
        );
    }

    // الأكواد: المحجوز والمستخدم بنجمعه الأول، وبعدين كل صف بياخد كود فاضي ومش مكرر جوه الملف.
    let mut taken: HashSet<String> = HashSet::new();
    let reserved = bound(&db, "SELECT code FROM employee_code_reservations", &[])?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read code reservations"))?
        .results::<CodeRow>()
        .map_err(|_| ApiError::Internal("failed to read code reservations"))?;
    taken.extend(reserved.into_iter().map(|row| row.code));
    let used = bound(&db, "SELECT code FROM employees", &[])?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read employee codes"))?
        .results::<CodeRow>()
        .map_err(|_| ApiError::Internal("failed to read employee codes"))?;
    taken.extend(used.into_iter().map(|row| row.code));

    // التشفير مرة واحدة لكل صف (مش مع كل إعادة محاولة).
    let mut encrypted: Vec<(String, String)> = Vec::with_capacity(prepared.len());
    for row in &prepared {
        encrypted.push((
            field_crypto::encrypt(env, &row.mobile)?,
            field_crypto::encrypt(env, &row.national_id)?,
        ));
    }

    // الحجز والكتابة في **معاملة واحدة**: لو أي صف فشل، كل الحجوزات بترجع معاه.
    // ولو كود اتاخد في نفس اللحظة من مسار تاني، بنعيد المحاولة بأكواد تانية (٥ محاولات).
    let mut created: Vec<serde_json::Value> = Vec::new();
    let mut done = false;
    let mut attempts = 0;
    while attempts < 5 && !done {
        attempts += 1;
        created.clear();
        let mut chosen: HashSet<String> = HashSet::new();
        let mut codes: Vec<String> = Vec::with_capacity(prepared.len());
        let mut statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
        for (row, (mobile_encrypted, national_encrypted)) in prepared.iter().zip(encrypted.iter()) {
            // كود فاضي ومش مكرر جوه الملف.
            let mut code = super::code::candidate()?;
            let mut tries = 0;
            while taken.contains(&code) || chosen.contains(&code) {
                code = super::code::candidate()?;
                tries += 1;
                if tries > 500 {
                    return Err(ApiError::Internal("failed to allocate employee code"));
                }
            }
            chosen.insert(code.clone());
            codes.push(code.clone());

            let employee_id = crate::parts::security::session::uuid_like()?;
            created.push(serde_json::json!({ "id": employee_id, "code": code, "name_ar": row.name_ar }));
            statements.push((
                "INSERT INTO employees (id, code, name_ar, job_id, department, site_id, shift_id,
                                        supervisor_id, weekly_off_day, status, hired_at,
                                        national_id_enc, national_id_hash, mobile_enc, mobile_hash)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'active', ?10, ?11, ?12, ?13, ?14
                  WHERE EXISTS (SELECT 1 FROM shifts WHERE id = ?7 AND active = 1)
                    AND (?6 IS NULL OR EXISTS (SELECT 1 FROM sites WHERE id = ?6 AND status = 'active'))",
                vec![
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(&code),
                    wasm_bindgen::JsValue::from_str(&row.name_ar),
                    wasm_bindgen::JsValue::from_str(&row.job_id),
                    wasm_bindgen::JsValue::from_str(&row.department),
                    opt(&row.site_id),
                    wasm_bindgen::JsValue::from_str(&row.shift_id),
                    opt(&row.supervisor_id),
                    match row.weekly_off_day {
                        Some(day) => wasm_bindgen::JsValue::from_f64(day as f64),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                    wasm_bindgen::JsValue::from_str(&row.hired_at),
                    wasm_bindgen::JsValue::from_str(national_encrypted),
                    wasm_bindgen::JsValue::from_str(&row.national_index),
                    wasm_bindgen::JsValue::from_str(mobile_encrypted),
                    wasm_bindgen::JsValue::from_str(&row.mobile_index),
                ],
            ));
            // سجل الحالة **بعد** إنشاء الموظف، عشان الصف يلاقيه.
            statements.push((
                "INSERT INTO employee_status_history (id, employee_id, status, effective_at, changed_by_user_id)
                 VALUES (?1, ?2, 'active', ?3, ?4)",
                vec![
                    wasm_bindgen::JsValue::from_str(&crate::parts::security::session::uuid_like()?),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(&row.hired_at),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ));
            // الحجز مربوط بوجود الموظف فعلاً: لو الموظف ما اتكتبش (موقع/وردية مقفولة) الحجز ما بيتكتبش.
            statements.push((
                "INSERT INTO employee_code_reservations (code, employee_id)
                 SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM employees WHERE id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(&code),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                ],
            ));
            // حارس: لو أي صف ما اتكتبش، المعاملة كلها بترجع (عمود NOT NULL في audit_log).
            statements.push((
                "INSERT INTO guard_abort (marker)
                 SELECT 'state_changed' WHERE NOT EXISTS (SELECT 1 FROM employees WHERE id = ?1)",
                vec![wasm_bindgen::JsValue::from_str(&employee_id)],
            ));
        }
        if crate::parts::security::routes::fault(&req, cfg, "employee_tx")? {
            // عطل محقون في آخر خطوة: المعاملة كلها بترجع — صفر موظفين وصفر حجوزات.
            statements.push(("INSERT INTO audit_log (actor_user_id) VALUES (NULL)", Vec::new()));
        }
        statements.push((
            "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
             VALUES (?1, ?2, 'employee.import', 'employee', NULL, 'none', ?3)",
            vec![
                wasm_bindgen::JsValue::from_str(&actor.id),
                wasm_bindgen::JsValue::from_str(&actor.role_code),
                wasm_bindgen::JsValue::from_str(&format!("imported:{}", prepared.len())),
            ],
        ));

        // عطل محقون للاختبار: بنحجز أول كود من برّه المعاملة، فالحجز جوه المعاملة يفشل
        // وإعادة المحاولة تختار كود تاني. المحاولة الأولى بس.
        if attempts == 1 && crate::parts::security::routes::fault(&req, cfg, "import_code_conflict")? {
            if let Some(code) = codes.first() {
                bound(
                    &db,
                    "INSERT INTO employee_code_reservations (code) VALUES (?1)",
                    &[wasm_bindgen::JsValue::from_str(code)],
                )?
                .run()
                .await
                .map_err(|_| ApiError::Internal("failed to reserve conflicting code"))?;
                taken.insert(code.clone());
            }
        }

        match run_batch_raw(&db, statements).await {
            Ok(_) => done = true,
            Err(text) => {
                // تصنيف: إعادة المحاولة بس لما الفشل يكون تعارض كود.
                // أي فشل تاني (بيانات، قيد تاني) بيرجع زي ما هو مش بيتحول لمحاولة جديدة.
                let code_conflict = text.contains("employee_code_reservations")
                    || text.contains("UNIQUE constraint failed: employees.code");
                if !code_conflict {
                    worker::console_error!("import failed: {text}");
                    // حارس الصفوف (0078) بيرمي `guard_abort`: السبب الحقيقي إن وردية/موقع
                    // اتغيّروا أثناء الاستيراد — ٤٠٩ برسالة واضحة بدل ٥٠٠.
                    if text.contains("guard_abort") {
                        return Err(ApiError::Conflict(
                            "وردية أو موقع اتغيّر أثناء الاستيراد — أعد المحاولة",
                        ));
                    }
                    // حارس الصفوف: موقع/وردية اتقفلوا (قبل الطلب أو في نفس اللحظة) → ٤٢٢ مش ٥٠٠.
                    // بنفحص **كل** الصفوف، مش أول كام صف.
                    let mut site_set: HashSet<String> = HashSet::new();
                    let mut shift_set: HashSet<String> = HashSet::new();
                    for row in prepared.iter() {
                        if let Some(site) = row.site_id.clone() {
                            site_set.insert(site);
                        }
                        shift_set.insert(row.shift_id.clone());
                    }
                    let site_ids: Vec<String> = site_set.into_iter().collect();
                    let shift_ids: Vec<String> = shift_set.into_iter().collect();
                    let active_sites = count_active_sites(&db, &site_ids).await?;
                    let active_shifts = count_active_shifts(&db, &shift_ids).await?;
                    if active_sites < site_ids.len() as i64 || active_shifts < shift_ids.len() as i64 {
                        return Err(ApiError::Validation(
                            "موقع أو وردية اتقفلوا أثناء الاستيراد — أعد المحاولة",
                        ));
                    }
                    return Err(ApiError::Internal("failed to import employees"));
                }
                for code in &codes {
                    if reservation_taken(&db, code).await? {
                        taken.insert(code.clone());
                    }
                }
            }
        }
    }
    if !done {
        return Err(ApiError::Internal("failed to allocate employee code"));
    }

    http::json(&serde_json::json!({ "ok": true, "imported": created.len(), "employees": created }), 201)
}

struct Prepared {
    name_ar: String,
    mobile: String,
    mobile_index: String,
    national_index: String,
    national_id: String,
    job_id: String,
    department: String,
    shift_id: String,
    site_id: Option<String>,
    supervisor_id: Option<String>,
    weekly_off_day: Option<i64>,
    hired_at: String,
}

/// بيدوّر على الوظيفة/الوردية/الموقع بالمعرّف أو بالاسم، ويرجّع (المعرّف، القسم).
async fn resolve(db: &worker::D1Database, table: &str, value: &str) -> Result<Option<(String, String)>, ApiError> {
    let value = value.trim();
    let column = if table == "job_titles" { "department" } else { "name_ar" };
    let sql = format!(
        "SELECT id, {column} AS department FROM {table} WHERE id = ?1 OR name_ar = ?1 LIMIT 1"
    );
    let found = bound(db, &sql, &[wasm_bindgen::JsValue::from_str(value)])?
        .first::<ResolvedRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to resolve reference"))?;
    Ok(found.map(|row| (row.id, row.department)))
}

#[derive(Deserialize)]
struct ResolvedRow {
    id: String,
    department: String,
}

/// عدد المواقع النشطة من قايمة معرّفات.
async fn count_active_sites(db: &worker::D1Database, ids: &[String]) -> Result<i64, ApiError> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = (1..=ids.len()).map(|index| format!("?{index}")).collect::<Vec<_>>().join(",");
    let sql = format!("SELECT count(*) AS c FROM sites WHERE status = 'active' AND id IN ({placeholders})");
    let values: Vec<wasm_bindgen::JsValue> = ids.iter().map(|id| wasm_bindgen::JsValue::from_str(id)).collect();
    let row = bound(db, &sql, &values)?
        .first::<CountRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to count active sites"))?;
    Ok(row.map(|value| value.c).unwrap_or(0))
}

/// عدد الورديات النشطة من قايمة معرّفات.
async fn count_active_shifts(db: &worker::D1Database, ids: &[String]) -> Result<i64, ApiError> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = (1..=ids.len()).map(|index| format!("?{index}")).collect::<Vec<_>>().join(",");
    let sql = format!("SELECT count(*) AS c FROM shifts WHERE active = 1 AND id IN ({placeholders})");
    let values: Vec<wasm_bindgen::JsValue> = ids.iter().map(|id| wasm_bindgen::JsValue::from_str(id)).collect();
    let row = bound(db, &sql, &values)?
        .first::<CountRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to count active shifts"))?;
    Ok(row.map(|value| value.c).unwrap_or(0))
}

/// نفس `run_batch_n` بس بيرجّع نص الخطأ عشان نصنّف سبب الفشل.
async fn run_batch_raw(
    db: &worker::D1Database,
    statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)>,
) -> Result<Vec<u32>, String> {
    let mut prepared = Vec::with_capacity(statements.len() + 1);
    for (sql, values) in statements {
        prepared.push(bound(db, sql, &values).map_err(|error| error.to_string())?);
    }
    // بند ٦٦: نفس نقطة الزيادة المركزية — أي batch كتابة في التطبيق بيرفع العدّاد،
    // بما فيها استيراد الموظفين اللي بيمشي على المسار ده.
    prepared.push(
        bound(db, crate::parts::security::routes::WRITE_COUNTER_BUMP, &[])
            .map_err(|error| error.to_string())?,
    );
    match db.batch(prepared).await {
        Ok(results) => Ok(results
            .into_iter()
            .map(|result| {
                result
                    .meta()
                    .ok()
                    .flatten()
                    .and_then(|meta| meta.changes)
                    .unwrap_or(0) as u32
            })
            .collect()),
        Err(error) => Err(error.to_string()),
    }
}

/// هل الكود محجوز؟ بيحدد لو فشل المعاملة سببه تعارض كود (نعيد المحاولة) أو خطأ حقيقي.
async fn reservation_taken(db: &worker::D1Database, code: &str) -> Result<bool, ApiError> {
    let row = bound(
        db,
        "SELECT count(*) AS c FROM employee_code_reservations WHERE code = ?1",
        &[wasm_bindgen::JsValue::from_str(code)],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check code reservation"))?;
    Ok(row.map(|value| value.c).unwrap_or(0) > 0)
}

/// تحقق من التاريخ بنفس شرط الـtrigger في `0010_hired_at_strict` بالحرف:
/// `YYYY-MM-DD` حقيقي، أو `YYYY-MM-DDTHH:MM` وأي حاجة بعدها لازم تبدأ بـ`: . Z + -`.
pub fn valid_date(text: &str) -> bool {
    // المسافة في الطرفين مرفوضة: التحقق بيتم على نفس النص اللي بيتخزن، والـtrigger بيرفض المسافات.
    if text != text.trim() || !text.is_ascii() {
        return false;
    }
    let text = text;
    let date_ok = |part: &str| -> bool {
        let bytes = part.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return false;
        }
        if !part[0..4].bytes().all(|b| b.is_ascii_digit())
            || !part[5..7].bytes().all(|b| b.is_ascii_digit())
            || !part[8..10].bytes().all(|b| b.is_ascii_digit())
        {
            return false;
        }
        let year: i32 = part[0..4].parse().unwrap_or(0);
        let month: u32 = part[5..7].parse().unwrap_or(0);
        let day: u32 = part[8..10].parse().unwrap_or(0);
        if !(1..=12).contains(&month) || day == 0 {
            return false;
        }
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let last_day = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if leap {
                    29
                } else {
                    28
                }
            }
            _ => 0,
        };
        day <= last_day
    };
    let bytes = text.as_bytes();
    if bytes.len() == 10 {
        return date_ok(text);
    }
    if bytes.len() < 16 || bytes[10] != b'T' || bytes[13] != b':' || !date_ok(&text[0..10]) {
        return false;
    }
    bytes.len() == 16 || matches!(bytes[16], b':' | b'.' | b'Z' | b'+' | b'-')
}

#[cfg(test)]
mod salary_month_tests {
    use super::*;

    /// تاريخ القاهرة من وقت UTC صريح (نفس مسار `today_cairo` بس بوقت ثابت).
    fn cairo_date(utc: &str) -> String {
        let seconds = crate::parts::time::rules::parse_utc(utc).expect("وقت صالح");
        crate::parts::time::cairo::format_local(crate::parts::time::cairo::utc_to_local(seconds))
            [..10]
            .to_string()
    }

    /// آخر ساعة في ديسمبر UTC = أول يوم في يناير بتوقيت القاهرة (شتوي +٢).
    #[test]
    fn بداية_الشهر_بتوقيت_القاهرة_في_الشتا() {
        assert_eq!(cairo_date("2026-12-31T22:30:00Z"), "2027-01-01");
        // UTC لسه ديسمبر، فالحساب بتوقيت UTC كان هيطلع شهر مختلف.
        assert_eq!(next_month_first_day_for(&cairo_date("2026-12-31T22:30:00Z")), "2027-02-01");
        assert_eq!(next_month_first_day_for("2026-12-31"), "2027-01-01");
    }

    /// نفس الحد في الصيف (التوقيت الصيفي +٣): مش ساعتين ثابتين.
    #[test]
    fn بداية_الشهر_بتوقيت_القاهرة_في_الصيف() {
        assert_eq!(cairo_date("2026-07-31T21:30:00Z"), "2026-08-01");
        assert_eq!(next_month_first_day_for(&cairo_date("2026-07-31T21:30:00Z")), "2026-09-01");
        // وفي الشتا نفس الساعة UTC بتكون لسه ٣١ يوليو.
        assert_eq!(cairo_date("2026-12-31T21:30:00Z"), "2026-12-31");
    }

    #[test]
    fn تحويل_السنة() {
        assert_eq!(next_month_first_day_for("2026-12-15"), "2027-01-01");
        assert_eq!(next_month_first_day_for("2026-01-31"), "2026-02-01");
    }
}

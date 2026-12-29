//! مسارات الموظفين. بند ٣: كود الموظف — توليد على السيرفر وحجز دائم.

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

/// `POST /v1/employees` — إنشاء موظف بكود مولَّد على السيرفر.
pub async fn create_employee(mut req: Request, env: &Env, _cfg: &Config) -> Result<Response, ApiError> {
    let actor = require(&req, env, "employees.create").await?;
    let body: CreateBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الموظف غير صحيحة"))?;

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

    ensure_exists(&db, "SELECT id FROM shifts WHERE id = ?1", &body.shift_id, "الوردية مش موجودة").await?;
    if let Some(site_id) = body.site_id.as_deref().filter(|value| !value.is_empty()) {
        ensure_exists(&db, "SELECT id FROM sites WHERE id = ?1", site_id, "الموقع مش موجود").await?;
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

    // ٥) الكود: توليد وحجز ذري (مستحيل يتكرر مع طلب متزامن).
    let code = super::code::reserve(&db).await?;

    let employee_id = crate::parts::security::session::uuid_like()?;
    let mobile_encrypted = field_crypto::encrypt(env, &mobile_normalized)?;
    let national_encrypted = field_crypto::encrypt(env, &national)?;

    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO employees (id, code, name_ar, job_id, department, site_id, shift_id,
                                        supervisor_id, weekly_off_day, status, hired_at,
                                        national_id_enc, national_id_hash, mobile_enc, mobile_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'active', ?10, ?11, ?12, ?13, ?14)",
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
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'employee.create', 'employee', ?3, 'none', 'created'
                 WHERE EXISTS (SELECT 1 FROM employees WHERE id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to create employee"))?;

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
    let can_view = is_full || is_self || (actor.role_code == "gs" && supervises);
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

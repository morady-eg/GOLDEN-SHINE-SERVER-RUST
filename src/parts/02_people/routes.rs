//! مسارات الموظفين. بند ٣: كود الموظف — توليد على السيرفر وحجز دائم.

use serde::{Deserialize, Serialize};
use worker::*;

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, run_batch_n};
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

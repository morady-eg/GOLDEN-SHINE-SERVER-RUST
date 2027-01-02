//! حسابي — كل مسار هنا بيخص الحساب الحالي نفسه، ومفيش فيه أي معرّف في المسار.
//!
//! القاعدة (طلب محمد، ٢ يناير ٢٠٢٧): تطبيق الموظف بيفتح على `GET /v1/me`، وبيقرا
//! ملفه وصورته واعتراضاته من مسارات `me/*` — كلها **لصاحبه بس**، ومفيش أي بيانات
//! مالية في أي رد هنا. الملف نفسه بيجي من نفس معالج `/v1/employees/:id` (مصدر واحد)،
//! فاللي بيتطبّق على الملف الرسمي بيتطبّق على `/v1/me/file` بالحرف.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::people::routes::get_employee;

use super::routes::{authenticate, bound, permissions_of, UserRow};

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// معرّف ملف الموظف المرتبط بالحساب. حساب إداري من غير ملف موظف بياخد ٤٠٣ مفهومة.
fn own_employee(actor: &UserRow) -> Result<String, ApiError> {
    actor
        .employee_id
        .clone()
        .ok_or(ApiError::Forbidden("الحساب ده مش مربوط بملف موظف"))
}

/// `GET /v1/me` — الحساب + ملفه + مفاتيحه، في نداء واحد.
pub async fn profile(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let permissions = permissions_of(env, &actor.id).await?;
    // الملف من نفس معالج `/v1/employees/:id` — مفيش نسخة تانية من بيانات الملف.
    let employee = match actor.employee_id.as_deref() {
        Some(id) => match get_employee(req, env, id).await {
            Ok(mut response) => Some(
                response
                    .json::<serde_json::Value>()
                    .await
                    .map_err(|_| ApiError::Internal("failed to read the employee file"))?,
            ),
            // حساب مربوط بملف اتشال: النداء ينفع يكمل، والملف يبقى null بدل ٤٠٤.
            Err(ApiError::NotFound) => None,
            Err(error) => return Err(error),
        },
        None => None,
    };
    let mobile = crate::parts::security::field_crypto::decrypt(env, &actor.mobile_enc).ok();
    http::json(
        &serde_json::json!({
            "user": {
                "id": actor.id,
                "mobile": mobile,
                "role": actor.role_code,
                "employee_id": actor.employee_id,
            },
            "employee": employee,
            "permissions": permissions,
            "must_change_password": actor.must_change == 1,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct DeviceRow {
    id: String,
    name: Option<String>,
    platform: Option<String>,
    approved: i64,
    blocked: i64,
    first_seen_at: String,
    last_seen_at: String,
}

/// `GET /v1/me/devices` — أجهزتي أنا، الأحدث استخدامًا الأول.
pub async fn devices(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let db = db(env)?;
    let rows = bound(
        &db,
        "SELECT id, name, platform, approved, blocked, first_seen_at, last_seen_at
           FROM devices WHERE user_id = ?1
          ORDER BY last_seen_at DESC",
        &[wasm_bindgen::JsValue::from_str(&actor.id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read devices"))?
    .results::<DeviceRow>()
    .map_err(|_| ApiError::Internal("failed to read devices"))?;
    let devices: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.id,
                "name": row.name,
                "platform": row.platform,
                "approved": row.approved == 1,
                "blocked": row.blocked == 1,
                "first_seen_at": row.first_seen_at,
                "last_seen_at": row.last_seen_at,
            })
        })
        .collect();
    http::json(&serde_json::json!({ "devices": devices }), 200)
}

/// `GET /v1/me/file` — ملفي أنا، بنفس معالج `/v1/employees/:id` (نفس الحقول والحجب).
pub async fn file(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let id = own_employee(&actor)?;
    get_employee(req, env, &id).await
}

/// `GET /v1/me/photo` — صورتي أنا كبايتات (نفس النوع المخزّن، وبصمة في `etag`).
pub async fn photo(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = authenticate(req, env).await?;
    let id = own_employee(&actor)?;
    let db = db(env)?;
    // العمود `image` blob، فبنقراه صف خام ونحوّله بنفسنا بدل ما نعتمد على تحويل serde.
    let rows = bound(
        &db,
        "SELECT mime_type, sha256, image FROM employee_photos WHERE employee_id = ?1",
        &[wasm_bindgen::JsValue::from_str(&id)],
    )?
    .raw_js_value()
    .await
    .map_err(|_| ApiError::Internal("failed to read photo"))?;
    let row = rows.into_iter().next().ok_or(ApiError::NotFound)?;
    let cell = |index: f64| {
        js_sys::Reflect::get(&row, &wasm_bindgen::JsValue::from_f64(index)).unwrap_or_default()
    };
    let mime = cell(0.0)
        .as_string()
        .ok_or(ApiError::Internal("failed to read photo"))?;
    let sha256 = cell(1.0).as_string().unwrap_or_default();
    let image = js_sys::Uint8Array::new(&cell(2.0)).to_vec();
    if image.is_empty() {
        return Err(ApiError::NotFound);
    }
    let response = Response::from_bytes(image)
        .map_err(|_| ApiError::Internal("failed to build the photo response"))?;
    response
        .headers()
        .set("content-type", &mime)
        .map_err(|_| ApiError::Internal("failed to set content type"))?;
    response
        .headers()
        .set("x-content-type-options", "nosniff")
        .map_err(|_| ApiError::Internal("failed to set content type"))?;
    response
        .headers()
        .set("cache-control", "private, max-age=300")
        .map_err(|_| ApiError::Internal("failed to set cache control"))?;
    if !sha256.is_empty() {
        response
            .headers()
            .set("etag", &format!("\"{sha256}\""))
            .map_err(|_| ApiError::Internal("failed to set etag"))?;
    }
    Ok(response)
}

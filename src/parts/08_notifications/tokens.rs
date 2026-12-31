//! تسجيل توكنات الأجهزة وإيقافها. التوكن الكامل ما يطلعش في أي رد — أول ٨ حروف بس.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bearer, bound, current_user, run_batch_n};

#[derive(Deserialize)]
pub struct TokenBody {
    token: String,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    app_version: Option<String>,
}

const PLATFORMS: &[&str] = &["android", "ios", "web"];

fn prefix(token: &str) -> String {
    token.chars().take(8).collect()
}

/// `POST /v1/me/push-tokens`
pub async fn register(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(&req).ok_or(ApiError::Unauthorized)?;
    let actor = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let body: TokenBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات التوكن غير صحيحة"))?;
    let value = body.token.trim().to_string();
    if value.len() < 20 || value.len() > 4096 {
        return Err(ApiError::Validation("طول التوكن غير صالح"));
    }
    let platform = body.platform.unwrap_or_else(|| "android".to_string());
    if !PLATFORMS.contains(&platform.as_str()) {
        return Err(ApiError::Validation("نوع الجهاز غير معروف"));
    }
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    // جهاز الجلسة الحالية: التوكن بيتقيد بيه عشان حظر الجهاز يوقف إشعاراته.
    #[derive(Deserialize)]
    struct DeviceRow {
        device_id: Option<String>,
    }
    let device = bound(
        &db,
        "SELECT device_id FROM sessions WHERE token_hash = ?1 AND revoked_at IS NULL",
        &[wasm_bindgen::JsValue::from_str(
            &crate::parts::security::session::sha256_hex(&token),
        )],
    )?
    .first::<DeviceRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the session device"))?;
    let device_id = device.and_then(|row| row.device_id);

    #[derive(Deserialize)]
    struct OwnerRow {
        user_id: String,
    }
    let owner = bound(
        &db,
        "SELECT user_id FROM push_tokens WHERE token = ?1",
        &[wasm_bindgen::JsValue::from_str(&value)],
    )?
    .first::<OwnerRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read push token"))?;
    if let Some(row) = owner {
        // التوكن ملك جهاز واحد؛ لو مستخدم تاني بيحاول يسجله، ده تعارض صريح مش استيلاء.
        if row.user_id != actor.id {
            return Err(ApiError::Conflict("التوكن ده مسجل لحساب تاني"));
        }
        run_batch_n(
            &db,
            vec![(
                "UPDATE push_tokens
                    SET active = 1, app_version = ?2, platform = ?3, device_id = COALESCE(?4, device_id),
                        last_seen_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE token = ?1",
                vec![
                    wasm_bindgen::JsValue::from_str(&value),
                    match body.app_version.as_deref() {
                        Some(version) => wasm_bindgen::JsValue::from_str(version),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                    wasm_bindgen::JsValue::from_str(&platform),
                    match device_id.as_deref() {
                        Some(id) => wasm_bindgen::JsValue::from_str(id),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                ],
            )],
        )
        .await
        .map_err(|_| ApiError::Internal("failed to refresh push token"))?;
    } else {
        run_batch_n(
            &db,
            vec![(
                "INSERT INTO push_tokens (id, user_id, token, platform, app_version, device_id)
                 VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&value),
                    wasm_bindgen::JsValue::from_str(&platform),
                    match body.app_version.as_deref() {
                        Some(version) => wasm_bindgen::JsValue::from_str(version),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                    match device_id.as_deref() {
                        Some(id) => wasm_bindgen::JsValue::from_str(id),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                ],
            )],
        )
        .await
        .map_err(|_| ApiError::Internal("failed to save push token"))?;
    }
    http::json(
        &serde_json::json!({
            "token_prefix": prefix(&value),
            "platform": platform,
            "active": true,
        }),
        201,
    )
}

/// `DELETE /v1/me/push-tokens` — بيوقف التوكن (بيتنادى عند الخروج).
pub async fn deactivate(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(&req).ok_or(ApiError::Unauthorized)?;
    let actor = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let body: TokenBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات التوكن غير صحيحة"))?;
    let value = body.token.trim().to_string();
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let changed = run_batch_n(
        &db,
        vec![(
            "UPDATE push_tokens
                SET active = 0, last_seen_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE token = ?1 AND user_id = ?2",
            vec![
                wasm_bindgen::JsValue::from_str(&value),
                wasm_bindgen::JsValue::from_str(&actor.id),
            ],
        )],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to deactivate push token"))?;
    if changed.first().copied().unwrap_or(0) == 0 {
        return Err(ApiError::NotFound);
    }
    http::json(&serde_json::json!({ "token_prefix": prefix(&value), "active": false }), 200)
}

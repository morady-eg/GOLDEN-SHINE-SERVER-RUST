//! قايمة الإشعارات: قراءة، عدد غير المقروء، وتعليم مقروء.
//!
//! الإشعار المقروء بيختفي من القايمة بعد `notifications.hide_after_read_minutes` (٠ = فورًا)،
//! لكن الصف بيفضل في القاعدة و`read_at` بيتسجل — الاختفاء عرض مش حذف.

use serde::Serialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bearer, bound, current_user, run_batch_n};
use crate::parts::security::session;

#[derive(Serialize, serde::Deserialize)]
struct NotificationView {
    id: String,
    kind: String,
    title: String,
    body: String,
    data: String,
    created_at: String,
    read_at: Option<String>,
}

/// بيقرا إعداد الاختفاء؛ القيمة الناقصة = ٥٠٠، مفيش افتراضي مخبّي.
async fn hide_after_minutes(env: &Env) -> Result<i64, ApiError> {
    crate::parts::attendance::settings::int_setting_checked(env, "notifications.hide_after_read_minutes")
        .await
}

/// `GET /v1/me/notifications`
pub async fn list(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let actor = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let hide = hide_after_minutes(env).await?;
    let cutoff = session::iso_after_minutes(-hide);
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let rows = bound(
        &db,
        "SELECT id, kind, title_ar AS title, body_ar AS body, data_json AS data,
                created_at, read_at
           FROM notifications
          WHERE user_id = ?1
            AND (read_at IS NULL OR (?2 > 0 AND read_at > ?3))
          ORDER BY created_at DESC LIMIT 50",
        &[
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_f64(hide as f64),
            wasm_bindgen::JsValue::from_str(&cutoff),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read notifications"))?;
    let mut items = rows
        .results::<NotificationView>()
        .map_err(|_| ApiError::Internal("failed to decode notifications"))?;
    // كود إعادة التعيين متشفر في `data_json` — بيتفك هنا زي ما كان في الجزء ١.
    for item in items.iter_mut() {
        if item.kind == "reset_code" {
            item.data = crate::parts::security::field_crypto::decrypt(env, &item.data)
                .unwrap_or_else(|_| "{}".to_string());
        }
    }
    // نفس شكل الرد القديم (مصفوفة) — الإضافة في مسار منفصل، عشان ما نكسرش التطبيق.
    http::json(&items, 200)
}

/// `GET /v1/me/notifications/summary` — عدد غير المقروء وإعداد الاختفاء.
pub async fn summary(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let actor = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let hide = hide_after_minutes(env).await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    #[derive(serde::Deserialize)]
    struct CountRow {
        c: i64,
    }
    let unread = bound(
        &db,
        "SELECT count(*) AS c FROM notifications WHERE user_id = ?1 AND read_at IS NULL",
        &[wasm_bindgen::JsValue::from_str(&actor.id)],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to count unread notifications"))?
    .map(|row| row.c)
    .unwrap_or(0);
    http::json(
        &serde_json::json!({ "unread_count": unread, "hide_after_read_minutes": hide }),
        200,
    )
}

/// `POST /v1/me/notifications/:id/read`
pub async fn mark_read(req: &Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let actor = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let changed = run_batch_n(
        &db,
        vec![(
            "UPDATE notifications
                SET read_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE id = ?1 AND user_id = ?2 AND read_at IS NULL",
            vec![
                wasm_bindgen::JsValue::from_str(id),
                wasm_bindgen::JsValue::from_str(&actor.id),
            ],
        )],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to mark notification read"))?;
    if changed.first().copied().unwrap_or(0) == 0 {
        // إما الإشعار مش بتاعه، أو مش موجود، أو مقروء قبل كده — الرد واحد في الحالتين.
        #[derive(serde::Deserialize)]
        struct ReadRow {
            read_at: Option<String>,
        }
        let exists = bound(
            &db,
            "SELECT read_at FROM notifications WHERE id = ?1 AND user_id = ?2",
            &[
                wasm_bindgen::JsValue::from_str(id),
                wasm_bindgen::JsValue::from_str(&actor.id),
            ],
        )?
        .first::<ReadRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read notification"))?;
        return match exists {
            Some(row) => http::json(&serde_json::json!({ "id": id, "read_at": row.read_at }), 200),
            None => Err(ApiError::NotFound),
        };
    }
    http::json(
        &serde_json::json!({ "id": id, "read_at": session::now_iso() }),
        200,
    )
}

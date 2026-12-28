//! الجلسات وتوكن الأجهزة.
//!
//! - التوكن نص عشوائي ٣٢ بايت، بيتخزن **هاش SHA-256** بس، فلو اتقريت القاعدة مفيش توكن صالح.
//! - الجلسة في D1 (مش كاش) عشان الإلغاء الفوري.
//! - جهاز واحد وجلسة واحدة لكل حساب: أي جلسة جديدة بتلغي اللي قبلها.

use sha2::{Digest, Sha256};
use worker::{D1Database, D1PreparedStatement, Result as WResult};

use crate::parts::security::hash::random_bytes;

pub const SESSION_TOKEN_LEN: usize = 32;
pub const DEVICE_TOKEN_DAYS: i64 = 365;
/// مدة الجلسة: طويلة جدًا، والإبطال بيحصل بقرار (تغيير كلمة مرور أو جهاز جديد) مش بالوقت.
pub const LONG_SESSION_HOURS: i64 = 24 * 365 * 10;

pub fn random_token() -> String {
    random_bytes(SESSION_TOKEN_LEN)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn uuid_like() -> String {
    let bytes = random_bytes(16);
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if index == 4 || index == 6 || index == 8 || index == 10 {
            out.push('-');
        }
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// بيضيف عدد ساعات على الوقت الحالي ويرجّع ISO-8601 UTC.
pub fn iso_after_hours(hours: i64) -> String {
    let now = js_sys::Date::now();
    let future = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(now + (hours as f64) * 3_600_000.0));
    future
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
}

pub fn iso_after_minutes(minutes: i64) -> String {
    let now = js_sys::Date::now();
    let future = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(now + (minutes as f64) * 60_000.0));
    future
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
}

pub fn now_iso() -> String {
    js_sys::Date::new_0()
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
}

/// بيقفل كل جلسات مستخدم (بيستخدم في تغيير كلمة المرور والقفل).
pub async fn revoke_all(db: &D1Database, user_id: &str, reason: &str) -> WResult<()> {
    let statement: D1PreparedStatement = db.prepare(
        "UPDATE sessions SET revoked_at = ?1, revoked_reason = ?2
         WHERE user_id = ?3 AND revoked_at IS NULL",
    );
    statement
        .bind(&[
            wasm_bindgen::JsValue::from_str(&now_iso()),
            wasm_bindgen::JsValue::from_str(reason),
            wasm_bindgen::JsValue::from_str(user_id),
        ])?
        .run()
        .await?;
    Ok(())
}

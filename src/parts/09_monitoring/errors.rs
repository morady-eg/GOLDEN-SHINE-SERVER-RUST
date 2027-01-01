//! سجل الأخطاء وتقريره — الجزء ١٠.
//!
//! **الكتابة:** كل خطأ ٥٠٠ بيتكتب صف في `error_log` (موجود من `0001`) من حدود الخطأ في
//! `lib.rs`. الكتابة **أفضل جهد**: لو القاعدة نفسها هي المشكلة، الرد ما بيتغيّرش ولا بيتأخر.
//! الرسالة بتتكتب منقّحة (`log::redact`) — مفيش توكن ولا رقم قومي ولا تليفون في السجل.
//!
//! **القراءة:** `GET /v1/admin/error-report` — مدير التشغيل بس (قرار محمد، ٣١ ديسمبر ٢٠٢٦).

use serde::Deserialize;
use worker::*;

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, UserRow};

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// تقرير الأخطاء لمدير التشغيل بس: `settings.edit` **و**دور `ops`.
async fn require_ops(req: &Request, env: &Env) -> Result<UserRow, ApiError> {
    let actor = require(req, env, "settings.edit").await?;
    if actor.role_code != "ops" {
        return Err(ApiError::Forbidden("تقرير الأخطاء لمدير التشغيل بس"));
    }
    Ok(actor)
}

/// بيسجل خطأ ٥٠٠ في `error_log`. أفضل جهد: أي فشل هنا بيتجاهل (السجل مش أهم من الرد).
pub async fn record(env: &Env, cfg: &Config, path: &str, method: &str, err: &ApiError) {
    let Ok(database) = db(env) else { return };
    let message = crate::log::redact(err.log_message());
    let environment = crate::log::redact(&cfg.environment);
    let Ok(statement) = bound(
        &database,
        "INSERT INTO error_log (environment, path, method, message) VALUES (?1, ?2, ?3, ?4)",
        &[
            wasm_bindgen::JsValue::from_str(&environment),
            wasm_bindgen::JsValue::from_str(&crate::log::redact(path)),
            wasm_bindgen::JsValue::from_str(&crate::log::redact(method)),
            wasm_bindgen::JsValue::from_str(&message),
        ],
    ) else {
        return;
    };
    // بند ٦٦: تسجيل الخطأ كتابة برضه — لازم يرفع عدّاد الكتابة في نفس الـbatch،
    // وإلا نسخة احتياطية شغالة وسجل الأخطاء بيتكتب تحتها تفضل `verified` غلط.
    let Ok(bump) = bound(&database, crate::parts::security::routes::WRITE_COUNTER_BUMP, &[]) else {
        return;
    };
    let _ = database.batch(vec![statement, bump]).await;
}

/// التاريخ المسموح: `YYYY-MM-DD` أو ISO 8601 (`YYYY-MM-DDTHH:MM[:SS[.mmm]][Z|±HH:MM]`).
/// تحقق **تقويمي فعلي**: أيام الشهر والسنة الكبيسة، ونطاق الساعة/الدقيقة/الثانية،
/// ونطاق منطقة التوقيت. أي شكل أو قيمة غلط = ٤٢٢، مش فلترة صامتة.
fn valid_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 10 {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || bytes[4] != b'-'
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || bytes[7] != b'-'
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let year = text[0..4].parse::<i64>().unwrap_or(0);
    let month = text[5..7].parse::<u32>().unwrap_or(0);
    let day = text[8..10].parse::<u32>().unwrap_or(0);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if day < 1 || day > max_day {
        return false;
    }
    if bytes.len() == 10 {
        return true;
    }
    if !matches!(bytes[10], b'T' | b' ') {
        return false;
    }
    let rest = &text[11..];
    // المنطقة: `Z` أو `±HH:MM`. الساعة والدقيقة في المنطقة ليها حدود كمان.
    let split = rest.find(['Z', '+', '-']);
    let (clock, zone) = match split {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    let number = |value: &str| -> Option<u32> {
        if value.is_empty() || value.len() > 2 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        value.parse::<u32>().ok()
    };
    let clock_ok = {
        // الصيغة: `HH:MM` أو `HH:MM:SS` أو `HH:MM:SS.mmm` — الكسر في الثواني **بس**.
        let parts: Vec<&str> = clock.split(':').collect();
        if !(2..=3).contains(&parts.len()) {
            return false;
        }
        let hours_ok = number(parts[0]).map(|value| value <= 23).unwrap_or(false);
        let minutes_ok = number(parts[1]).map(|value| value <= 59).unwrap_or(false);
        let seconds_ok = if parts.len() == 3 {
            let (seconds, fraction) = match parts[2].split_once('.') {
                Some((seconds, fraction)) => (seconds, Some(fraction)),
                None => (parts[2], None),
            };
            number(seconds).map(|value| value <= 59).unwrap_or(false)
                && fraction
                    .map(|text| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
                    .unwrap_or(true)
        } else {
            true
        };
        hours_ok && minutes_ok && seconds_ok
    };
    let zone_ok = if zone.is_empty() || zone == "Z" {
        true
    } else {
        zone.len() == 6
            && matches!(zone.as_bytes()[0], b'+' | b'-')
            && zone.as_bytes()[3] == b':'
            && number(&zone[1..3]).map(|value| value <= 23).unwrap_or(false)
            && number(&zone[4..6]).map(|value| value <= 59).unwrap_or(false)
    };
    clock_ok && zone_ok
}

#[derive(Deserialize)]
struct CountRow {
    c: i64,
}

#[derive(Deserialize)]
struct PathRow {
    path: String,
    c: i64,
}

#[derive(Deserialize)]
struct RecentRow {
    at: String,
    environment: Option<String>,
    path: Option<String>,
    method: Option<String>,
    message: String,
}

fn param(req: &Request, name: &str) -> Result<Option<String>, ApiError> {
    let url = req.url().map_err(|_| ApiError::Internal("failed to read url"))?;
    Ok(url
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.to_string()))
}

/// `GET /v1/admin/error-report?from=&to=&limit=` — عدّ وتجميع بالمسار وآخر الصفوف.
pub async fn report(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_ops(req, env).await?;
    let database = db(env)?;

    let from = param(req, "from")?;
    let to = param(req, "to")?;
    for value in [&from, &to].into_iter().flatten() {
        if !valid_time(value) {
            return Err(ApiError::Validation("صيغة التاريخ لازم YYYY-MM-DD أو ISO 8601"));
        }
    }
    let limit = match param(req, "limit")? {
        Some(text) => text
            .parse::<i64>()
            .map_err(|_| ApiError::Validation("limit لازم يكون رقم"))?
            .clamp(1, 200),
        None => 50,
    };

    // الافتراضي: آخر ٢٤ ساعة. الفلترة في SQL عشان ما نقراش الجدول كله.
    let window = "at >= COALESCE(?1, strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 day'))
             AND at <= COALESCE(?2, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";
    let from_value = match &from {
        Some(text) => wasm_bindgen::JsValue::from_str(text),
        None => wasm_bindgen::JsValue::NULL,
    };
    let to_value = match &to {
        Some(text) => wasm_bindgen::JsValue::from_str(text),
        None => wasm_bindgen::JsValue::NULL,
    };

    let total = bound(
        &database,
        &format!("SELECT count(*) AS c FROM error_log WHERE {window}"),
        &[from_value.clone(), to_value.clone()],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to count errors"))?
    .map(|row| row.c)
    .unwrap_or(0);

    let by_path = bound(
        &database,
        &format!(
            "SELECT COALESCE(path, '') AS path, count(*) AS c FROM error_log
              WHERE {window} GROUP BY path ORDER BY c DESC, path LIMIT 20"
        ),
        &[from_value.clone(), to_value.clone()],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to group errors"))?
    .results::<PathRow>()
    .map_err(|_| ApiError::Internal("failed to group errors"))?;

    let mut recent_params = vec![from_value, to_value];
    recent_params.push(wasm_bindgen::JsValue::from_f64(limit as f64));
    let recent = bound(
        &database,
        &format!(
            "SELECT at, environment, path, method, message FROM error_log
              WHERE {window} ORDER BY at DESC, id DESC LIMIT ?3"
        ),
        &recent_params,
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read errors"))?
    .results::<RecentRow>()
    .map_err(|_| ApiError::Internal("failed to read errors"))?;

    http::json(
        &serde_json::json!({
            "from": from,
            "to": to,
            "total": total,
            "by_path": by_path
                .iter()
                .map(|row| serde_json::json!({ "path": row.path, "count": row.c }))
                .collect::<Vec<_>>(),
            "recent": recent
                .iter()
                .map(|row| serde_json::json!({
                    "at": row.at,
                    "environment": row.environment,
                    "path": row.path,
                    "method": row.method,
                    "message": row.message,
                }))
                .collect::<Vec<_>>(),
        }),
        200,
    )
}

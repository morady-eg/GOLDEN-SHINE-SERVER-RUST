//! دفع الإشعارات عبر FCM HTTP v1.
//!
//! القرار (٣٠ ديسمبر): الإشعار بيتدفع لكل التوكنات النشطة للمستخدم. لو واحد فشل الباقي
//! بيكمّل، والصف بيتسجل `sent` لو واحد على الأقل نجح.
//!
//! مفتاح `FCM_SERVICE_ACCOUNT` لو مش موجود: مفيش إرسال، والإشعار بيفضل `queued` في القايمة
//! (وده حال الإنتاج النهاردة). وجود المفتاح معناه: JWT موقّع RS256 → access token → FCM.

use serde::Deserialize;
use wasm_bindgen::JsCast;
use worker::*;

use crate::error::ApiError;
use crate::parts::security::routes::{bound, run_batch_n};

#[derive(Deserialize, Clone)]
pub struct Notification {
    pub id: String,
    pub user_id: String,
    pub title_ar: String,
    pub body_ar: String,
    pub data_json: String,
}

#[derive(Deserialize)]
struct TokenRow {
    token: String,
}

#[derive(Deserialize)]
struct ServiceAccount {
    client_email: String,
    private_key: String,
    project_id: String,
    /// للاختبار بس: `"ok"` أو `"fail"` بدل أي اتصال شبكة. المفتاح الحقيقي ما فيهوش الحقل ده.
    #[serde(default)]
    test: Option<String>,
}

/// الحالة النهائية للصف بعد محاولة الدفع.
pub const STATUS_SENT: &str = "sent";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_NO_DEVICE: &str = "no_device";
pub const STATUS_QUEUED: &str = "queued";

/// حاجز الاختبار قبل الحجز (بيتفعّل بهيدرز `x-fault`/`x-barrier` في بناء الاختبار بس).
pub async fn barrier_before_claim(
    env: &Env,
    db: &D1Database,
    req: Option<&Request>,
) -> Result<(), ApiError> {
    #[cfg(feature = "fault-injection")]
    if let Some(request) = req {
        crate::parts::security::routes::barrier(request, env, db, "push_before_claim").await?;
    }
    #[cfg(not(feature = "fault-injection"))]
    let _ = (env, db, req);
    Ok(())
}

/// بيحجز الإرسال لمالك واحد. بيرجّع مفتاح الملكية، أو `None` لو حد تاني حاجزه.
///
/// كل مسارات الإرسال (اعتماد مصروف، ماسح `queued`/`failed`، أي حدث) بتمر من هنا — فمفيش
/// مسار بيبعت من غير حجز.
pub async fn claim(db: &D1Database, id: &str) -> Result<Option<String>, ApiError> {
    #[derive(serde::Deserialize)]
    struct LeaseRow {
        sending_lease: Option<String>,
    }
    let rows = bound(
        db,
        "UPDATE notifications
            SET sending_until = strftime('%Y-%m-%dT%H:%M:%fZ','now','+2 minutes'),
                sending_lease = lower(hex(randomblob(8)))
          WHERE id = ?1
            AND status IN ('queued','failed')
            AND (sending_until IS NULL
                 OR sending_until <= strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         RETURNING sending_lease",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to claim notification"))?;
    Ok(rows
        .results::<LeaseRow>()
        .map_err(|_| ApiError::Internal("failed to decode notification lease"))?
        .into_iter()
        .next()
        .and_then(|row| row.sending_lease))
}

/// بيدفع إشعار واحد لكل أجهزة صاحبه، وبيحدّث حالته. بيرجّع الحالة النهائية.
///
/// `lease` مفتاح الملكية اللي الحجز أدّاه؛ كل تحديث حالة بيشترط مطابقته.
pub async fn deliver(
    env: &Env,
    db: &D1Database,
    item: &Notification,
    lease: &str,
    req: Option<&Request>,
) -> Result<String, ApiError> {
    // حاجز الاختبار: بعد الحجز وقبل الإرسال — بيثبت إن مالك الحجز هو اللي بيحمي الحالة.
    #[cfg(feature = "fault-injection")]
    if let Some(request) = req {
        crate::parts::security::routes::barrier(request, env, db, "push_after_claim").await?;
    }
    // الفلترة وقت الإرسال (مراجعة شاملة، بند ١٣): الحساب لازم يكون نشط، والتوكن
    // المقيد بجهاز ما بيتبعتش لو الجهاز محظور أو مش معتمد. التوكنات القديمة
    // (`device_id` فاضي) بتفضل شغالة لو الحساب نشط وفيه جهاز معتمد واحد على الأقل —
    // مفيش تعطيل جماعي للإشعارات، والمحظور بيتوقف.
    let tokens = bound(
        db,
        "SELECT t.token FROM push_tokens t
          WHERE t.user_id = ?1 AND t.active = 1
            AND EXISTS (SELECT 1 FROM users u WHERE u.id = ?1 AND u.status = 'active')
            AND (
                  (t.device_id IS NOT NULL AND EXISTS (
                      SELECT 1 FROM devices d
                       WHERE d.id = t.device_id AND d.approved = 1 AND d.blocked = 0
                         AND d.status = 'approved'))
               OR (t.device_id IS NULL AND EXISTS (
                      SELECT 1 FROM devices d2
                       WHERE d2.user_id = ?1 AND d2.approved = 1 AND d2.blocked = 0))
            )",
        &[wasm_bindgen::JsValue::from_str(&item.user_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read push tokens"))?
    .results::<TokenRow>()
    .map_err(|_| ApiError::Internal("failed to decode push tokens"))?;
    if tokens.is_empty() {
        set_status(db, &item.id, lease, STATUS_NO_DEVICE, None).await?;
        return Ok(STATUS_NO_DEVICE.to_string());
    }
    // السر في الإنتاج؛ والـvar مسار اختبار (مفتاح فيه `test` عشان مفيش اتصال شبكة في الاختبار).
    let raw = match env.secret("FCM_SERVICE_ACCOUNT") {
        Ok(secret) => Ok(secret.to_string()),
        Err(_) => env
            .var("FCM_SERVICE_ACCOUNT")
            .map(|value| value.to_string())
            .map_err(|_| ()),
    };
    let account = match raw {
        Ok(text) => match serde_json::from_str::<ServiceAccount>(&text) {
            Ok(account) => account,
            Err(_) => {
                set_status(db, &item.id, lease, STATUS_FAILED, Some("FCM_SERVICE_ACCOUNT غير صالح")).await?;
                return Ok(STATUS_FAILED.to_string());
            }
        },
        // مفيش مفتاح = مفيش إرسال، والإشعار بيفضل مستني في القايمة (والماسح بيعيد بعدين).
        Err(_) => return Ok(STATUS_QUEUED.to_string()),
    };
    let allow_test_mode = test_push_allowed(&crate::config::Config::from_env(env).environment);
    // وضع المحاكاة: من الحساب، وبيتجاوزه إعداد `notifications.fcm_test_mode` — **في بيئة
    // الاختبار بس**، عشان نقدر نمحاكي رد FCM دائم (بند ٤٦) من غير شبكة. في الإنتاج
    // `test_push_allowed` بترفض أي حساب اختباري من الأصل.
    let test_mode = if account.test.is_some() && allow_test_mode {
        #[derive(serde::Deserialize)]
        struct ModeRow {
            value: String,
        }
        bound(
            db,
            "SELECT value FROM settings WHERE key = 'notifications.fcm_test_mode'",
            &[],
        )?
        .first::<ModeRow>(None)
        .await
        .ok()
        .flatten()
        .map(|row| row.value)
        .or_else(|| account.test.clone())
    } else {
        account.test.clone()
    };
    let mut sent = 0usize;
    let mut last_error: Option<String> = None;
    for row in &tokens {
        match send_one(env, &account, &row.token, item, allow_test_mode, test_mode.as_deref()).await {
            Ok(()) => sent += 1,
            Err(message) => {
                if permanent_token_failure(&message) {
                    disable_token(db, &row.token).await?;
                }
                last_error = Some(message);
            }
        }
    }
    let status = if sent > 0 { STATUS_SENT } else { STATUS_FAILED };
    set_status(db, &item.id, lease, status, if sent > 0 { None } else { last_error.as_deref() }).await?;
    Ok(status.to_string())
}

/// رد FCM اللي معناه إن التوكن نفسه مات (التطبيق اتحذف/اتعاد تثبيته).
/// غير كده الفشل مؤقت (شبكة، ٥٠٠، حد معدل) والتوكن بيفضل شغال.
fn permanent_token_failure(message: &str) -> bool {
    let upper = message.to_uppercase();
    // `UNREGISTERED` / `NOT_FOUND` معناهم التوكن نفسه مات (التطبيق اتحذف/اتعاد تثبيته).
    if upper.contains("UNREGISTERED") || upper.contains("NOT REGISTERED") || upper.contains("NOT_FOUND") {
        return true;
    }
    // `INVALID_ARGUMENT` لوحده **مش** دليل: FCM بيستخدمه لأخطاء في حمولة الرسالة كمان،
    // فتوكن سليم كان بيتعطّل بسبب رسالة غلط. بنعطّله بس لو الرد نفسه بيقول إن التوكن مش صالح.
    upper.contains("INVALID_ARGUMENT")
        && (upper.contains("REGISTRATION TOKEN") || upper.contains("TOKEN IS NOT VALID") || upper.contains("INVALID REGISTRATION"))
}

/// تعطيل توكن بعد رد دائم من FCM (بند ٤٦). التعطيل بيتم مرة واحدة، وبعدها الإرسال
/// ما بيحاولش عليه تاني لأن الاستعلام بيقرا `active = 1` بس.
async fn disable_token(db: &D1Database, token: &str) -> Result<(), ApiError> {
    run_batch_n(
        db,
        vec![(
            "UPDATE push_tokens
                SET active = 0, last_seen_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE token = ?1 AND active = 1",
            vec![wasm_bindgen::JsValue::from_str(token)],
        )],
    )
    .await
    .map(|_| ())
    .map_err(|_| ApiError::Internal("failed to disable push token"))
}

async fn set_status(
    db: &D1Database,
    id: &str,
    lease: &str,
    status: &str,
    error: Option<&str>,
) -> Result<(), ApiError> {
    run_batch_n(
        db,
        vec![(
            "UPDATE notifications
                SET status = ?2, attempts = attempts + 1, last_error = ?3, sending_until = NULL,
                    sent_at = CASE WHEN ?2 = 'sent' THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') ELSE sent_at END
              WHERE id = ?1 AND sending_lease = ?4",
            vec![
                wasm_bindgen::JsValue::from_str(id),
                wasm_bindgen::JsValue::from_str(status),
                match error {
                    Some(value) => wasm_bindgen::JsValue::from_str(value),
                    None => wasm_bindgen::JsValue::NULL,
                },
                wasm_bindgen::JsValue::from_str(lease),
            ],
        )],
    )
    .await
    .map(|_| ())
    .map_err(|_| ApiError::Internal("failed to update notification status"))
}

/// محاكاة FCM مسموحة؟ **مش** في الإنتاج: إعداد اختباري كان هيسجل إشعار "sent"
/// وهو ما خرجش من السيرفر أصلًا.
fn test_push_allowed(environment: &str) -> bool {
    environment != "production"
}

/// إرسال لجهاز واحد.
async fn send_one(
    env: &Env,
    account: &ServiceAccount,
    token: &str,
    item: &Notification,
    allow_test_mode: bool,
    test_mode: Option<&str>,
) -> Result<(), String> {
    // مسار الاختبار: مفتاح فيه `test` بيحدد النتيجة من غير شبكة. **ممنوع في الإنتاج**:
    // إعداد اختباري وصل للبيئة الغلط كان هيسجل الإشعار "sent" وهو ما خرجش من السيرفر.
    if account.test.is_some() && !allow_test_mode {
        return Err("محاكاة FCM ممنوعة في الإنتاج".to_string());
    }
    if let Some(mode) = test_mode {
        return match mode {
            "ok" => Ok(()),
            // رد FCM الدائم: التوكن مش صالح (التطبيق اتحذف أو اتعمل له إعادة تثبيت).
            "unregistered" => Err("FCM رد 404: {\"error\":{\"status\":\"NOT_FOUND\",\"details\":[{\"errorCode\":\"UNREGISTERED\"}]}}".to_string()),
            // حمولة غلط بتوكن سليم: نفس رمز INVALID_ARGUMENT لكن التوكن مش هو المشكلة.
            "invalid_payload" => Err("FCM رد 400: {\"error\":{\"status\":\"INVALID_ARGUMENT\",\"message\":\"Invalid JSON payload received\"}}".to_string()),
            _ => Err("فشل إرسال (اختبار)".to_string()),
        };
    }
    let access = access_token(env, account).await?;
    let url = format!(
        "https://fcm.googleapis.com/v1/projects/{}/messages:send",
        account.project_id
    );
    let payload = serde_json::json!({
        "message": {
            "token": token,
            "notification": { "title": item.title_ar, "body": item.body_ar },
            "data": { "ref": item.id, "payload": item.data_json },
        }
    });
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(wasm_bindgen::JsValue::from_str(&payload.to_string())));
    let headers = Headers::new();
    headers
        .set("authorization", &format!("Bearer {access}"))
        .map_err(|_| "تعذر تجهيز هيدر الإرسال".to_string())?;
    headers
        .set("content-type", "application/json")
        .map_err(|_| "تعذر تجهيز هيدر الإرسال".to_string())?;
    init.with_headers(headers);
    let request = Request::new_with_init(&url, &init).map_err(|_| "تعذر تجهيز طلب FCM".to_string())?;
    let mut response = Fetch::Request(request)
        .send()
        .await
        .map_err(|_| "تعذر الوصول لـFCM".to_string())?;
    let status = response.status_code();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body = response.text().await.unwrap_or_default();
    Err(format!("FCM رد {}", status).to_string() + &format!(": {}", body.chars().take(120).collect::<String>()))
}

/// access token من حساب الخدمة: JWT موقّع RS256، وبعدها مقايضة على `oauth2.googleapis.com`.
async fn access_token(env: &Env, account: &ServiceAccount) -> Result<String, String> {
    let now = (Date::now().as_millis() / 1000) as i64;
    let header = base64url(br#"{"alg":"RS256","typ":"JWT"}"#);
    let claims = serde_json::json!({
        "iss": account.client_email,
        "scope": "https://www.googleapis.com/auth/firebase.messaging",
        "aud": "https://oauth2.googleapis.com/token",
        "iat": now,
        "exp": now + 3600,
    });
    let signing_input = format!("{}.{}", header, base64url(claims.to_string().as_bytes()));
    let signature = sign_rs256(&account.private_key, signing_input.as_bytes()).await?;
    let assertion = format!("{}.{}", signing_input, base64url(&signature));

    let body = format!(
        "grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer&assertion={}",
        assertion
    );
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(wasm_bindgen::JsValue::from_str(&body)));
    let headers = Headers::new();
    headers
        .set("content-type", "application/x-www-form-urlencoded")
        .map_err(|_| "تعذر تجهيز هيدر OAuth".to_string())?;
    init.with_headers(headers);
    let request = Request::new_with_init("https://oauth2.googleapis.com/token", &init)
        .map_err(|_| "تعذر تجهيز طلب OAuth".to_string())?;
    let mut response = Fetch::Request(request)
        .send()
        .await
        .map_err(|_| "تعذر الوصول لـOAuth".to_string())?;
    let text = response.text().await.unwrap_or_default();
    #[derive(Deserialize)]
    struct TokenResponse {
        access_token: String,
    }
    serde_json::from_str::<TokenResponse>(&text)
        .map(|parsed| parsed.access_token)
        .map_err(|_| "OAuth ما رجّعش access token".to_string())
}

fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4 + 2) / 3);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 63) as usize] as char);
        out.push(TABLE[((triple >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 63) as usize] as char);
        }
    }
    out
}

/// توقيع RS256 بـWebCrypto: استيراد المفتاح PKCS#8 وبعدها `subtle.sign`.
async fn sign_rs256(private_key_pem: &str, message: &[u8]) -> Result<Vec<u8>, String> {
    let der = pem_to_der(private_key_pem).ok_or_else(|| "مفتاح الخدمة مش PEM صالح".to_string())?;
    let subtle = subtle()?;
    let key_bytes = js_sys::Uint8Array::from(der.as_slice());
    let algorithm = js_sys::Object::new();
    js_sys::Reflect::set(&algorithm, &"name".into(), &"RSASSA-PKCS1-v1_5".into())
        .map_err(|_| "تعذر تجهيز الخوارزمية".to_string())?;
    js_sys::Reflect::set(&algorithm, &"hash".into(), &"SHA-256".into())
        .map_err(|_| "تعذر تجهيز الخوارزمية".to_string())?;
    let import_algorithm = js_sys::Object::new();
    js_sys::Reflect::set(&import_algorithm, &"name".into(), &"RSASSA-PKCS1-v1_5".into())
        .map_err(|_| "تعذر تجهيز الخوارزمية".to_string())?;
    js_sys::Reflect::set(&import_algorithm, &"hash".into(), &"SHA-256".into())
        .map_err(|_| "تعذر تجهيز الخوارزمية".to_string())?;
    let usages = js_sys::Array::new();
    usages.push(&"sign".into());
    let import = js_sys::Reflect::get(&subtle, &"importKey".into())
        .map_err(|_| "WebCrypto مش متاح".to_string())?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "WebCrypto مش متاح".to_string())?;
    let key_promise = import
        .call5(
            &subtle,
            &"pkcs8".into(),
            &key_bytes,
            &import_algorithm,
            &wasm_bindgen::JsValue::FALSE,
            &usages,
        )
        .map_err(|_| "تعذر استيراد المفتاح".to_string())?;
    let key = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::from(key_promise))
        .await
        .map_err(|_| "تعذر استيراد المفتاح".to_string())?;
    let sign = js_sys::Reflect::get(&subtle, &"sign".into())
        .map_err(|_| "WebCrypto مش متاح".to_string())?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "WebCrypto مش متاح".to_string())?;
    let data = js_sys::Uint8Array::from(message);
    let signature = sign
        .call3(&subtle, &algorithm, &key, &data)
        .map_err(|_| "تعذر التوقيع".to_string())?;
    let buffer = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::from(signature))
        .await
        .map_err(|_| "تعذر التوقيع".to_string())?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

fn subtle() -> Result<wasm_bindgen::JsValue, String> {
    let global = js_sys::global();
    let crypto = js_sys::Reflect::get(&global, &"crypto".into())
        .map_err(|_| "WebCrypto مش متاح".to_string())?;
    js_sys::Reflect::get(&crypto, &"subtle".into()).map_err(|_| "WebCrypto مش متاح".to_string())
}

/// PEM → DER (بيشيل السطور والعناوين ويفك base64).
fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect::<Vec<_>>()
        .join("");
    base64_decode(&body)
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut lookup = [255u8; 256];
    for (index, byte) in TABLE.iter().enumerate() {
        lookup[*byte as usize] = index as u8;
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        if byte == b'=' || byte == b'\n' || byte == b'\r' {
            continue;
        }
        let value = lookup[byte as usize];
        if value == 255 {
            return None;
        }
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::test_push_allowed;

    #[test]
    fn fcm_test_mode_is_never_allowed_in_production() {
        assert!(!test_push_allowed("production"), "الإنتاج ما يقبلش محاكاة FCM");
        assert!(test_push_allowed("local"), "المحلي بيقبل");
        assert!(test_push_allowed("test"), "بيئة الاختبار بتقبل");
    }
}

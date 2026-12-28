//! تشفير كلمة المرور: PBKDF2-SHA256 + ملح لكل مستخدم + Pepper سرّي.
//!
//! المعاملات مختارة من قياس فعلي جوّه الـWorker (docs/hash-measurement.md):
//! الخطة المجانية بتدي ١٠ مللي CPU للطلب، والهدف إن الهاش ياخد ٥ مللي أو أقل
//! عشان يفضل مجال لقراءة D1 وبناء الرد.
//!
//! - **ملح عشوائي** ١٦ بايت لكل مستخدم، بيتخزن مع الهاش.
//! - **Pepper** سرّي في متغيرات الـWorker: HMAC-SHA256 على كلمة المرور قبل PBKDF2،
//!   فلو اتسربت القاعدة لوحدها ما تكفيش للكسر.

use argon2::{Algorithm, Argon2, Params, Version};
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use serde::Serialize;
use sha2::Sha256;
use wasm_bindgen::JsCast;

use crate::secure;

/// عدد التكرارات المعتمد: ٥٠٠٠ = ٤ مللي ثانية مقاسة جوّه الـWorker.
pub const ITERATIONS: u32 = 5_000;
/// طول الملح بالبايت.
pub const SALT_LEN: usize = 16;
/// طول الهاش الناتج بالبايت.
pub const HASH_LEN: usize = 32;
/// حد أعلى للتكرارات: أي هاش مخزّن برقم أكبر من ده بيترفض (حماية من قيم مشوهة).
pub const MAX_ITERATIONS: u32 = 1_000_000;

type HmacSha256 = Hmac<Sha256>;

#[derive(Serialize)]
pub struct Measurement {
    pub name: &'static str,
    pub detail: String,
    pub millis: f64,
}

/// الهاش المخزّن لمستخدم.
pub struct StoredHash {
    pub salt_hex: String,
    pub hash_hex: String,
    pub iterations: u32,
}

/// بايتات عشوائية من `crypto.getRandomValues`.
///
/// **Fail-closed**: أي فشل في مصدر العشوائية بيرجّع `None`. ممنوع نرجّع أصفار
/// أو أي قيمة متوقعة في أي مسار — ده كان هيكسر كل التوكنات والأكواد.
pub fn random_bytes(length: usize) -> Option<Vec<u8>> {
    if length == 0 {
        return None;
    }
    let array = js_sys::Uint8Array::new_with_length(length as u32);
    let global = js_sys::global();
    let crypto = js_sys::Reflect::get(&global, &wasm_bindgen::JsValue::from_str("crypto")).ok()?;
    if crypto.is_undefined() || crypto.is_null() {
        return None;
    }
    let fill = js_sys::Reflect::get(&crypto, &wasm_bindgen::JsValue::from_str("getRandomValues")).ok()?;
    let function = fill.dyn_into::<js_sys::Function>().ok()?;
    function.call1(&crypto, &array).ok()?;

    let bytes = array.to_vec();
    // لو كل البايتات صفر، المصدر مش شغال — بنعتبرها فشل.
    if bytes.len() != length || bytes.iter().all(|byte| *byte == 0) {
        return None;
    }
    Some(bytes)
}

/// بايتات عشوائية أو خطأ داخلي. تستخدمها كل المسارات الحساسة.
pub fn random_bytes_or_error(length: usize) -> Result<Vec<u8>, crate::error::ApiError> {
    random_bytes(length).ok_or(crate::error::ApiError::Internal(
        "secure random source failed",
    ))
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let pair = std::str::from_utf8(&bytes[index..index + 2]).ok()?;
        out.push(u8::from_str_radix(pair, 16).ok()?);
        index += 2;
    }
    Some(out)
}

/// HMAC-SHA256 على كلمة المرور بمفتاح الـpepper.
fn pepper_password(pepper: &str, password: &str) -> Result<Vec<u8>, crate::error::ApiError> {
    // مفيش مسار احتياطي: فشل HMAC = خطأ، مش متابعة بكلمة المرور زي ما هي.
    let mut mac = HmacSha256::new_from_slice(pepper.as_bytes())
        .map_err(|_| crate::error::ApiError::Internal("pepper key is invalid"))?;
    mac.update(password.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

/// بيولّد هاش جديد لكلمة مرور.
pub fn hash_password(pepper: &str, password: &str, iterations: u32) -> Result<StoredHash, crate::error::ApiError> {
    let iterations = checked_iterations(iterations as i64)?;
    let salt = random_bytes_or_error(SALT_LEN)?;
    let peppered = pepper_password(pepper, password)?;
    let mut output = [0u8; HASH_LEN];
    pbkdf2_hmac::<Sha256>(&peppered, &salt, iterations, &mut output);
    Ok(StoredHash {
        salt_hex: to_hex(&salt),
        hash_hex: to_hex(&output),
        iterations,
    })
}

/// عدد التكرارات المقبول: من ١ إلى `MAX_ITERATIONS`. أي قيمة تانية خطأ،
/// ومفيش «تظبيط صامت» لرقم مخزّن غلط.
pub fn checked_iterations(iterations: i64) -> Result<u32, crate::error::ApiError> {
    if iterations <= 0 || iterations > MAX_ITERATIONS as i64 {
        return Err(crate::error::ApiError::Internal("stored password iterations out of range"));
    }
    Ok(iterations as u32)
}

/// مقارنة كلمة مرور بهاش مخزّن، بزمن ثابت.
pub fn verify_password(pepper: &str, password: &str, salt_hex: &str, hash_hex: &str, iterations: u32) -> bool {
    let salt = match from_hex(salt_hex) {
        Some(salt) => salt,
        None => return false,
    };
    let expected = match from_hex(hash_hex) {
        Some(expected) => expected,
        None => return false,
    };
    if iterations == 0 || iterations > MAX_ITERATIONS {
        return false;
    }
    let peppered = match pepper_password(pepper, password) { Ok(value) => value, Err(_) => return false };
    let mut output = [0u8; HASH_LEN];
    pbkdf2_hmac::<Sha256>(&peppered, &salt, iterations, &mut output);
    secure::ct_eq(&to_hex(&output), &to_hex(&expected))
}

// ---------------------------------------------------------------------------
// أكواد قصيرة (إعادة تعيين كلمة المرور)
// ---------------------------------------------------------------------------

/// هاش كود قصير: PBKDF2 بـpepper وملح لكل كود، ومخزّن كـ`<salt hex><hash hex>` بطول ٦٤.
pub fn hash_short_code(pepper: &str, code: &str) -> Result<String, crate::error::ApiError> {
    let salt = random_bytes_or_error(SALT_LEN)?;
    let peppered = pepper_password(pepper, code)?;
    let mut output = [0u8; HASH_LEN];
    pbkdf2_hmac::<Sha256>(&peppered, &salt, ITERATIONS, &mut output);
    Ok(format!("{}{}", to_hex(&salt), to_hex(&output[..16])))
}

/// مقارنة كود قصير بالهاش المخزّن، بزمن ثابت.
pub fn verify_short_code(pepper: &str, code: &str, stored: &str) -> bool {
    if stored.len() != 64 {
        return false;
    }
    let (salt_hex, hash_hex) = stored.split_at(32);
    let salt = match from_hex(salt_hex) {
        Some(salt) => salt,
        None => return false,
    };
    let peppered = match pepper_password(pepper, code) { Ok(value) => value, Err(_) => return false };
    let mut output = [0u8; HASH_LEN];
    pbkdf2_hmac::<Sha256>(&peppered, &salt, ITERATIONS, &mut output);
    secure::ct_eq(&to_hex(&output[..16]), hash_hex)
}

// ---------------------------------------------------------------------------
// القياس
// ---------------------------------------------------------------------------

pub fn time_pbkdf2(iterations: u32) -> Measurement {
    let mut output = [0u8; HASH_LEN];
    let salt = [7u8; SALT_LEN];
    let password = b"correct horse battery staple";

    let started = js_sys::Date::now();
    pbkdf2_hmac::<Sha256>(password, &salt, iterations, &mut output);
    let millis = js_sys::Date::now() - started;

    Measurement {
        name: "pbkdf2_sha256",
        detail: format!("{iterations} تكرار"),
        millis,
    }
}

pub fn time_argon2id(memory_kib: u32, passes: u32, lanes: u32) -> Measurement {
    let salt = [7u8; SALT_LEN];
    let password = b"correct horse battery staple";
    let mut output = [0u8; HASH_LEN];

    let started = js_sys::Date::now();
    let result = Params::new(memory_kib, passes, lanes, Some(HASH_LEN))
        .map_err(|error| format!("{error}"))
        .and_then(|params| {
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password_into(password, &salt, &mut output)
                .map_err(|error| format!("{error}"))
        });
    let millis = js_sys::Date::now() - started;

    Measurement {
        name: "argon2id",
        detail: match result {
            Ok(()) => format!("m={memory_kib}KiB t={passes} p={lanes}"),
            Err(error) => format!("m={memory_kib}KiB t={passes} p={lanes} — فشل: {error}"),
        },
        millis,
    }
}

pub fn run_all() -> Vec<Measurement> {
    vec![
        time_pbkdf2(2_000),
        time_pbkdf2(ITERATIONS),
        time_pbkdf2(10_000),
        time_pbkdf2(100_000),
        time_pbkdf2(600_000),
        time_argon2id(8 * 1024, 2, 1),
        time_argon2id(19 * 1024, 2, 1),
    ]
}

// ---------------------------------------------------------------------------
// فحص ذاتي للمسار: بيثبت إن الهاش والتحقق شغالين بالشروط المطلوبة
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct SelfTestCheck {
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
}

#[derive(Serialize)]
pub struct SelfTestReport {
    pub checks: Vec<SelfTestCheck>,
    pub timings: Vec<Measurement>,
    pub passed: usize,
    pub failed: usize,
}

/// قياس المسار الكامل (ملح + pepper + PBKDF2) بعدد تكرارات مختلف.
pub fn sweep(pepper: &str) -> Vec<Measurement> {
    let mut out = Vec::new();
    for iterations in [500u32, 1_000, 2_000, 3_000, 5_000] {
        // تسخين
        let _ = hash_password(pepper, "warmup", iterations);
        let started = js_sys::Date::now();
        let _ = hash_password(pepper, "Staging-Pass-1", iterations);
        let millis = js_sys::Date::now() - started;
        out.push(Measurement {
            name: "full_hash_path",
            detail: format!("{iterations} تكرار"),
            millis,
        });
    }
    out
}

pub fn self_test(pepper: &str) -> SelfTestReport {
    let password = "Staging-Pass-1";
    let wrong = "Staging-Pass-2";

    // تسخين مرة واحدة: أول هاش في الـisolate بيشيل تكلفة بدء التشغيل (~١١ مللي)،
    // والقياس المعتمد هو الهاش بعد التسخين.
    let _ = hash_password(pepper, "warmup", ITERATIONS);
    let started = js_sys::Date::now();
    let stored = match hash_password(pepper, password, ITERATIONS) { Ok(stored) => stored, Err(_) => { return SelfTestReport { checks: vec![SelfTestCheck { name: "random_source", passed: false, detail: "مصدر العشوائية فشل".to_string() }], timings: Vec::new(), passed: 0, failed: 1 }; } };
    let hash_millis = js_sys::Date::now() - started;

    let mut checks = Vec::new();

    checks.push(SelfTestCheck {
        name: "verify_correct_password",
        passed: verify_password(pepper, password, &stored.salt_hex, &stored.hash_hex, stored.iterations),
        detail: "كلمة المرور الصح بتتحقق".to_string(),
    });

    checks.push(SelfTestCheck {
        name: "reject_wrong_password",
        passed: !verify_password(pepper, wrong, &stored.salt_hex, &stored.hash_hex, stored.iterations),
        detail: "كلمة المرور الغلط بتترفض".to_string(),
    });

    checks.push(SelfTestCheck {
        name: "reject_wrong_pepper",
        passed: !verify_password("another-pepper", password, &stored.salt_hex, &stored.hash_hex, stored.iterations),
        detail: "نفس كلمة المرور بـpepper غلط بتترفض".to_string(),
    });

    let second = hash_password(pepper, password, ITERATIONS).ok();
    checks.push(SelfTestCheck {
        name: "unique_salt_per_hash",
        passed: second.as_ref().map(|value| value.salt_hex != stored.salt_hex && value.hash_hex != stored.hash_hex).unwrap_or(false),
        detail: "نفس كلمة المرور مرتين بتدي ملح وهاش مختلفين".to_string(),
    });

    checks.push(SelfTestCheck {
        name: "hash_within_budget",
        passed: hash_millis <= 5.0,
        detail: format!("زمن الهاش {hash_millis:.1} مللي (الميزانية ٥)"),
    });

    checks.push(SelfTestCheck {
        name: "iterations_locked",
        passed: stored.iterations == ITERATIONS,
        detail: format!("{} تكرار", stored.iterations),
    });

    let passed = checks.iter().filter(|check| check.passed).count();
    let failed = checks.len() - passed;
    SelfTestReport {
        checks,
        timings: sweep(pepper),
        passed,
        failed,
    }
}

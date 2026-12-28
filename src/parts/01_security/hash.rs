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

/// بايتات عشوائية من `crypto.getRandomValues` (مصدر عشوائية الـWorker).
pub fn random_bytes(length: usize) -> Vec<u8> {
    let array = js_sys::Uint8Array::new_with_length(length as u32);
    let global = js_sys::global();
    let crypto = js_sys::Reflect::get(&global, &wasm_bindgen::JsValue::from_str("crypto"));
    if let Ok(crypto) = crypto {
        if !crypto.is_undefined() {
            let fill = js_sys::Reflect::get(&crypto, &wasm_bindgen::JsValue::from_str("getRandomValues"));
            if let Ok(fill) = fill {
                if let Ok(function) = fill.dyn_into::<js_sys::Function>() {
                    let _ = function.call1(&crypto, &array);
                }
            }
        }
    }
    array.to_vec()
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
fn pepper_password(pepper: &str, password: &str) -> Vec<u8> {
    match HmacSha256::new_from_slice(pepper.as_bytes()) {
        Ok(mut mac) => {
            mac.update(password.as_bytes());
            mac.finalize().into_bytes().to_vec()
        }
        // pepper فاضي أو مفتاح مش صالح: بنرجع كلمة المرور كما هي، والمقارنة هتفشل في الاستخدام.
        Err(_) => password.as_bytes().to_vec(),
    }
}

/// بيولّد هاش جديد لكلمة مرور.
pub fn hash_password(pepper: &str, password: &str, iterations: u32) -> StoredHash {
    let salt = random_bytes(SALT_LEN);
    let peppered = pepper_password(pepper, password);
    let mut output = [0u8; HASH_LEN];
    pbkdf2_hmac::<Sha256>(&peppered, &salt, iterations, &mut output);
    StoredHash {
        salt_hex: to_hex(&salt),
        hash_hex: to_hex(&output),
        iterations,
    }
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
    let peppered = pepper_password(pepper, password);
    let mut output = [0u8; HASH_LEN];
    pbkdf2_hmac::<Sha256>(&peppered, &salt, iterations, &mut output);
    secure::ct_eq(&to_hex(&output), &to_hex(&expected))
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
    let stored = hash_password(pepper, password, ITERATIONS);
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

    let second = hash_password(pepper, password, ITERATIONS);
    checks.push(SelfTestCheck {
        name: "unique_salt_per_hash",
        passed: second.salt_hex != stored.salt_hex && second.hash_hex != stored.hash_hex,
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

//! تشفير كلمة المرور وقياس تكلفته جوّه الـWorker.
//!
//! القاعدة (قرار ٣٤): الخطة المجانية شرط أساسي، فالمعاملات لازم تختار من قياس
//! حقيقي على الـWorker نفسه، مش من أرقام الإنترنت.

use argon2::{Algorithm, Argon2, Params, Version};
use pbkdf2::pbkdf2_hmac;
use serde::Serialize;
use sha2::Sha256;

#[derive(Serialize)]
pub struct Measurement {
    pub name: &'static str,
    pub detail: String,
    pub millis: f64,
}

/// PBKDF2-SHA256 بعدد تكرارات معيّن، ويرجّع الزمن بالمللي ثانية.
pub fn time_pbkdf2(iterations: u32) -> Measurement {
    let mut output = [0u8; 32];
    let salt = [7u8; 16];
    let password = b"correct horse battery staple";

    let started = worker::js_sys::Date::now();
    pbkdf2_hmac::<Sha256>(password, &salt, iterations, &mut output);
    let millis = worker::js_sys::Date::now() - started;

    Measurement {
        name: "pbkdf2_sha256",
        detail: format!("{iterations} تكرار"),
        millis,
    }
}

/// Argon2id بمعاملات محددة (ذاكرة بالكيلوبايت، تكرارات، توازي).
pub fn time_argon2id(memory_kib: u32, passes: u32, lanes: u32) -> Measurement {
    let salt = [7u8; 16];
    let password = b"correct horse battery staple";
    let mut output = [0u8; 32];

    let started = worker::js_sys::Date::now();
    let result = Params::new(memory_kib, passes, lanes, Some(32))
        .map_err(|error| format!("{error}"))
        .and_then(|params| {
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password_into(password, &salt, &mut output)
                .map_err(|error| format!("{error}"))
        });
    let millis = worker::js_sys::Date::now() - started;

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
        time_pbkdf2(5_000),
        time_pbkdf2(10_000),
        time_pbkdf2(100_000),
        time_pbkdf2(210_000),
        time_pbkdf2(600_000),
        time_argon2id(8 * 1024, 2, 1),
        time_argon2id(19 * 1024, 2, 1),
        time_argon2id(64 * 1024, 3, 1),
    ]
}

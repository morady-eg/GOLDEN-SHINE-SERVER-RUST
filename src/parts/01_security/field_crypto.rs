//! تشفير بيانات شخصية على مستوى العمود (قرار ٥٧ — ٢٩ ديسمبر ٢٠٢٦).
//!
//! - **AES-256-GCM** لكل قيمة، وnonce عشوائي ١٢ بايت لكل تشفير.
//! - الصيغة المخزّنة: `v1:<nonce hex>:<ciphertext+tag hex>`.
//! - **فهرس أعمى** (blind index) للبحث: HMAC-SHA256 بمفتاح مستقل، بعد تطبيع القيمة
//!   (أرقام بس للموبايل والرقم القومي). البحث بيحصل على الـhash، مش على القيمة.
//! - المفاتيح في أسرار الـWorker: `PII_ENC_KEY` و`PII_INDEX_KEY`، ومفتاح مستقل تمامًا
//!   عن `PASSWORD_PEPPER`. مفيش أي مفتاح في القاعدة ولا في الريبو.
//! - أي مفتاح ناقص أو غلط = خطأ، مش متابعة بقيمة غير مشفّرة.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::error::ApiError;

type HmacSha256 = Hmac<Sha256>;

const VERSION: &str = "v1";
const NONCE_LEN: usize = 12;

fn secret_bytes(env: &worker::Env, name: &str) -> Result<Vec<u8>, ApiError> {
    let raw = env
        .secret(name)
        .map(|value| value.to_string())
        .map_err(|_| ApiError::Internal("missing encryption key"))?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::Internal("empty encryption key"));
    }
    // المفتاح بيتكتب hex (٦٤ حرف = ٣٢ بايت). أي شكل تاني = خطأ.
    if trimmed.len() != 64 {
        return Err(ApiError::Internal("encryption key must be 64 hex chars"));
    }
    let mut out = Vec::with_capacity(32);
    let bytes = trimmed.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let pair = std::str::from_utf8(&bytes[index..index + 2])
            .map_err(|_| ApiError::Internal("encryption key is not hex"))?;
        out.push(u8::from_str_radix(pair, 16).map_err(|_| ApiError::Internal("encryption key is not hex"))?);
        index += 2;
    }
    Ok(out)
}

fn cipher(env: &worker::Env) -> Result<Aes256Gcm, ApiError> {
    let key_bytes = secret_bytes(env, "PII_ENC_KEY")?;
    let key = Key::<Aes256Gcm>::from_slice(&key_bytes);
    Ok(Aes256Gcm::new(key))
}

/// بيشفّر قيمة ويرجّع `v1:<nonce>:<ciphertext>`.
pub fn encrypt(env: &worker::Env, plaintext: &str) -> Result<String, ApiError> {
    let cipher = cipher(env)?;
    let nonce_bytes = super::hash::random_bytes_or_error(NONCE_LEN)?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|_| ApiError::Internal("encryption failed"))?;
    Ok(format!("{}:{}:{}", VERSION, hex(&nonce_bytes), hex(&ciphertext)))
}

/// بيفك التشفير. مفتاح غلط أو قيمة متلاعب فيها = خطأ.
pub fn decrypt(env: &worker::Env, stored: &str) -> Result<String, ApiError> {
    let mut parts = stored.split(':');
    let version = parts.next().unwrap_or_default();
    if version != VERSION {
        return Err(ApiError::Internal("unknown ciphertext version"));
    }
    let nonce_hex = parts.next().ok_or(ApiError::Internal("malformed ciphertext"))?;
    let data_hex = parts.next().ok_or(ApiError::Internal("malformed ciphertext"))?;
    let nonce_bytes = unhex(nonce_hex).ok_or(ApiError::Internal("malformed nonce"))?;
    let data = unhex(data_hex).ok_or(ApiError::Internal("malformed ciphertext"))?;
    if nonce_bytes.len() != NONCE_LEN {
        return Err(ApiError::Internal("malformed nonce"));
    }
    let cipher = cipher(env)?;
    let plaintext = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), data.as_ref())
        .map_err(|_| ApiError::Internal("decryption failed"))?;
    String::from_utf8(plaintext).map_err(|_| ApiError::Internal("decrypted value is not utf-8"))
}

/// فهرس أعمى للبحث: HMAC-SHA256 بمفتاح مستقل عن مفتاح التشفير.
pub fn blind_index(env: &worker::Env, value: &str) -> Result<String, ApiError> {
    let key = secret_bytes(env, "PII_INDEX_KEY")?;
    let mut mac = <HmacSha256 as Mac>::new_from_slice(&key)
        .map_err(|_| ApiError::Internal("invalid index key"))?;
    mac.update(normalize(value).as_bytes());
    Ok(hex(&mac.finalize().into_bytes()))
}

/// نفس البصمة لكن على النص زي ما هو (من غير تجريد الأرقام). مستخدمة في عدّاد
/// المحاولات: أي مدخل بيتحوّل لـHMAC، فمستحيل يتخزن رقم خام في `login_attempts`.
pub fn blind_index_raw(env: &worker::Env, value: &str) -> Result<String, ApiError> {
    let key = secret_bytes(env, "PII_INDEX_KEY")?;
    let mut mac = <HmacSha256 as Mac>::new_from_slice(&key)
        .map_err(|_| ApiError::Internal("invalid index key"))?;
    mac.update(value.as_bytes());
    Ok(hex(&mac.finalize().into_bytes()))
}

/// تطبيع القيمة قبل الـhash: أرقام بس (للموبايل والرقم القومي).
pub fn normalize(value: &str) -> String {
    value.chars().filter(|ch| ch.is_ascii_digit()).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index < bytes.len() {
        let pair = std::str::from_utf8(&bytes[index..index + 2]).ok()?;
        out.push(u8::from_str_radix(pair, 16).ok()?);
        index += 2;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn normalize_keeps_digits_only() {
        assert_eq!(normalize("0100-000 0001"), "01000000001");
        assert_eq!(normalize("abc"), "");
    }
}

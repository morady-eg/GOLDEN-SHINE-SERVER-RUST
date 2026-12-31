//! توقيع SigV4 لطلبات S3 (Tigris) — من مكتبات موجودة أصلاً (`hmac`/`sha2`)، مفيش مكتبة جديدة.
//!
//! المرجع: AWS Signature Version 4 لخدمة `s3`. الطلبات اللي بنوقّعها هي `PUT` و`GET` على
//! مسار **path-style**: `{endpoint}/{bucket}/{key}`، بثلاث رؤوس موقّعة بس:
//! `host`, `x-amz-content-sha256`, `x-amz-date`.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::error::ApiError;

type HmacSha256 = Hmac<Sha256>;

/// بيانات الاعتماد — بتيجي من أسرار الـWorker، وعمرها ما بتتكتب في أي رد أو لوج.
pub struct Credentials<'a> {
    pub access_key: &'a str,
    pub secret_key: &'a str,
    pub region: &'a str,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

fn hmac(key: &[u8], data: &[u8]) -> Result<Vec<u8>, ApiError> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|_| ApiError::Internal("failed to build signing key"))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// ترميز RFC 3986 لمقطع واحد من المسار (`/` بتتفصل قبله).
fn uri_encode(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// المسار القانوني: كل مقطع مترمّز، والفواصل بينهم `/`.
pub fn canonical_path(path: &str) -> String {
    let encoded: Vec<String> = path
        .split('/')
        .map(|segment| uri_encode(segment))
        .collect();
    let joined = encoded.join("/");
    if joined.starts_with('/') {
        joined
    } else {
        format!("/{joined}")
    }
}

/// `YYYYMMDDTHHMMSSZ` و`YYYYMMDD` من وقت ISO (`2026-12-31T13:50:00.000Z`).
pub fn stamp(iso: &str) -> Result<(String, String), ApiError> {
    let digits: Vec<char> = iso.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 14 {
        return Err(ApiError::Internal("invalid timestamp for signing"));
    }
    let date: String = digits[0..8].iter().collect();
    let time: String = digits[8..14].iter().collect();
    Ok((format!("{date}T{time}Z"), date))
}

/// الرؤوس الموقّعة لطلب واحد: `(Authorization, x-amz-date, payload hash)`.
pub fn sign(
    method: &str,
    host: &str,
    path: &str,
    body: &[u8],
    iso_now: &str,
    creds: &Credentials<'_>,
) -> Result<(String, String, String), ApiError> {
    let (amz_date, date) = stamp(iso_now)?;
    let payload_hash = sha256_hex(body);
    let canonical_uri = canonical_path(path);

    let canonical_headers = format!(
        "host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
    );
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );

    let scope = format!("{date}/{}/s3/aws4_request", creds.region);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let secret = format!("AWS4{}", creds.secret_key);
    let date_key = hmac(secret.as_bytes(), date.as_bytes())?;
    let region_key = hmac(&date_key, creds.region.as_bytes())?;
    let service_key = hmac(&region_key, b"s3")?;
    let signing_key = hmac(&service_key, b"aws4_request")?;
    let signature = hex(&hmac(&signing_key, string_to_sign.as_bytes())?);

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        creds.access_key
    );
    Ok((authorization, amz_date, payload_hash))
}

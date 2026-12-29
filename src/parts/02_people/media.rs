//! صور الموظف وبطاقات الرقم القومي: فحص النوع والحجم والمحتوى قبل التخزين.
//!
//! النوع اللي بيقول العميل مش دليل — بنفحص أول بايتات الملف (magic bytes)،
//! وبنحسب `sha256` عشان يبقى فيه بصمة للمحتوى في التدقيق.

use crate::error::ApiError;
use sha2::{Digest, Sha256};

pub const MAX_BYTES: usize = 262_144;

pub struct Image {
    pub bytes: Vec<u8>,
    pub sha256: String,
}

/// بيتحقق من الصورة ويرجّع بايتاتها وبصمتها.
pub fn decode(mime_type: &str, base64_data: &str) -> Result<Image, ApiError> {
    let bytes = from_base64(base64_data)?;
    if bytes.is_empty() {
        return Err(ApiError::Validation("الصورة فاضية"));
    }
    if bytes.len() > MAX_BYTES {
        return Err(ApiError::Validation("حجم الصورة أكبر من ٢٥٦ كيلو"));
    }
    let detected = match bytes.as_slice() {
        [0x89, 0x50, 0x4E, 0x47, ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return Err(ApiError::Validation("المحتوى مش صورة معروفة")),
    };
    if detected != mime_type {
        return Err(ApiError::Validation("نوع الصورة مش مطابق لمحتواها"));
    }
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(Image { bytes, sha256: hex(&hasher.finalize()) })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// فك ترميز base64 قياسي (بدون أي مكتبة خارجية).
pub fn from_base64(text: &str) -> Result<Vec<u8>, ApiError> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in text.bytes() {
        let value = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err(ApiError::Validation("ترميز الصورة غير صحيح")),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::from_base64;

    #[test]
    fn فك_الترميز_بيرجّع_نفس_البايتات() {
        assert_eq!(from_base64("AQID").unwrap_or_default(), vec![1, 2, 3]);
        assert_eq!(from_base64("").unwrap_or_default(), Vec::<u8>::new());
    }
}

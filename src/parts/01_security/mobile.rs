//! تطبيع رقم الموبايل (قرار ٥٧ + خطة التشفير في `docs/crypto-plan.md`).
//!
//! الموبايل هو مُعرّف الدخول، فلازم نفس الرقم يدّي نفس الشكل (وبعدها نفس البصمة)
//! مهما اختلف الإدخال: مسافات، شرطات، `+20`، `0020`، أو أرقام عربية/فارسية.
//! الملف ده تطبيع بس — البصمة والتعبئة وربط الدخول خطوات منفصلة.

use crate::error::ApiError;

/// تطبيع رقم الموبايل المصري لشكل واحد: ١١ رقم بيبدأ بـ`01`.
pub fn normalize(input: &str) -> Result<String, ApiError> {
    let mut digits = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            '٠'..='٩' => Some((ch as u32 - '٠' as u32) as u8 + b'0'),
            '۰'..='۹' => Some((ch as u32 - '۰' as u32) as u8 + b'0'),
            c if c.is_ascii_digit() => Some(c as u8),
            _ => None,
        };
        if let Some(digit) = mapped {
            digits.push(digit as char);
        }
    }

    // توحيد كود الدولة: 0020… و20… و+20… كلهم بيبقوا 0…
    let local = if let Some(rest) = digits.strip_prefix("0020") {
        format!("0{rest}")
    } else if digits.len() == 12 && digits.starts_with("20") {
        format!("0{}", &digits[2..])
    } else {
        digits
    };

    if local.len() != 11 || !local.starts_with("01") {
        return Err(ApiError::Validation("رقم الموبايل غير صحيح"));
    }
    Ok(local)
}

/// البصمة الحتمية للموبايل: نفس الرقم = نفس البصمة مهما كان شكله.
pub fn blind_index(env: &worker::Env, input: &str) -> Result<String, ApiError> {
    let normalized = normalize(input)?;
    crate::parts::security::field_crypto::blind_index(env, &normalized)
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn نفس_الرقم_بأشكال_مختلفة_بيطلع_شكل_واحد() {
        let expected = "01000000001".to_string();
        assert_eq!(normalize("01000000001").unwrap(), expected);
        assert_eq!(normalize("+201000000001").unwrap(), expected);
        assert_eq!(normalize("00201000000001").unwrap(), expected);
        assert_eq!(normalize("0100 000 0001").unwrap(), expected);
        assert_eq!(normalize("0100-000-0001").unwrap(), expected);
        assert_eq!(normalize("٠١٠٠٠٠٠٠٠٠١").unwrap(), expected);
        assert_eq!(normalize("۰۱۰۰۰۰۰۰۰۰۱").unwrap(), expected);
    }

    #[test]
    fn الأرقام_الغلط_بترفض() {
        assert!(normalize("12345").is_err());
        assert!(normalize("0200000000").is_err());
        assert!(normalize("").is_err());
    }
}

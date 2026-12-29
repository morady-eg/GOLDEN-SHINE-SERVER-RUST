//! كود الموظف: ٤ أرقام، بيتولّد على السيرفر، ومحجوز للأبد.
//!
//! الحجز في `employee_code_reservations` (المفتاح الأساسي هو الكود نفسه)، فالتكرار
//! مستحيل حتى مع طلبين متزامنين: الخسّان بياخد تعارض مفتاح وبيجرّب رقم تاني.
//! والحجز ما بيتشالش مع حذف الموظف، فالكود ما بيرجعش يتستخدم تاني.

use crate::error::ApiError;
use worker::D1Database;

const ATTEMPTS: u32 = 32;

/// بيولّد كود مرشّح (٤ أرقام). الحجز نفسه بيتم جوه معاملة الإنشاء/الاستيراد،
/// فلو أي خطوة بعد الحجز فشلت بيرجع معاها — مفيش كود محجوز من غير موظف.
pub fn candidate() -> Result<String, ApiError> {
    let bytes = crate::parts::security::hash::random_bytes_or_error(2)?;
    let value = (u16::from(bytes[0]) << 8) | u16::from(bytes[1]);
    Ok(format!("{:04}", value % 10_000))
}

/// بيولّد كود ويحجزه في جملة واحدة (للاختبارات والأدوات). الإنشاء بيحجز جوه معاملته.
pub async fn reserve(db: &D1Database) -> Result<String, ApiError> {
    for _ in 0..32 {
        let code = candidate()?;
        let statement = db
            .prepare("INSERT INTO employee_code_reservations (code) VALUES (?1) ON CONFLICT(code) DO NOTHING RETURNING code")
            .bind(&[wasm_bindgen::JsValue::from_str(&code)])
            .map_err(|_| ApiError::Internal("failed to bind code reservation"))?;
        let rows = statement.all().await.map_err(|_| ApiError::Internal("failed to reserve employee code"))?;
        let taken = rows.results::<CodeRow>().map_err(|_| ApiError::Internal("failed to decode code reservation"))?;
        if !taken.is_empty() {
            return Ok(code);
        }
    }
    Err(ApiError::Internal("failed to allocate employee code"))
}

#[derive(serde::Deserialize)]
struct CodeRow {
    code: String,
}


#[cfg(test)]
mod tests {
    #[test]
    fn الكود_أربع_أرقام_بأصفار_بادئة() {
        // نفس صيغة التوليد بدون عشوائية: ٠ و٩٩٩٩ لازم يطلعوا ٤ حروف.
        assert_eq!(format!("{:04}", 0 % 10_000), "0000");
        assert_eq!(format!("{:04}", 9_999 % 10_000), "9999");
        assert_eq!(format!("{:04}", 65_535 % 10_000).len(), 4);
    }
}

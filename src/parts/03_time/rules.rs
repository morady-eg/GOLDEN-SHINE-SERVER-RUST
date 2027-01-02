//! الجزء ٣ — قواعد الوقت: القراءة، الأخص-بيغلب، وحساب نافذة الوردية.
//!
//! المصدر الملزم `docs/reference/rules.md` (قسم «قواعد الوقت»):
//! - البصمة مقبولة من `window_open_minutes` قبل بداية الوردية لحد `window_close_minutes` بعدها.
//! - التأخير بعد `grace_minutes`، والخصم بس لما `late_deduction_enabled = 1`.
//! - الأخص بيغلب: عام ← مجموعة ← موقع، والموقع يغلب المجموعة دايمًا.
//! - لو الموقع في أكتر من مجموعة، الأحدث تعديلًا في الاستثناءات هو اللي يغلب.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use worker::*;

use crate::error::ApiError;
use crate::parts::security::routes::bound;

/// الحقول القابلة للتجاوز لكل موقع/مجموعة.
pub const RULE_FIELDS: [&str; 6] = [
    "grace_minutes",
    "window_open_minutes",
    "window_close_minutes",
    "late_deduction_enabled",
    "rest_days_per_month",
    "late_minute_rate_piasters",
];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Rules {
    pub grace_minutes: i64,
    pub window_open_minutes: i64,
    pub window_close_minutes: i64,
    pub late_deduction_enabled: i64,
    pub rest_days_per_month: i64,
    pub late_minute_rate_piasters: i64,
    pub late_deduction_tiers_json: Option<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            grace_minutes: 15,
            window_open_minutes: 15,
            window_close_minutes: 180,
            late_deduction_enabled: 0,
            rest_days_per_month: 4,
            late_minute_rate_piasters: 0,
            late_deduction_tiers_json: None,
        }
    }
}

/// حدود كل حقل من **القاعدة** (`rule_limits`). الحد الناقص = ٥٠٠، مش حد افتراضي في الكود.
pub async fn rule_limits(db: &worker::D1Database, field: &str) -> Result<Option<(i64, i64)>, ApiError> {
    #[derive(Deserialize)]
    struct LimitRow {
        min_value: i64,
        max_value: i64,
    }
    let row = bound(
        db,
        "SELECT min_value, max_value FROM rule_limits WHERE field = ?1",
        &[wasm_bindgen::JsValue::from_str(field)],
    )?
    .first::<LimitRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read rule limits"))?;
    Ok(row.map(|value| (value.min_value, value.max_value)))
}

/// القيمة الافتراضية لكل حقل من **القاعدة** (`rule_limits.default_value`، ترحيل `0069`).
/// الافتراضي الناقص = ٥٠٠ في مسار الإعادة، مش رقم مخبّي في الكود.
pub async fn rule_default(db: &worker::D1Database, field: &str) -> Result<Option<i64>, ApiError> {
    #[derive(Deserialize)]
    struct DefaultRow {
        default_value: Option<i64>,
    }
    let row = bound(
        db,
        "SELECT default_value FROM rule_limits WHERE field = ?1",
        &[wasm_bindgen::JsValue::from_str(field)],
    )?
    .first::<DefaultRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read rule defaults"))?;
    Ok(row.and_then(|value| value.default_value))
}

/// نفس الحدود، بس لكل الحقول مرة واحدة (للقراءة في مسار الحساب).
pub async fn load_rule_limits(db: &worker::D1Database) -> Result<Vec<String>, ApiError> {
    #[derive(Deserialize)]
    struct FieldRow {
        field: String,
    }
    let rows = bound(db, "SELECT field FROM rule_limits", &[])?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read rule limits"))?
        .results::<FieldRow>()
        .map_err(|_| ApiError::Internal("failed to read rule limits"))?;
    let fields: Vec<String> = rows.into_iter().map(|row| row.field).collect();
    if fields.is_empty() {
        return Err(ApiError::Internal("rule limits are missing from the database"));
    }
    Ok(fields)
}

impl Rules {
    /// بيقرا حقل بالاسم (للاستثناءات).
    pub fn get(&self, field: &str) -> Option<i64> {
        match field {
            "grace_minutes" => Some(self.grace_minutes),
            "window_open_minutes" => Some(self.window_open_minutes),
            "window_close_minutes" => Some(self.window_close_minutes),
            "late_deduction_enabled" => Some(self.late_deduction_enabled),
            "rest_days_per_month" => Some(self.rest_days_per_month),
            "late_minute_rate_piasters" => Some(self.late_minute_rate_piasters),
            _ => None,
        }
    }

    pub fn set(&mut self, field: &str, value: i64) {
        match field {
            "grace_minutes" => self.grace_minutes = value,
            "window_open_minutes" => self.window_open_minutes = value,
            "window_close_minutes" => self.window_close_minutes = value,
            "late_deduction_enabled" => self.late_deduction_enabled = value,
            "rest_days_per_month" => self.rest_days_per_month = value,
            "late_minute_rate_piasters" => self.late_minute_rate_piasters = value,
            _ => {}
        }
    }
}

/// القاعدة العامة (صف واحد `id = 'global'`).
pub async fn load_global_rules(db: &worker::D1Database) -> Result<Rules, ApiError> {
    let row = bound(
        db,
        "SELECT grace_minutes, window_open_minutes, window_close_minutes, late_deduction_enabled,
                rest_days_per_month, late_minute_rate_piasters, late_deduction_tiers_json
           FROM attendance_rules WHERE id = 'global'",
        &[],
    )?
    .first::<Rules>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read attendance rules"))?;
    // مفيش افتراضي في الكود: صف القاعدة العامة غايب = ٥٠٠، مش ١٥/١٥/١٨٠/٤.
    row.ok_or(ApiError::Internal("global attendance rules row is missing"))
}

#[derive(Deserialize, Debug)]
pub struct OverrideRow {
    pub scope_id: String,
    pub field: String,
    pub value_int: i64,
    pub updated_at: String,
    pub rowid: i64,
}

/// ترتيب الاستثناءات: الأقدم الأول، فالأحدث يغلب. والتعادل بيتحسم بـ`rowid` (الأحدث إدخالًا)
/// — **نفس** القاعدة اللي ترحيل `0049` بيستخدمها، عشان الترحيل ما يغيّرش القاعدة السارية.
pub fn order_overrides(rows: &mut [OverrideRow]) {
    rows.sort_by(|left, right| {
        left.updated_at
            .cmp(&right.updated_at)
            .then(left.rowid.cmp(&right.rowid))
    });
}

#[derive(Deserialize)]
struct GroupRow {
    group_id: String,
}

/// القواعد السارية لموقع + مصدر كل قيمة (`global` / `group:<id>` / `site:<id>`).
pub async fn resolve_rules(
    db: &worker::D1Database,
    site_id: Option<&str>,
) -> Result<(Rules, BTreeMap<String, String>), ApiError> {
    let mut rules = load_global_rules(db).await?;
    let mut sources: BTreeMap<String, String> = RULE_FIELDS
        .iter()
        .map(|field| (field.to_string(), "global".to_string()))
        .collect();
    let Some(site_id) = site_id else {
        return Ok((rules, sources));
    };

    // المجموعات الأول (مرتبة بالأقدم)، فالموقع بعدها — عشان الموقع يغلب دايمًا،
    // ولو أكتر من مجموعة، الأحدث تعديلًا هو اللي يغلب.
    let groups = bound(
        db,
        "SELECT group_id FROM site_group_members WHERE site_id = ?1",
        &[wasm_bindgen::JsValue::from_str(site_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read site groups"))?
    .results::<GroupRow>()
    .map_err(|_| ApiError::Internal("failed to read site groups"))?;

    let mut group_overrides: Vec<OverrideRow> = Vec::new();
    for group in &groups {
        let rows = bound(
            db,
            "SELECT scope_id, field, value_int, updated_at, rowid FROM rule_overrides
              WHERE scope_type = 'group' AND scope_id = ?1",
            &[wasm_bindgen::JsValue::from_str(&group.group_id)],
        )?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read group overrides"))?
        .results::<OverrideRow>()
        .map_err(|_| ApiError::Internal("failed to read group overrides"))?;
        group_overrides.extend(rows);
    }
    order_overrides(&mut group_overrides);
    let known_fields = load_rule_limits(db).await?;
    for row in group_overrides {
        if known_fields.contains(&row.field) {
            rules.set(&row.field, row.value_int);
            sources.insert(row.field.clone(), format!("group:{}", row.scope_id));
        }
    }

    let site_rows = bound(
        db,
        "SELECT scope_id, field, value_int, updated_at, rowid FROM rule_overrides
          WHERE scope_type = 'site' AND scope_id = ?1",
        &[wasm_bindgen::JsValue::from_str(site_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read site overrides"))?
    .results::<OverrideRow>()
    .map_err(|_| ApiError::Internal("failed to read site overrides"))?;
    for row in site_rows {
        if known_fields.contains(&row.field) {
            rules.set(&row.field, row.value_int);
            sources.insert(row.field, format!("site:{site_id}"));
        }
    }

    Ok((rules, sources))
}

/// نافذة الوردية بتوقيت القاهرة: `(shift_start_utc, opens_utc, closes_utc)`.
///
/// المدخل وقت محلي صريح (توقيت القاهرة)، والتحويل لـUTC ببيانات المناطق (توقيت صيفي مصري)،
/// ومفيش أي اعتماد على توقيت الجهاز.
pub fn shift_window(shift_start_local: &str, rules: &Rules) -> Result<(String, String, String), ApiError> {
    let start_local = super::cairo::parse_local(shift_start_local)
        .ok_or(ApiError::Validation("بداية الوردية لازم تكون وقت صحيح بتوقيت القاهرة"))?;
    let start = super::cairo::local_to_utc(start_local)
        .ok_or(ApiError::Validation("الوقت ده مش موجود في توقيت القاهرة (لحظة تغيير الساعة)"))?;
    let opens = start - rules.window_open_minutes * 60;
    let closes = start + rules.window_close_minutes * 60;
    Ok((
        super::cairo::format_utc(start),
        super::cairo::format_utc(opens),
        super::cairo::format_utc(closes),
    ))
}

/// بيقرا `YYYY-MM-DDTHH:MM:SSZ` (UTC) اللي طلع من `shift_window`.
pub fn parse_utc(text: &str) -> Option<i64> {
    let text = text.trim().trim_end_matches('Z');
    let bytes = text.as_bytes();
    if bytes.len() < 16 || bytes[10] != b'T' || bytes[13] != b':' {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let hour: i64 = text[11..13].parse().ok()?;
    let minute: i64 = text[14..16].parse().ok()?;
    let second: i64 = if bytes.len() >= 19 { text[17..19].parse().unwrap_or(0) } else { 0 };
    Some(super::cairo::days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// الشريحة اللي التأخير واقع فيها (لو الشرائح متسجّلة)، وإلا `None`.
fn tier_amount(rules: &Rules, minutes: i64) -> Option<i64> {
    let raw = rules.late_deduction_tiers_json.as_deref()?;
    let serde_json::Value::Array(tiers) = serde_json::from_str::<serde_json::Value>(raw).ok()? else {
        return None;
    };
    for tier in tiers {
        let up_to = tier.get("up_to_minutes").and_then(|value| value.as_i64()).unwrap_or(0);
        let amount = tier.get("amount_piasters").and_then(|value| value.as_i64()).unwrap_or(0);
        if minutes <= up_to {
            return Some(amount);
        }
    }
    None
}

/// مبلغ خصم التأخير لدقايق محددة: الشريحة اللي التأخير واقع فيها بتغلب معدل الدقيقة،
/// ولو مفيش شرائح بيبقى الدقايق × المعدل الثابت.
pub fn late_amount(rules: &Rules, minutes: i64) -> i64 {
    if minutes <= 0 || rules.late_deduction_enabled == 0 {
        return 0;
    }
    match tier_amount(rules, minutes) {
        Some(amount) => amount,
        None => minutes * rules.late_minute_rate_piasters,
    }
}

/// بند ٩ (قرار محمد ٣١ ديسمبر ٢٠٢٦): خصم الدقيقة من **يومية الموظف**:
/// (الأساسي ÷ ٣٠) ÷ ٤٨٠. الشرائح لو متسجّلة بتفضل زي ما هي.
/// الـ٤٨٠ هي يوم العمل المعتمد (٨ ساعات) — **مش** دقايق وردية الموظف: وردية ٢٤٠ أو
/// ٧٢٠ كانت بتغيّر قيمة الدقيقة، وده اللي اتصلح في H-06 من المراجعة الشاملة.
/// والسماح بيتطبق قبل النداء (`rules.grace_minutes`)، ولو اتجاوزه بيتحسب كل الدقايق.
pub const MINUTES_PER_WORK_DAY: i64 = 480;

pub fn late_amount_from_daily(
    rules: &Rules,
    minutes: i64,
    basic_piasters: i64,
    _shift_minutes: i64,
) -> i64 {
    if minutes <= 0 || rules.late_deduction_enabled == 0 {
        return 0;
    }
    if let Some(amount) = tier_amount(rules, minutes) {
        return amount;
    }
    if basic_piasters <= 0 {
        return 0;
    }
    let denom = 30 * MINUTES_PER_WORK_DAY;
    // تقريب مرة واحدة (half up) زي باقي المرتب.
    (minutes * basic_piasters * 2 + denom) / (2 * denom)
}

/// تطبيع شرائح التأخير: مصفوفة مرتبة تصاعديًا أو `None`.
pub fn normalize_tiers(value: &serde_json::Value) -> Result<Option<String>, ApiError> {
    if value.is_null() {
        return Ok(None);
    }
    let rows = value
        .as_array()
        .ok_or(ApiError::Validation("شرائح التأخير لازم تكون مصفوفة"))?;
    if rows.len() > 20 {
        return Err(ApiError::Validation("عدد شرائح التأخير ٢٠ كحد أقصى"));
    }
    let mut last = 0;
    let mut out: Vec<serde_json::Value> = Vec::new();
    for row in rows {
        let up = row
            .get("up_to_minutes")
            .and_then(|value| value.as_i64())
            .ok_or(ApiError::Validation("كل شريحة محتاجة up_to_minutes"))?;
        let amount = row
            .get("amount_piasters")
            .and_then(|value| value.as_i64())
            .ok_or(ApiError::Validation("كل شريحة محتاجة amount_piasters"))?;
        if up <= 0 || amount < 0 || up <= last {
            return Err(ApiError::Validation(
                "الشرائح لازم تكون مرتبة تصاعديًا وبقيم موجبة",
            ));
        }
        last = up;
        out.push(serde_json::json!({ "up_to_minutes": up, "amount_piasters": amount }));
    }
    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::Value::Array(out).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn نافذة_الوردية_شتوي_٧٤٥_و١١٠٠() {
        let rules = Rules::default();
        let (start, opens, closes) = shift_window("2026-12-01T08:00", &rules).unwrap();
        assert_eq!(start, "2026-12-01T06:00:00Z", "شتوي +٢");
        assert_eq!(opens, "2026-12-01T05:45:00Z");
        assert_eq!(closes, "2026-12-01T09:00:00Z");
        // بالتوقيت المحلي: ٧:٤٥ و١١:٠٠ لوردية ٨:٠٠.
        let local_open = crate::parts::time::cairo::utc_to_local(
            crate::parts::time::cairo::local_to_utc(crate::parts::time::cairo::parse_local("2026-12-01T07:45").unwrap()).unwrap(),
        );
        assert_eq!(crate::parts::time::cairo::format_local(local_open), "2026-12-01T07:45");
    }

    #[test]
    fn نافذة_الوردية_صيفي_فارق_تلات_ساعات() {
        let rules = Rules::default();
        let (start, opens, closes) = shift_window("2026-07-15T08:00", &rules).unwrap();
        assert_eq!(start, "2026-07-15T05:00:00Z", "صيفي +٣");
        assert_eq!(opens, "2026-07-15T04:45:00Z");
        assert_eq!(closes, "2026-07-15T08:00:00Z");
    }

    #[test]
    fn وردية_بتعدي_نص_الليل() {
        let rules = Rules::default();
        let (start, opens, closes) = shift_window("2026-12-01T23:30", &rules).unwrap();
        assert_eq!(start, "2026-12-01T21:30:00Z");
        assert_eq!(opens, "2026-12-01T21:15:00Z");
        assert_eq!(closes, "2026-12-02T00:30:00Z");
    }

    #[test]
    fn وقت_غلط_بيترفض() {
        let rules = Rules::default();
        assert!(shift_window("2026-12-01", &rules).is_ok(), "تاريخ من غير وقت = منتصف الليل");
        assert!(shift_window("2026-02-30T08:00", &rules).is_err(), "يوم ٣٠ في فبراير مرفوض");
        assert!(shift_window("", &rules).is_err());
        assert!(shift_window("2026-12-01T25:00", &rules).is_err());
    }

    #[test]
    fn الشرائح_لازم_مرتبة() {
        let ok = serde_json::json!([{ "up_to_minutes": 10, "amount_piasters": 500 }, { "up_to_minutes": 30, "amount_piasters": 1500 }]);
        assert!(normalize_tiers(&ok).unwrap().is_some());
        let bad = serde_json::json!([{ "up_to_minutes": 30, "amount_piasters": 500 }, { "up_to_minutes": 10, "amount_piasters": 1500 }]);
        assert!(normalize_tiers(&bad).is_err());
        assert!(normalize_tiers(&serde_json::Value::Null).unwrap().is_none());
    }

    #[test]
    fn التعادل_بيتحسم_بالـrowid_زي_الترحيل() {
        let mut rows = vec![
            OverrideRow { scope_id: "a".into(), field: "grace_minutes".into(), value_int: 9, updated_at: "2026-12-01T00:00:00.000Z".into(), rowid: 5 },
            OverrideRow { scope_id: "b".into(), field: "grace_minutes".into(), value_int: 4, updated_at: "2026-12-01T00:00:00.000Z".into(), rowid: 9 },
        ];
        order_overrides(&mut rows);
        // نفس التوقيت: اللي rowid بتاعه أكبر هو اللي يغلب (آخر واحد في الترتيب).
        assert_eq!(rows.last().unwrap().scope_id, "b");
        assert_eq!(rows.last().unwrap().value_int, 4);
    }

    #[test]
    fn خصم_التأخير_من_يومية_الموظف() {
        // بند ٩: قيمة الدقيقة = (الأساسي ÷ ٣٠) ÷ دقايق الوردية.
        let mut rules = Rules::default();
        rules.late_deduction_enabled = 1;
        rules.late_deduction_tiers_json = None;
        // ٤٨٠ دقيقة وردية، ١٦ دقيقة تأخير.
        // ٣٠٠٠ جنيه ⇒ يومية ١٠٠ جنيه ⇒ دقيقة ٢٠.٨٣ قرش × ١٦ = ٣٣٣ قرش.
        assert_eq!(late_amount_from_daily(&rules, 16, 300_000, 480), 333);
        // ٦٠٠٠ جنيه ⇒ ٦٦٧ قرش.
        assert_eq!(late_amount_from_daily(&rules, 16, 600_000, 480), 667);
        // ٩٠٠٠ جنيه ⇒ ١٠٠٠ قرش.
        assert_eq!(late_amount_from_daily(&rules, 16, 900_000, 480), 1000);
        // H-06 (المراجعة الشاملة): دقايق الوردية ما بتغيّرش قيمة الدقيقة — المقام ٤٨٠ دايمًا.
        // نفس الراتب بوردية ٢٤٠ دقيقة لازم يطلع نفس الرقم بتاع وردية ٤٨٠ (٣٣٣)، مش ٦٦٧.
        assert_eq!(late_amount_from_daily(&rules, 16, 300_000, 240), 333);
        assert_eq!(late_amount_from_daily(&rules, 16, 300_000, 720), 333);
        // مفيش تأخير أو الخصم مقفول = صفر.
        assert_eq!(late_amount_from_daily(&rules, 0, 300_000, 480), 0);
        rules.late_deduction_enabled = 0;
        assert_eq!(late_amount_from_daily(&rules, 16, 300_000, 480), 0);
    }

    #[test]
    fn الشرائح_بتغلب_اليومية_لو_متسجلة() {
        let mut rules = Rules::default();
        rules.late_deduction_enabled = 1;
        rules.late_deduction_tiers_json =
            Some(r#"[{"up_to_minutes":10,"amount_piasters":500},{"up_to_minutes":30,"amount_piasters":1500}]"#.to_string());
        // ١٦ دقيقة جوّه الشريحة التانية ⇒ ١٥٠٠ قرش مهما كان الراتب.
        assert_eq!(late_amount_from_daily(&rules, 16, 900_000, 480), 1500);
        assert_eq!(late_amount_from_daily(&rules, 16, 300_000, 480), 1500);
    }

    #[test]
    fn الحدود_بتتقرا_من_القاعدة() {
        // الحدود مابقتش في الكود: الترحيل 0059 هو مصدرها، والكود بيتأكد من الأسماء بس.
        assert_eq!(RULE_FIELDS.len(), 6, "عدد حقول القواعد اتغير من غير تحديث الترحيل");
    }
}

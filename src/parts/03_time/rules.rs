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

/// حدود معقولة لكل حقل (حماية من الأرقام الشاذة، مش قاعدة عمل).
pub fn limits(field: &str) -> Option<(i64, i64)> {
    match field {
        "grace_minutes" => Some((0, 120)),
        "window_open_minutes" => Some((0, 240)),
        "window_close_minutes" => Some((30, 720)),
        "late_deduction_enabled" => Some((0, 1)),
        "rest_days_per_month" => Some((0, 8)),
        "late_minute_rate_piasters" => Some((0, 100_000)),
        _ => None,
    }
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
    Ok(row.unwrap_or_default())
}

#[derive(Deserialize)]
struct OverrideRow {
    scope_id: String,
    field: String,
    value_int: i64,
    updated_at: String,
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
            "SELECT scope_id, field, value_int, updated_at FROM rule_overrides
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
    group_overrides.sort_by(|left, right| left.updated_at.cmp(&right.updated_at));
    for row in group_overrides {
        if limits(&row.field).is_some() {
            rules.set(&row.field, row.value_int);
            sources.insert(row.field.clone(), format!("group:{}", row.scope_id));
        }
    }

    let site_rows = bound(
        db,
        "SELECT scope_id, field, value_int, updated_at FROM rule_overrides
          WHERE scope_type = 'site' AND scope_id = ?1",
        &[wasm_bindgen::JsValue::from_str(site_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read site overrides"))?
    .results::<OverrideRow>()
    .map_err(|_| ApiError::Internal("failed to read site overrides"))?;
    for row in site_rows {
        if limits(&row.field).is_some() {
            rules.set(&row.field, row.value_int);
            sources.insert(row.field, format!("site:{site_id}"));
        }
    }

    Ok((rules, sources))
}

/// ثواني من ١٩٧٠ لوقت ISO بصيغة `YYYY-MM-DDTHH:MM:SSZ` (أو من غير `Z`).
fn parse_iso_utc(text: &str) -> Option<i64> {
    let text = text.trim().trim_end_matches('Z');
    let bytes = text.as_bytes();
    if bytes.len() < 16 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let hour: i64 = text[11..13].parse().ok()?;
    let minute: i64 = text[14..16].parse().ok()?;
    let second: i64 = if bytes.len() >= 19 { text[17..19].parse().unwrap_or(0) } else { 0 };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

fn format_iso_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        (rest % 3_600) / 60,
        rest % 60
    )
}

/// أيام من ١٩٧٠-٠١-٠١ (خوارزمية Hinnant).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// نافذة الوردية: `(opens_at, closes_at)` بصيغة ISO UTC، من بداية الوردية كنقطة زمنية.
pub fn shift_window(shift_start_iso: &str, rules: &Rules) -> Result<(String, String), ApiError> {
    let start = parse_iso_utc(shift_start_iso)
        .ok_or(ApiError::Validation("بداية الوردية لازم تكون وقت ISO"))?;
    let opens = start - rules.window_open_minutes * 60;
    let closes = start + rules.window_close_minutes * 60;
    Ok((format_iso_utc(opens), format_iso_utc(closes)))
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
    fn نافذة_الوردية_١٥_قبل_و٣_ساعات_بعد() {
        let rules = Rules::default();
        let (opens, closes) = shift_window("2026-12-01T08:00:00Z", &rules).unwrap();
        assert_eq!(opens, "2026-12-01T07:45:00Z");
        assert_eq!(closes, "2026-12-01T11:00:00Z");
    }

    #[test]
    fn نافذة_وردية_بتعدي_نص_الليل() {
        let rules = Rules::default();
        let (opens, closes) = shift_window("2026-12-01T23:30:00Z", &rules).unwrap();
        assert_eq!(opens, "2026-12-01T23:15:00Z");
        assert_eq!(closes, "2026-12-02T02:30:00Z");
    }

    #[test]
    fn وقت_غلط_بيترفض() {
        let rules = Rules::default();
        assert!(shift_window("2026-12-01", &rules).is_err());
        assert!(shift_window("", &rules).is_err());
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
    fn الحدود_معروفة_لكل_حقل() {
        for field in RULE_FIELDS {
            assert!(limits(field).is_some(), "حقل من غير حدود: {field}");
        }
        assert!(limits("nope").is_none());
    }
}

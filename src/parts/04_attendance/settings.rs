//! الجزء ٤ — إعدادات السيرفر: القيم اللي بتتعدل من تطبيق الأدمن من غير نشر نسخة.
//!
//! قرار صاحب النظام (٢٩ ديسمبر ٢٠٢٦): مفيش رقم أو قاعدة مكتوبة جوّه الكود. أي قيمة قابلة
//! للتغيير تتخزن في القاعدة، ومدير التشغيل يعدّلها وتشتغل على طول. الكتالوج الكامل في
//! `docs/settings-catalogue.md`.
//!
//! **قيمة واحدة، مكان واحد:**
//! - `settings` هو الجدول العام لكل قيمة مالهاش استثناء لكل موقع.
//! - قواعد الحضور اللي ليها استثناء لكل موقع أو مجموعة مكانها `attendance_rules` +
//!   `rule_overrides` (الجزء ٣)، وبتتقرا وتتعدل من نفس الواجهة هنا بمفاتيح `attendance.*`.
//!
//! القراءة والتعديل لمدير التشغيل بس (`settings.edit` + دور `ops`)، وكل تعديل بيتسجل في
//! `audit_log` بالقيمة القديمة والجديدة. مفيش كاش: القيمة بتتقرا من القاعدة في كل طلب.
//! قيمة مطلوبة ومش موجودة = خطأ خدمة (٥٠٠)، مش قيمة افتراضية مخبّية في الكود.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, run_batch_n, UserRow};
use crate::parts::time::rules::{load_global_rules, normalize_tiers, Rules};

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// الإعدادات لمدير التشغيل بس — مفتاح `settings.edit` **و**دور `ops`.
async fn require_ops_settings(req: &Request, env: &Env) -> Result<UserRow, ApiError> {
    let actor = require(req, env, "settings.edit").await?;
    if actor.role_code != "ops" {
        return Err(ApiError::Forbidden("إعدادات السيرفر لمدير التشغيل بس"));
    }
    Ok(actor)
}

#[derive(Deserialize)]
struct SettingRow {
    key: String,
    value: String,
    value_type: String,
    section: String,
    label_ar: String,
    editable_by: String,
    min_value: Option<String>,
    max_value: Option<String>,
    default_value: Option<String>,
    deprecated: i64,
    updated_at: String,
}

/// بيحوّل القيمة المخزّنة (نص) لكائن JSON حسب نوعها.
fn typed_value(value: &str, value_type: &str) -> serde_json::Value {
    match value_type {
        "int" => value
            .parse::<i64>()
            .map(|number| serde_json::json!(number))
            .unwrap_or(serde_json::Value::Null),
        "bool" => serde_json::json!(matches!(value, "1" | "true")),
        "json" => serde_json::from_str(value).unwrap_or(serde_json::Value::Null),
        _ => serde_json::json!(value),
    }
}

fn setting_view(row: &SettingRow, source: &str) -> serde_json::Value {
    serde_json::json!({
        "key": row.key,
        "value": typed_value(&row.value, &row.value_type),
        "value_type": row.value_type,
        "section": row.section,
        "label_ar": row.label_ar,
        "editable_by": row.editable_by,
        "min": row.min_value.as_deref().and_then(|text| text.parse::<i64>().ok()),
        "max": row.max_value.as_deref().and_then(|text| text.parse::<i64>().ok()),
        // الافتراضي من القاعدة (`0069`): مسار الإعادة بيرجّع له، والشاشة بتعرضه.
        "default": row
            .default_value
            .as_deref()
            .map(|text| typed_value(text, &row.value_type))
            .unwrap_or(serde_json::Value::Null),
        "deprecated": row.deprecated == 1,
        "source": source,
        "updated_at": row.updated_at,
    })
}

const SETTING_COLUMNS: &str =
    "key, value, value_type, section, label_ar, editable_by, min_value, max_value, default_value, deprecated, updated_at";

/// قواعد الحضور (اللي ليها استثناءات لكل موقع) بمفاتيح `attendance.*`.
pub const ATTENDANCE_RULE_KEYS: [&str; 7] = [
    "attendance.grace_minutes",
    "attendance.window_open_minutes",
    "attendance.window_close_minutes",
    "attendance.late_deduction_enabled",
    "attendance.rest_days_per_month",
    "attendance.late_minute_rate_piasters",
    "attendance.late_deduction_tiers_json",
];

/// مفتاح `attendance.*` → اسم الحقل في `attendance_rules`.
pub fn rules_field(key: &str) -> Option<&'static str> {
    match key {
        "attendance.grace_minutes" => Some("grace_minutes"),
        "attendance.window_open_minutes" => Some("window_open_minutes"),
        "attendance.window_close_minutes" => Some("window_close_minutes"),
        "attendance.late_deduction_enabled" => Some("late_deduction_enabled"),
        "attendance.rest_days_per_month" => Some("rest_days_per_month"),
        "attendance.late_minute_rate_piasters" => Some("late_minute_rate_piasters"),
        "attendance.late_deduction_tiers_json" => Some("late_deduction_tiers_json"),
        _ => None,
    }
}

fn rules_view(rules: &Rules, field: &str) -> (serde_json::Value, &'static str) {
    match field {
        "grace_minutes" => (serde_json::json!(rules.grace_minutes), "int"),
        "window_open_minutes" => (serde_json::json!(rules.window_open_minutes), "int"),
        "window_close_minutes" => (serde_json::json!(rules.window_close_minutes), "int"),
        "late_deduction_enabled" => (serde_json::json!(rules.late_deduction_enabled == 1), "bool"),
        "rest_days_per_month" => (serde_json::json!(rules.rest_days_per_month), "int"),
        "late_minute_rate_piasters" => (serde_json::json!(rules.late_minute_rate_piasters), "int"),
        _ => (
            rules
                .late_deduction_tiers_json
                .as_deref()
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or(serde_json::Value::Null),
            "json",
        ),
    }
}

fn rules_label(field: &str) -> &'static str {
    match field {
        "grace_minutes" => "سماحية بداية الوردية (دقيقة)",
        "window_open_minutes" => "فتح نافذة البصمة قبل الوردية (دقيقة)",
        "window_close_minutes" => "قفل نافذة البصمة بعد الوردية (دقيقة)",
        "late_deduction_enabled" => "خصم التأخير مفتوح",
        "rest_days_per_month" => "أيام الراحة في الشهر",
        "late_minute_rate_piasters" => "معدل خصم دقيقة التأخير (قرش)",
        _ => "شرائح خصم التأخير",
    }
}

/// `GET /v1/settings` — كل الإعدادات الفعالة (مدير التشغيل بس).
pub async fn list_settings(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_ops_settings(req, env).await?;
    let db = db(env)?;
    let rows = bound(
        &db,
        &format!("SELECT {SETTING_COLUMNS} FROM settings ORDER BY section, key"),
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read settings"))?
    .results::<SettingRow>()
    .map_err(|_| ApiError::Internal("failed to read settings"))?;

    let mut out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| setting_view(row, "settings"))
        .collect();

    // قواعد الحضور: نفس الواجهة، ومصدرها `attendance_rules` (فيها استثناءات لكل موقع).
    let rules = load_global_rules(&db).await?;
    for key in ATTENDANCE_RULE_KEYS {
        let Some(field) = rules_field(key) else {
            continue;
        };
        let (value, value_type) = rules_view(&rules, field);
        // شرائح الخصم مش رقم، فمالهاش حدود رقمية؛ أي حقل رقمي لازم يكون له حد في القاعدة.
        let (min, max, default) = if field == "late_deduction_tiers_json" {
            (serde_json::Value::Null, serde_json::Value::Null, serde_json::Value::Null)
        } else {
            let (min, max) = crate::parts::time::rules::rule_limits(&db, field)
                .await?
                .ok_or(ApiError::Internal("rule limits are missing for this field"))?;
            let default = crate::parts::time::rules::rule_default(&db, field)
                .await?
                .ok_or(ApiError::Internal("rule default is missing for this field"))?;
            (serde_json::json!(min), serde_json::json!(max), serde_json::json!(default))
        };
        out.push(serde_json::json!({
            "key": key,
            "value": value,
            "value_type": value_type,
            "section": "attendance",
            "label_ar": rules_label(field),
            "editable_by": "ops",
            "min": min,
            "max": max,
            "default": default,
            "deprecated": false,
            "source": "attendance_rules",
            "updated_at": serde_json::Value::Null,
        }));
    }

    http::json(&serde_json::json!({ "settings": out }), 200)
}

#[derive(Deserialize)]
struct UpdateBody {
    value: serde_json::Value,
}

fn audit_statement(
    actor: &UserRow,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    old_value: String,
    new_value: String,
) -> (&'static str, Vec<wasm_bindgen::JsValue>) {
    (
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&actor.role_code),
            wasm_bindgen::JsValue::from_str(action),
            wasm_bindgen::JsValue::from_str(entity_type),
            wasm_bindgen::JsValue::from_str(entity_id),
            wasm_bindgen::JsValue::from_str(&old_value),
            wasm_bindgen::JsValue::from_str(&new_value),
        ],
    )
}

/// `PUT /v1/settings/:key` — تعديل قيمة واحدة (مدير التشغيل بس)، والتدقيق مع كل تعديل.
pub async fn update_setting(mut req: Request, env: &Env, key: &str) -> Result<Response, ApiError> {
    let actor = require_ops_settings(&req, env).await?;
    let body: UpdateBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الإعداد غير صحيحة"))?;
    let db = db(env)?;

    // قواعد الحضور: الكتابة في مكانها الأصلي `attendance_rules` بنفس فحوص الجزء ٣.
    if let Some(field) = rules_field(key) {
        return update_rule_field(&db, &actor, key, field, &body.value).await;
    }

    let row = bound(
        &db,
        &format!("SELECT {SETTING_COLUMNS} FROM settings WHERE key = ?1"),
        &[wasm_bindgen::JsValue::from_str(key)],
    )?
    .first::<SettingRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read setting"))?
    .ok_or(ApiError::NotFound)?;

    let min = row.min_value.as_deref().and_then(|text| text.parse::<i64>().ok());
    let max = row.max_value.as_deref().and_then(|text| text.parse::<i64>().ok());
    // إعداد ملغي: الصف موجود للتوافق بس مابيتحكمش في أي حاجة، فتعديله إيهام بتحكم مش موجود.
    if row.deprecated == 1 {
        return Err(ApiError::Validation(
            "الإعداد ده ملغي ومابيتحكمش في أي حاجة — مش بيتعدل",
        ));
    }
    let stored = match row.value_type.as_str() {
        "int" => {
            let number = body
                .value
                .as_i64()
                .ok_or(ApiError::Validation("القيمة لازم تكون رقم صحيح"))?;
            if let Some(low) = min {
                if number < low {
                    return Err(ApiError::Validation("القيمة أقل من الحد الأدنى"));
                }
            }
            if let Some(high) = max {
                if number > high {
                    return Err(ApiError::Validation("القيمة أكبر من الحد الأقصى"));
                }
            }
            number.to_string()
        }
        "bool" => {
            let flag = match &body.value {
                serde_json::Value::Bool(flag) => *flag,
                serde_json::Value::Number(number) => match number.as_i64() {
                    Some(0) => false,
                    Some(1) => true,
                    _ => return Err(ApiError::Validation("السويتش بيقبل ٠ أو ١ بس")),
                },
                _ => return Err(ApiError::Validation("السويتش بيقبل ٠ أو ١ بس")),
            };
            if flag {
                "1".to_string()
            } else {
                "0".to_string()
            }
        }
        "json" => body.value.to_string(),
        _ => body
            .value
            .as_str()
            .ok_or(ApiError::Validation("القيمة لازم تكون نص"))?
            .to_string(),
    };

    if stored == row.value {
        return Err(ApiError::Validation("القيمة زي ما هي — مفيش تعديل"));
    }
    let before = typed_value(&row.value, &row.value_type).to_string();
    let after = typed_value(&stored, &row.value_type).to_string();
    run_batch_n(
        &db,
        vec![
            (
                "UPDATE settings SET value = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        updated_by = ?2
                  WHERE key = ?3",
                vec![
                    wasm_bindgen::JsValue::from_str(&stored),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(key),
                ],
            ),
            audit_statement(&actor, "settings.updated", "setting", key, before.clone(), after.clone()),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "key": key,
            "value": typed_value(&stored, &row.value_type),
            "old_value": typed_value(&row.value, &row.value_type),
            "source": "settings",
        }),
        200,
    )
}

/// تعديل حقل من قواعد الحضور من نفس واجهة الإعدادات.
async fn update_rule_field(
    db: &worker::D1Database,
    actor: &UserRow,
    key: &str,
    field: &str,
    value: &serde_json::Value,
) -> Result<Response, ApiError> {
    let before = load_global_rules(db).await?;
    let mut next = before.clone();

    if field == "late_deduction_tiers_json" {
        let tiers = normalize_tiers(value)?;
        if tiers == before.late_deduction_tiers_json {
            return Err(ApiError::Validation("القيمة زي ما هي — مفيش تعديل"));
        }
        next.late_deduction_tiers_json = tiers;
    } else {
        let number = match value {
            serde_json::Value::Bool(flag) => i64::from(*flag),
            serde_json::Value::Number(number) => number
                .as_i64()
                .ok_or(ApiError::Validation("القيمة لازم تكون رقم صحيح"))?,
            _ => return Err(ApiError::Validation("القيمة لازم تكون رقم صحيح")),
        };
        let (min, max) = crate::parts::time::rules::rule_limits(db, field)
            .await?
            .ok_or(ApiError::Validation("حقل مش معروف"))?;
        if number < min || number > max {
            return Err(ApiError::Validation("القيمة بره المدى المسموح"));
        }
        if before.get(field) == Some(number) {
            return Err(ApiError::Validation("القيمة زي ما هي — مفيش تعديل"));
        }
        next.set(field, number);
    }

    let (old_json, new_json) = {
        let (old_value, _) = rules_view(&before, field);
        let (new_value, _) = rules_view(&next, field);
        (old_value.to_string(), new_value.to_string())
    };
    run_batch_n(
        db,
        vec![
            rules_update_statement(&next, actor),
            audit_statement(actor, "settings.updated", "attendance_rules", "global", old_json, new_json),
        ],
    )
    .await?;

    let (value, value_type) = rules_view(&next, field);
    http::json(
        &serde_json::json!({
            "key": key,
            "value": value,
            "value_type": value_type,
            "source": "attendance_rules",
        }),
        200,
    )
}

/// كتابة صف القواعد العامة (`attendance_rules.id='global'`) من كائن `Rules` كامل.
fn rules_update_statement(
    next: &Rules,
    actor: &UserRow,
) -> (&'static str, Vec<wasm_bindgen::JsValue>) {
    (
        "UPDATE attendance_rules SET grace_minutes = ?1, window_open_minutes = ?2,
                window_close_minutes = ?3, late_deduction_enabled = ?4, rest_days_per_month = ?5,
                late_minute_rate_piasters = ?6, late_deduction_tiers_json = ?7,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), updated_by_user_id = ?8
          WHERE id = 'global'",
        vec![
            wasm_bindgen::JsValue::from_f64(next.grace_minutes as f64),
            wasm_bindgen::JsValue::from_f64(next.window_open_minutes as f64),
            wasm_bindgen::JsValue::from_f64(next.window_close_minutes as f64),
            wasm_bindgen::JsValue::from_f64(next.late_deduction_enabled as f64),
            wasm_bindgen::JsValue::from_f64(next.rest_days_per_month as f64),
            wasm_bindgen::JsValue::from_f64(next.late_minute_rate_piasters as f64),
            match next.late_deduction_tiers_json.as_deref() {
                Some(text) => wasm_bindgen::JsValue::from_str(text),
                None => wasm_bindgen::JsValue::NULL,
            },
            wasm_bindgen::JsValue::from_str(&actor.id),
        ],
    )
}

/// تحقق من قيمة مخزّنة (الافتراضي) بنفس فحوص `PUT`: النوع والمدى.
/// أي خلل = ٥٠٠ (بيانات القاعدة غلط)، ومفيش أي كتابة ولا صف تدقيق.
fn check_stored_setting(
    value: &str,
    value_type: &str,
    min: Option<i64>,
    max: Option<i64>,
) -> Result<(), ApiError> {
    match value_type {
        "int" => {
            let number = value
                .parse::<i64>()
                .map_err(|_| ApiError::Internal("setting default is not a number"))?;
            if let Some(low) = min {
                if number < low {
                    return Err(ApiError::Internal("setting default is below its minimum"));
                }
            }
            if let Some(high) = max {
                if number > high {
                    return Err(ApiError::Internal("setting default is above its maximum"));
                }
            }
        }
        "bool" => {
            if !matches!(value, "0" | "1" | "true" | "false") {
                return Err(ApiError::Internal("setting default is not a valid bool"));
            }
        }
        "json" => {
            serde_json::from_str::<serde_json::Value>(value)
                .map_err(|_| ApiError::Internal("setting default is not valid json"))?;
        }
        _ => {}
    }
    Ok(())
}

// ============ إعادة التعيين للقيمة الافتراضية (الجزء ٩) ============
//
// الافتراضي بيتقرا من القاعدة (`settings.default_value` و`rule_limits.default_value`،
// ترحيل `0069`)، مش من الكود: نفس قاعدة الكتالوج ٧. افتراضي غير مسجّل = ٥٠٠.

/// `POST /v1/settings/:key/reset` — إرجاع إعداد لقيمته الافتراضية (مدير التشغيل بس).
pub async fn reset_setting(req: &Request, env: &Env, key: &str) -> Result<Response, ApiError> {
    let actor = require_ops_settings(req, env).await?;
    let db = db(env)?;

    // قواعد الحضور: الافتراضي في `rule_limits`، والكتابة في `attendance_rules`.
    if let Some(field) = rules_field(key) {
        return reset_rule_field(&db, &actor, key, field).await;
    }

    let row = bound(
        &db,
        &format!("SELECT {SETTING_COLUMNS} FROM settings WHERE key = ?1"),
        &[wasm_bindgen::JsValue::from_str(key)],
    )?
    .first::<SettingRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read setting"))?
    .ok_or(ApiError::NotFound)?;

    if row.deprecated == 1 {
        return Err(ApiError::Validation(
            "الإعداد ده ملغي ومابيتحكمش في أي حاجة — مش بيتعاد تعيينه",
        ));
    }
    let default = row
        .default_value
        .as_deref()
        .ok_or(ApiError::Internal("setting has no recorded default"))?;
    // الافتراضي بيتحقق بنفس فحوص `PUT` (النوع والمدى) قبل أي كتابة: افتراضي تالف = ٥٠٠
    // ومفيش صف تدقيق ولا قيمة بتتغيّر — عشان ما يتسجلش «إعادة» لقيمة مش صالحة.
    let min = row.min_value.as_deref().and_then(|text| text.parse::<i64>().ok());
    let max = row.max_value.as_deref().and_then(|text| text.parse::<i64>().ok());
    check_stored_setting(default, &row.value_type, min, max)?;
    if row.value == default {
        return Err(ApiError::Validation(
            "الإعداد على قيمته الافتراضية — مفيش تعديل",
        ));
    }

    let before = typed_value(&row.value, &row.value_type).to_string();
    let after = typed_value(default, &row.value_type).to_string();
    run_batch_n(
        &db,
        vec![
            (
                "UPDATE settings SET value = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        updated_by = ?2
                  WHERE key = ?3",
                vec![
                    wasm_bindgen::JsValue::from_str(default),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(key),
                ],
            ),
            audit_statement(&actor, "settings.reset", "setting", key, before, after),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "key": key,
            "value": typed_value(default, &row.value_type),
            "old_value": typed_value(&row.value, &row.value_type),
            "default": typed_value(default, &row.value_type),
            "source": "settings",
            "reset": true,
        }),
        200,
    )
}

/// إعادة حقل من قواعد الحضور لافتراضيها المسجّل في `rule_limits`.
async fn reset_rule_field(
    db: &worker::D1Database,
    actor: &UserRow,
    key: &str,
    field: &str,
) -> Result<Response, ApiError> {
    let before = load_global_rules(db).await?;
    let mut next = before.clone();

    if field == "late_deduction_tiers_json" {
        // افتراضي الشرائح NULL (مفيش شرائح)، والقيمة دي مش رقم فمالهاش صف في `rule_limits`.
        if before.late_deduction_tiers_json.is_none() {
            return Err(ApiError::Validation(
                "الإعداد على قيمته الافتراضية — مفيش تعديل",
            ));
        }
        next.late_deduction_tiers_json = None;
    } else {
        let (min, max) = crate::parts::time::rules::rule_limits(db, field)
            .await?
            .ok_or(ApiError::Internal("rule limits are missing for this field"))?;
        let default = crate::parts::time::rules::rule_default(db, field)
            .await?
            .ok_or(ApiError::Internal("rule default is missing for this field"))?;
        // افتراضي بره حدوده = بيانات القاعدة غلط، مش قيمة تتجاهل.
        if default < min || default > max {
            return Err(ApiError::Internal("rule default is outside its limits"));
        }
        if before.get(field) == Some(default) {
            return Err(ApiError::Validation(
                "الإعداد على قيمته الافتراضية — مفيش تعديل",
            ));
        }
        next.set(field, default);
    }

    let (old_json, new_json) = {
        let (old_value, _) = rules_view(&before, field);
        let (new_value, _) = rules_view(&next, field);
        (old_value.to_string(), new_value.to_string())
    };
    run_batch_n(
        db,
        vec![
            rules_update_statement(&next, actor),
            audit_statement(actor, "settings.reset", "attendance_rules", "global", old_json, new_json),
        ],
    )
    .await?;

    let (value, value_type) = rules_view(&next, field);
    http::json(
        &serde_json::json!({
            "key": key,
            "value": value,
            "value_type": value_type,
            "source": "attendance_rules",
            "reset": true,
        }),
        200,
    )
}

// ============ قراءة القيم من مكانها (بلا قيمة افتراضية مخبّية) ============

async fn raw_setting(env: &Env, key: &str) -> Result<(String, String), ApiError> {
    let db = db(env)?;
    let row = bound(
        &db,
        "SELECT value, value_type FROM settings WHERE key = ?1",
        &[wasm_bindgen::JsValue::from_str(key)],
    )?
    .first::<ValueRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read setting"))?
    .ok_or(ApiError::Internal("setting is missing from the database"))?;
    Ok((row.value, row.value_type))
}

#[derive(Deserialize)]
struct ValueRow {
    value: String,
    value_type: String,
}

/// رقم من الإعدادات. مش موجود أو نوعه غلط = ٥٠٠ (مفيش افتراضي في الكود).
pub async fn int_setting(env: &Env, key: &str) -> Result<i64, ApiError> {
    let (value, value_type) = raw_setting(env, key).await?;
    if value_type != "int" {
        return Err(ApiError::Internal("setting has the wrong type"));
    }
    value
        .parse::<i64>()
        .map_err(|_| ApiError::Internal("setting value is not a number"))
}

/// رقم من الإعدادات مع فحص حدوده (`min_value`/`max_value` من القاعدة).
/// مش موجود، أو نوعه غلط، أو بره حدوده = ٥٠٠: إعداد ناقص أو شاذ عطل، مش قيمة تتجاهل.
pub async fn int_setting_checked(env: &Env, key: &str) -> Result<i64, ApiError> {
    let db = db(env)?;
    let row = bound(
        &db,
        "SELECT value, value_type, min_value, max_value FROM settings WHERE key = ?1",
        &[wasm_bindgen::JsValue::from_str(key)],
    )?
    .first::<BoundedRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read setting"))?
    .ok_or(ApiError::Internal("setting is missing from the database"))?;
    if row.value_type != "int" {
        return Err(ApiError::Internal("setting has the wrong type"));
    }
    let value = row
        .value
        .parse::<i64>()
        .map_err(|_| ApiError::Internal("setting value is not a number"))?;
    // الحد لازم يكون موجود وصالح؛ حد ناقص أو مش رقم = ٥٠٠، مش «مفيش حد».
    let min = row
        .min_value
        .as_deref()
        .ok_or(ApiError::Internal("setting is missing its minimum"))?
        .parse::<i64>()
        .map_err(|_| ApiError::Internal("setting minimum is not a number"))?;
    let max = row
        .max_value
        .as_deref()
        .ok_or(ApiError::Internal("setting is missing its maximum"))?
        .parse::<i64>()
        .map_err(|_| ApiError::Internal("setting maximum is not a number"))?;
    if value < min {
        return Err(ApiError::Internal("setting value is below its minimum"));
    }
    if value > max {
        return Err(ApiError::Internal("setting value is above its maximum"));
    }
    Ok(value)
}

#[derive(Deserialize)]
struct BoundedRow {
    value: String,
    value_type: String,
    min_value: Option<String>,
    max_value: Option<String>,
}

/// سويتش من الإعدادات.
pub async fn bool_setting(env: &Env, key: &str) -> Result<bool, ApiError> {
    let (value, value_type) = raw_setting(env, key).await?;
    if value_type != "bool" {
        return Err(ApiError::Internal("setting has the wrong type"));
    }
    match value.as_str() {
        "1" | "true" => Ok(true),
        "0" | "false" => Ok(false),
        _ => Err(ApiError::Internal("setting value is not a valid bool")),
    }
}

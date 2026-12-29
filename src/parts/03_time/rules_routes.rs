//! الجزء ٣ — مسارات قواعد الوقت والاستثناءات ومجموعات المواقع.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, run_batch_n};
use super::rules::{load_global_rules, normalize_tiers, resolve_rules, RULE_FIELDS};
use super::routes::{audit, scope_site_ids};

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

fn query_param(req: &Request, name: &str) -> String {
    let Ok(url) = req.url() else {
        return String::new();
    };
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.trim().to_string())
        .unwrap_or_default()
}

#[derive(Deserialize, serde::Serialize)]
struct OverrideListRow {
    scope_type: String,
    scope_id: String,
    field: String,
    value_int: i64,
    updated_at: String,
}

/// `GET /v1/attendance-rules` — القاعدة العامة + كل الاستثناءات.
pub async fn get_rules(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(req, env, "attendance.view.all").await?;
    let db = db(env)?;
    let rules = load_global_rules(&db).await?;
    let scope = scope_site_ids(&db, &actor).await?;
    let overrides = bound(
        &db,
        "SELECT scope_type, scope_id, field, value_int, updated_at FROM rule_overrides
          ORDER BY scope_type, scope_id, field",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read overrides"))?
    .results::<OverrideListRow>()
    .map_err(|_| ApiError::Internal("failed to read overrides"))?;

    // المشرف العام بيشوف استثناءات مواقعه بس (استثناء الموقع لموقعه، واستثناء المجموعة
    // لو المجموعة فيها موقع من مواقعه). ops/gm بيشوفوا الكل.
    let visible: Vec<OverrideListRow> = match &scope {
        None => overrides,
        Some(allowed) => {
            let members = bound(
                &db,
                "SELECT group_id, site_id FROM site_group_members",
                &[],
            )?
            .all()
            .await
            .map_err(|_| ApiError::Internal("failed to read group members"))?
            .results::<GroupMemberRow>()
            .map_err(|_| ApiError::Internal("failed to read group members"))?;
            overrides
                .into_iter()
                .filter(|row| match row.scope_type.as_str() {
                    "site" => allowed.contains(&row.scope_id),
                    "group" => members
                        .iter()
                        .any(|member| member.group_id == row.scope_id && allowed.contains(&member.site_id)),
                    _ => false,
                })
                .collect()
        }
    };
    http::json(&serde_json::json!({ "rules": rules, "overrides": visible }), 200)
}

/// `PATCH /v1/attendance-rules` — مدير التشغيل بس، وكل تعديل في سجل التدقيق.
pub async fn update_rules(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "attendance.rules.edit").await?;
    let body: serde_json::Value = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات القواعد غير صحيحة"))?;
    let object = body
        .as_object()
        .ok_or(ApiError::Validation("بيانات القواعد غير صحيحة"))?;

    let db = db(env)?;
    let before = load_global_rules(&db).await?;
    let mut next = before.clone();
    let mut changed: Vec<String> = Vec::new();
    let mut old_values = serde_json::Map::new();
    let mut new_values = serde_json::Map::new();

    for field in RULE_FIELDS {
        let Some(raw) = object.get(field) else {
            continue;
        };
        let value = match raw {
            serde_json::Value::Bool(flag) => {
                if *flag {
                    1
                } else {
                    0
                }
            }
            serde_json::Value::Number(number) => number.as_i64().unwrap_or(i64::MIN),
            _ => i64::MIN,
        };
        let (min, max) = crate::parts::time::rules::rule_limits(&db, field)
            .await?
            .ok_or(ApiError::Validation("حقل مش معروف"))?;
        if value == i64::MIN || value < min || value > max {
            return Err(ApiError::Validation(
                "قيمة القاعدة بره المدى المسموح",
            ));
        }
        if next.get(field) != Some(value) {
            old_values.insert(field.to_string(), serde_json::json!(before.get(field)));
            new_values.insert(field.to_string(), serde_json::json!(value));
            next.set(field, value);
            changed.push(field.to_string());
        }
    }

    if let Some(raw) = object.get("late_deduction_tiers_json") {
        let tiers = normalize_tiers(raw)?;
        if tiers != before.late_deduction_tiers_json {
            old_values.insert(
                "late_deduction_tiers_json".to_string(),
                serde_json::json!(before.late_deduction_tiers_json),
            );
            new_values.insert(
                "late_deduction_tiers_json".to_string(),
                serde_json::json!(tiers),
            );
            next.late_deduction_tiers_json = tiers;
            changed.push("late_deduction_tiers_json".to_string());
        }
    }

    if changed.is_empty() {
        return Err(ApiError::Validation("مفيش أي قيمة اتغيرت"));
    }

    let new_value = serde_json::Value::Object(new_values).to_string();
    let old_value = serde_json::Value::Object(old_values).to_string();
    run_batch_n(
        &db,
        vec![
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
            ),
            audit(
                &actor,
                "attendance.rules_updated",
                "attendance_rules",
                "global",
                Some(old_value),
                Some(new_value),
            ),
        ],
    )
    .await?;

    http::json(&serde_json::json!({ "rules": next, "changed": changed }), 200)
}

#[derive(Deserialize)]
struct EmployeeSiteRow {
    site_id: Option<String>,
}

/// `GET /v1/attendance-rules/effective?site_id=` أو `?employee_id=`.
pub async fn effective_rules(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(req, env, "attendance.view.all").await?;
    let db = db(env)?;
    let site_param = query_param(req, "site_id");
    let employee_param = query_param(req, "employee_id");
    if site_param.is_empty() && employee_param.is_empty() {
        return Err(ApiError::Validation("لازم site_id أو employee_id"));
    }
    let scope = scope_site_ids(&db, &actor).await?;

    let site_id = if !employee_param.is_empty() {
        let employee = bound(
            &db,
            "SELECT site_id FROM employees WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(&employee_param)],
        )?
        .first::<EmployeeSiteRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read employee"))?
        .ok_or(ApiError::NotFound)?;
        match employee.site_id {
            Some(site) => {
                if let Some(allowed) = &scope {
                    if !allowed.contains(&site) {
                        return Err(ApiError::NotFound);
                    }
                }
                Some(site)
            }
            None => None,
        }
    } else {
        if let Some(allowed) = &scope {
            if !allowed.contains(&site_param) {
                return Err(ApiError::NotFound);
            }
        }
        Some(site_param.clone())
    };

    let exists = match &site_id {
        Some(site) => bound(
            &db,
            "SELECT id FROM sites WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(site)],
        )?
        .first::<super::routes::IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read site"))?
        .is_some(),
        None => true,
    };
    if !exists {
        return Err(ApiError::NotFound);
    }

    let (rules, sources) = resolve_rules(&db, site_id.as_deref()).await?;
    http::json(
        &serde_json::json!({ "site_id": site_id, "rules": rules, "sources": sources }),
        200,
    )
}

#[derive(Deserialize)]
struct ShiftWindowRow {
    start_time: String,
    duration_min: i64,
    active: i64,
}

/// `GET /v1/attendance-rules/window?shift_id=&date=&site_id=` — نافذة الوردية بتوقيت القاهرة.
pub async fn shift_window(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(req, env, "attendance.view.all").await?;
    let db = db(env)?;
    let shift_id = query_param(req, "shift_id");
    let date = query_param(req, "date");
    let site_param = query_param(req, "site_id");
    if shift_id.is_empty() || date.is_empty() {
        return Err(ApiError::Validation("لازم shift_id و date"));
    }
    let shift = bound(
        &db,
        "SELECT start_time, duration_min, active FROM shifts WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(&shift_id)],
    )?
    .first::<ShiftWindowRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read shift"))?
    .ok_or(ApiError::NotFound)?;

    let site_id = if site_param.is_empty() { None } else { Some(site_param) };
    // نطاق المشرف العام: موقع برّه نطاقه = 403 (مش بنكشف حتى وجوده).
    if let (Some(site), Some(allowed)) = (site_id.as_deref(), scope_site_ids(&db, &actor).await?) {
        if !allowed.contains(site) {
            return Err(ApiError::Forbidden("الموقع ده مش من مواقعك"));
        }
    }
    let (rules, sources) = resolve_rules(&db, site_id.as_deref()).await?;
    let start_local = format!("{date}T{}", shift.start_time);
    let (start_utc, opens_at, closes_at) = super::rules::shift_window(&start_local, &rules)?;
    let (day_start, day_end) = super::cairo::day_bounds_utc(&date)
        .ok_or(ApiError::Validation("التاريخ غلط"))?;
    let opens_local = super::cairo::parse_local(&opens_at).map(|_| ());
    let _ = opens_local;
    let opens_cairo = super::cairo::format_local(
        super::cairo::utc_to_local(super::rules::parse_utc(&opens_at).ok_or(ApiError::Internal("bad window"))?),
    );
    let closes_cairo = super::cairo::format_local(
        super::cairo::utc_to_local(super::rules::parse_utc(&closes_at).ok_or(ApiError::Internal("bad window"))?),
    );

    http::json(
        &serde_json::json!({
            "shift_id": shift_id,
            "shift_active": shift.active,
            "date": date,
            "shift_start_local": start_local,
            "shift_start_utc": start_utc,
            "duration_min": shift.duration_min,
            "opens_at": opens_at,
            "closes_at": closes_at,
            "opens_at_cairo": opens_cairo,
            "closes_at_cairo": closes_cairo,
            "day_start_utc": super::cairo::format_utc(day_start),
            "day_end_utc": super::cairo::format_utc(day_end),
            "sources": sources,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct OverrideBody {
    field: String,
    value: serde_json::Value,
}

/// `PUT /v1/attendance-rules/overrides/:scopeType/:scopeId`
pub async fn set_override(mut req: Request, env: &Env, scope_type: &str, scope_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "attendance.rules.edit").await?;
    if scope_type != "site" && scope_type != "group" {
        return Err(ApiError::Validation("النطاق لازم site أو group"));
    }
    let db = db(env)?;
    let table = if scope_type == "site" { "sites" } else { "site_groups" };
    let found = bound(
        &db,
        &format!("SELECT id FROM {table} WHERE id = ?1"),
        &[wasm_bindgen::JsValue::from_str(scope_id)],
    )?
    .first::<super::routes::IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read scope"))?;
    if found.is_none() {
        return Err(ApiError::NotFound);
    }

    let body: OverrideBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الاستثناء غير صحيحة"))?;
    let (min, max) = crate::parts::time::rules::rule_limits(&db, &body.field)
        .await?
        .ok_or(ApiError::Validation("الحقل مش من حقول القواعد"))?;
    let value = match &body.value {
        serde_json::Value::Bool(flag) => {
            if *flag {
                1
            } else {
                0
            }
        }
        serde_json::Value::Number(number) => number.as_i64().unwrap_or(i64::MIN),
        _ => i64::MIN,
    };
    if value == i64::MIN || value < min || value > max {
        return Err(ApiError::Validation("قيمة القاعدة بره المدى المسموح"));
    }

    let before = bound(
        &db,
        "SELECT value_int FROM rule_overrides WHERE scope_type = ?1 AND scope_id = ?2 AND field = ?3",
        &[
            wasm_bindgen::JsValue::from_str(scope_type),
            wasm_bindgen::JsValue::from_str(scope_id),
            wasm_bindgen::JsValue::from_str(&body.field),
        ],
    )?
    .first::<ValueRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read override"))?;

    let entity_id = format!("{scope_type}:{scope_id}:{}", body.field);
    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO rule_overrides (scope_type, scope_id, field, value_int, updated_at, updated_by_user_id)
                 VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?5)
                 ON CONFLICT(scope_type, scope_id, field) DO UPDATE SET
                   value_int = excluded.value_int, updated_at = excluded.updated_at,
                   updated_by_user_id = excluded.updated_by_user_id",
                vec![
                    wasm_bindgen::JsValue::from_str(scope_type),
                    wasm_bindgen::JsValue::from_str(scope_id),
                    wasm_bindgen::JsValue::from_str(&body.field),
                    wasm_bindgen::JsValue::from_f64(value as f64),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ),
            audit(
                &actor,
                "attendance.rule_override_set",
                "rule_overrides",
                &entity_id,
                before.map(|row| serde_json::json!({ "value_int": row.value_int }).to_string()),
                Some(serde_json::json!({ "value_int": value }).to_string()),
            ),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "scope_type": scope_type,
            "scope_id": scope_id,
            "field": body.field,
            "value_int": value,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct ValueRow {
    value_int: i64,
}

/// `DELETE /v1/attendance-rules/overrides/:scopeType/:scopeId?field=`
pub async fn clear_override(req: &Request, env: &Env, scope_type: &str, scope_id: &str) -> Result<Response, ApiError> {
    let actor = require(req, env, "attendance.rules.edit").await?;
    if scope_type != "site" && scope_type != "group" {
        return Err(ApiError::Validation("النطاق لازم site أو group"));
    }
    let field = query_param(req, "field");
    if crate::parts::time::rules::rule_limits(&db(env)?, &field).await?.is_none() {
        return Err(ApiError::Validation("لازم field من حقول القواعد"));
    }
    let db = db(env)?;
    let before = bound(
        &db,
        "SELECT value_int FROM rule_overrides WHERE scope_type = ?1 AND scope_id = ?2 AND field = ?3",
        &[
            wasm_bindgen::JsValue::from_str(scope_type),
            wasm_bindgen::JsValue::from_str(scope_id),
            wasm_bindgen::JsValue::from_str(&field),
        ],
    )?
    .first::<ValueRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read override"))?
    .ok_or(ApiError::NotFound)?;

    let entity_id = format!("{scope_type}:{scope_id}:{field}");
    run_batch_n(
        &db,
        vec![
            (
                "DELETE FROM rule_overrides WHERE scope_type = ?1 AND scope_id = ?2 AND field = ?3",
                vec![
                    wasm_bindgen::JsValue::from_str(scope_type),
                    wasm_bindgen::JsValue::from_str(scope_id),
                    wasm_bindgen::JsValue::from_str(&field),
                ],
            ),
            audit(
                &actor,
                "attendance.rule_override_cleared",
                "rule_overrides",
                &entity_id,
                Some(serde_json::json!({ "value_int": before.value_int }).to_string()),
                None,
            ),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "scope_type": scope_type,
            "scope_id": scope_id,
            "field": field,
            "cleared": true,
        }),
        200,
    )
}

#[derive(Deserialize, serde::Serialize)]
struct GroupListRow {
    id: String,
    name_ar: String,
    created_at: String,
}

#[derive(Deserialize)]
struct GroupMemberRow {
    group_id: String,
    site_id: String,
}

/// `GET /v1/site-groups` — المجموعات بمواقعها (بعد نطاق المشرف).
pub async fn list_site_groups(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(req, env, "attendance.view.all").await?;
    let db = db(env)?;
    let scope = scope_site_ids(&db, &actor).await?;
    let groups = bound(
        &db,
        "SELECT id, name_ar, created_at FROM site_groups ORDER BY name_ar",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read site groups"))?
    .results::<GroupListRow>()
    .map_err(|_| ApiError::Internal("failed to read site groups"))?;
    let members = bound(
        &db,
        "SELECT group_id, site_id FROM site_group_members",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read group members"))?
    .results::<GroupMemberRow>()
    .map_err(|_| ApiError::Internal("failed to read group members"))?;

    let mut rows = Vec::new();
    for group in groups {
        let sites: Vec<String> = members
            .iter()
            .filter(|row| row.group_id == group.id)
            .filter(|row| match &scope {
                Some(allowed) => allowed.contains(&row.site_id),
                None => true,
            })
            .map(|row| row.site_id.clone())
            .collect();
        rows.push(serde_json::json!({
            "id": group.id,
            "name_ar": group.name_ar,
            "created_at": group.created_at,
            "sites": sites,
        }));
    }
    http::json(&serde_json::json!({ "groups": rows }), 200)
}

#[derive(Deserialize)]
struct CreateGroupBody {
    name_ar: String,
}

/// `POST /v1/site-groups`
pub async fn create_site_group(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "attendance.rules.edit").await?;
    let body: CreateGroupBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات المجموعة غير صحيحة"))?;
    let name = body.name_ar.trim().to_string();
    if !(2..=60).contains(&name.chars().count()) {
        return Err(ApiError::Validation("اسم المجموعة لازم يكون بين ٢ و٦٠ حرف"));
    }
    let db = db(env)?;
    let taken = bound(
        &db,
        "SELECT id FROM site_groups WHERE name_ar = ?1",
        &[wasm_bindgen::JsValue::from_str(&name)],
    )?
    .first::<super::routes::IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check group name"))?;
    if taken.is_some() {
        return Err(ApiError::Conflict("فيه مجموعة بنفس الاسم"));
    }

    let id = crate::parts::security::session::uuid_like()?;
    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO site_groups (id, name_ar, created_by_user_id) VALUES (?1, ?2, ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&id),
                    wasm_bindgen::JsValue::from_str(&name),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ),
            audit(
                &actor,
                "attendance.site_group_created",
                "site_groups",
                &id,
                None,
                Some(serde_json::json!({ "name_ar": name }).to_string()),
            ),
        ],
    )
    .await?;

    http::json(&serde_json::json!({ "id": id, "name_ar": name }), 201)
}

#[derive(Deserialize)]
struct GroupSitesBody {
    site_ids: Vec<String>,
}

/// `PUT /v1/site-groups/:id/sites` — الموقع في مجموعة واحدة بس.
pub async fn set_group_sites(mut req: Request, env: &Env, group_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "attendance.rules.edit").await?;
    let db = db(env)?;
    let group = bound(
        &db,
        "SELECT id FROM site_groups WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(group_id)],
    )?
    .first::<super::routes::IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site group"))?;
    if group.is_none() {
        return Err(ApiError::NotFound);
    }

    let body: GroupSitesBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("لازم تبعت site_ids"))?;
    let unique: std::collections::HashSet<&String> = body.site_ids.iter().collect();
    if unique.len() != body.site_ids.len() {
        return Err(ApiError::Validation("فيه موقع مكرر في الطلب"));
    }
    for site in &body.site_ids {
        let found = bound(
            &db,
            "SELECT id FROM sites WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(site)],
        )?
        .first::<super::routes::IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read site"))?;
        if found.is_none() {
            return Err(ApiError::NotFound);
        }
    }

    // موقع في مجموعة واحدة: أي موقع تابع لمجموعة تانية = 409.
    #[derive(Deserialize)]
    struct GroupOfRow {
        group_id: String,
    }
    for site in &body.site_ids {
        let other = bound(
            &db,
            "SELECT group_id FROM site_group_members WHERE site_id = ?1 AND group_id <> ?2",
            &[
                wasm_bindgen::JsValue::from_str(site),
                wasm_bindgen::JsValue::from_str(group_id),
            ],
        )?
        .first::<GroupOfRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read group membership"))?;
        if other.is_some() {
            return Err(ApiError::Conflict("فيه موقع تابع لمجموعة تانية — شيله منها الأول"));
        }
    }

    let mut statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
    statements.push((
        "DELETE FROM site_group_members WHERE group_id = ?1",
        vec![wasm_bindgen::JsValue::from_str(group_id)],
    ));
    for site in &body.site_ids {
        statements.push((
            "INSERT INTO site_group_members (group_id, site_id) VALUES (?1, ?2)",
            vec![
                wasm_bindgen::JsValue::from_str(group_id),
                wasm_bindgen::JsValue::from_str(site),
            ],
        ));
    }
    statements.push(audit(
        &actor,
        "attendance.site_group_sites_set",
        "site_groups",
        group_id,
        None,
        Some(serde_json::json!({ "site_ids": body.site_ids }).to_string()),
    ));
    // لو القيد الفريد رفض (طلبين متزامنين على نفس الموقع) بنرجّع 409 مش 500.
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("فيه موقع تابع لمجموعة تانية — شيله منها الأول"))?;

    http::json(
        &serde_json::json!({ "group_id": group_id, "site_ids": body.site_ids }),
        200,
    )
}

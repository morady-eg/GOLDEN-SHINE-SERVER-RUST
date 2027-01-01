//! الجزء ٣ — المواقع والورديات.
//!
//! القواعد الملزمة (`docs/reference/rules.md`):
//! - الموقع بيتقفل وما بيتمسحش، وموظفينه بيبقوا «بدون موقع» في نفس الحركة.
//! - الربط بالـID، فتغيير الاسم ما بيكسرش أي سجل.
//! - الموقع له ورديتين كحد أقصى، والأولى أساسية.
//! - المشرف العام مربوط بموقع واحد لكل موقع، ولازم وظيفته تسمح (`can_supervise`).
//! - كل تعديل بيتسجل في `audit_log` بالقديم والجديد.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use worker::*;

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, run_batch_n, UserRow};

const MIN_RADIUS_M: i64 = 50;
const MAX_RADIUS_M: i64 = 1000;
const MAX_SITE_SHIFTS: usize = 2;
/// أقصى مسافة بين نقطتي الموقع (قاعدة ٢٨ ديسمبر).
const MAX_POINT_GAP_M: f64 = 500.0;

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// مواقع المشرف العام: `None` = مفيش تقييد. `gs` بيشوف مواقعه بس.
pub(super) async fn scope_site_ids(db: &worker::D1Database, actor: &UserRow) -> Result<Option<HashSet<String>>, ApiError> {
    if actor.role_code != "gs" {
        return Ok(None);
    }
    let Some(employee_id) = actor.employee_id.as_deref() else {
        return Ok(Some(HashSet::new()));
    };
    // بند ٥٦: الإشراف بيتسحب فورًا لو الموظف مش نشط أو وظيفته ما بقتش تسمح بالإشراف
    // (`job_title_flags.can_supervise`)، حتى لو صف الإشراف لسه في `site_supervisors`.
    #[derive(Deserialize)]
    struct EligibilityRow {
        status: String,
        can_supervise: i64,
    }
    let eligibility = bound(
        db,
        "SELECT e.status AS status,
                COALESCE((SELECT f.can_supervise FROM job_title_flags f WHERE f.job_id = e.job_id), 0)
                  AS can_supervise
           FROM employees e WHERE e.id = ?1",
        &[wasm_bindgen::JsValue::from_str(employee_id)],
    )?
    .first::<EligibilityRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read supervisor eligibility"))?;
    match eligibility {
        Some(row) if row.status == "active" && row.can_supervise == 1 => {}
        _ => return Ok(Some(HashSet::new())),
    }
    let rows = bound(
        db,
        "SELECT site_id FROM site_supervisors WHERE employee_id = ?1",
        &[wasm_bindgen::JsValue::from_str(employee_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read supervisor sites"))?
    .results::<SiteIdRow>()
    .map_err(|_| ApiError::Internal("failed to read supervisor sites"))?;
    Ok(Some(rows.into_iter().map(|row| row.site_id).collect()))
}

#[derive(Deserialize)]
struct SiteIdRow {
    site_id: String,
}

#[derive(Deserialize, Serialize)]
pub(super) struct SiteRow {
    id: String,
    name_ar: String,
    lat: f64,
    lng: f64,
    second_lat: Option<f64>,
    second_lng: Option<f64>,
    radius_m: i64,
    status: String,
    closed_at: Option<String>,
    closed_reason: Option<String>,
}

#[derive(Deserialize)]
struct SiteCountRow {
    site_id: String,
    c: i64,
}

#[derive(Deserialize, Serialize)]
struct ShiftRow {
    id: String,
    name_ar: String,
    start_time: String,
    duration_min: i64,
    active: i64,
}

#[derive(Deserialize, Serialize)]
struct SiteShiftRow {
    id: String,
    name_ar: String,
    start_time: String,
    duration_min: i64,
    is_primary: i64,
}

#[derive(Deserialize, Serialize)]
struct EmployeeBrief {
    id: String,
    code: String,
    name_ar: String,
    status: String,
}

#[derive(Deserialize, Serialize)]
struct SupervisorRow {
    id: String,
    code: String,
    name_ar: String,
}

#[derive(Deserialize)]
pub(super) struct IdRow {
    id: String,
}

#[derive(Deserialize)]
struct CountRow {
    c: i64,
}

#[derive(Deserialize)]
struct StatusRow {
    status: String,
}

#[derive(Deserialize)]
struct ShiftIdRow {
    shift_id: String,
    n: i64,
}

/// سطر تدقيق جاهز للـbatch. `old`/`new` نصوص JSON أو NULL.
pub(super) fn audit(
    actor: &UserRow,
    action: &'static str,
    entity_type: &'static str,
    entity_id: &str,
    old: Option<String>,
    new: Option<String>,
) -> (&'static str, Vec<wasm_bindgen::JsValue>) {
    let old_value = match old {
        Some(text) => wasm_bindgen::JsValue::from_str(&text),
        None => wasm_bindgen::JsValue::NULL,
    };
    let new_value = match new {
        Some(text) => wasm_bindgen::JsValue::from_str(&text),
        None => wasm_bindgen::JsValue::NULL,
    };
    (
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&actor.role_code),
            wasm_bindgen::JsValue::from_str(action),
            wasm_bindgen::JsValue::from_str(entity_type),
            wasm_bindgen::JsValue::from_str(entity_id),
            old_value,
            new_value,
        ],
    )
}

fn opt_float(value: &Option<f64>) -> wasm_bindgen::JsValue {
    match value {
        Some(number) => wasm_bindgen::JsValue::from_f64(*number),
        None => wasm_bindgen::JsValue::NULL,
    }
}

/// المسافة بين نقطتين بالأمتار (هافرساين).
fn distance_m(first: (f64, f64), second: (f64, f64)) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let (lat1, lng1) = (first.0.to_radians(), first.1.to_radians());
    let (lat2, lng2) = (second.0.to_radians(), second.1.to_radians());
    let dlat = lat2 - lat1;
    let dlng = lng2 - lng1;
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlng / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().asin()
}

fn check_second_point(
    second_lat: Option<f64>,
    second_lng: Option<f64>,
    lat: f64,
    lng: f64,
) -> Result<(), ApiError> {
    if second_lat.is_some() != second_lng.is_some() {
        return Err(ApiError::Validation(
            "النقطة التانية محتاجة خط عرض وخط طول مع بعض",
        ));
    }
    if let (Some(second_lat), Some(second_lng)) = (second_lat, second_lng) {
        if !(-90.0..=90.0).contains(&second_lat) || !(-180.0..=180.0).contains(&second_lng) {
            return Err(ApiError::Validation("إحداثيات النقطة التانية غلط"));
        }
        if distance_m((lat, lng), (second_lat, second_lng)) > MAX_POINT_GAP_M {
            return Err(ApiError::Validation(
                "النقطتين أبعد من ٥٠٠ متر — قسّ النطاق على نقطة واحدة",
            ));
        }
    }
    Ok(())
}

fn status_filter(req: &Request) -> String {
    let Ok(url) = req.url() else {
        return String::new();
    };
    url.query_pairs()
        .find(|(key, _)| key == "status")
        .map(|(_, value)| value.to_string())
        .unwrap_or_default()
}

/// `GET /v1/sites` — القائمة بعدد الموظفين النشطين، وبفلتر `status`، ونطاق المشرف.
pub async fn list_sites(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(req, env, "sites.view").await?;
    let db = db(env)?;
    let scope = scope_site_ids(&db, &actor).await?;
    if matches!(&scope, Some(set) if set.is_empty()) {
        return http::json(&serde_json::json!({ "sites": [] }), 200);
    }

    let rows = bound(
        &db,
        "SELECT id, name_ar, lat, lng, second_lat, second_lng, radius_m, status, closed_at, closed_reason
           FROM sites ORDER BY name_ar",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read sites"))?
    .results::<SiteRow>()
    .map_err(|_| ApiError::Internal("failed to read sites"))?;

    let counts = bound(
        &db,
        "SELECT site_id, count(*) AS c FROM employees WHERE status = 'active' AND site_id IS NOT NULL GROUP BY site_id",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to count employees"))?
    .results::<SiteCountRow>()
    .map_err(|_| ApiError::Internal("failed to count employees"))?;
    let by_site: HashMap<String, i64> = counts.into_iter().map(|row| (row.site_id, row.c)).collect();

    let wanted = status_filter(req);
    let mut sites = Vec::new();
    for row in rows {
        if let Some(set) = &scope {
            if !set.contains(&row.id) {
                continue;
            }
        }
        if !wanted.is_empty() && row.status != wanted {
            continue;
        }
        let active = by_site.get(&row.id).copied().unwrap_or(0);
        sites.push(serde_json::json!({
            "id": row.id,
            "name_ar": row.name_ar,
            "lat": row.lat,
            "lng": row.lng,
            "second_lat": row.second_lat,
            "second_lng": row.second_lng,
            "radius_m": row.radius_m,
            "status": row.status,
            "closed_at": row.closed_at,
            "closed_reason": row.closed_reason,
            "active_employees": active,
        }));
    }
    http::json(&serde_json::json!({ "sites": sites }), 200)
}

/// `GET /v1/sites/:id` — الموقع بوردياته وموظفينه ومشرفه.
pub async fn get_site(req: &Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(req, env, "sites.view").await?;
    let db = db(env)?;
    if let Some(set) = scope_site_ids(&db, &actor).await? {
        if !set.contains(id) {
            return Err(ApiError::NotFound);
        }
    }

    let site = bound(
        &db,
        "SELECT id, name_ar, lat, lng, second_lat, second_lng, radius_m, status, closed_at, closed_reason
           FROM sites WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<SiteRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site"))?
    .ok_or(ApiError::NotFound)?;

    let shifts = bound(
        &db,
        "SELECT sh.id, sh.name_ar, sh.start_time, sh.duration_min, ss.is_primary
           FROM site_shifts ss JOIN shifts sh ON sh.id = ss.shift_id
          WHERE ss.site_id = ?1
          ORDER BY ss.is_primary DESC, sh.start_time",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read site shifts"))?
    .results::<SiteShiftRow>()
    .map_err(|_| ApiError::Internal("failed to read site shifts"))?;

    let employees = bound(
        &db,
        "SELECT id, code, name_ar, status FROM employees WHERE site_id = ?1 ORDER BY name_ar",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read site employees"))?
    .results::<EmployeeBrief>()
    .map_err(|_| ApiError::Internal("failed to read site employees"))?;

    let supervisor = bound(
        &db,
        "SELECT e.id, e.code, e.name_ar FROM site_supervisors ss JOIN employees e ON e.id = ss.employee_id
          WHERE ss.site_id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<SupervisorRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site supervisor"))?;

    http::json(
        &serde_json::json!({
            "id": site.id,
            "name_ar": site.name_ar,
            "lat": site.lat,
            "lng": site.lng,
            "second_lat": site.second_lat,
            "second_lng": site.second_lng,
            "radius_m": site.radius_m,
            "status": site.status,
            "closed_at": site.closed_at,
            "closed_reason": site.closed_reason,
            "shifts": shifts,
            "employees": employees,
            "supervisor": supervisor,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct CreateSiteBody {
    name_ar: String,
    lat: f64,
    lng: f64,
    radius_m: Option<i64>,
    second_lat: Option<f64>,
    second_lng: Option<f64>,
}

/// `POST /v1/sites`
pub async fn create_site(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "sites.edit").await?;
    let body: CreateSiteBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الموقع غير صحيحة"))?;
    let name = body.name_ar.trim().to_string();
    if !(2..=80).contains(&name.chars().count()) {
        return Err(ApiError::Validation("اسم الموقع لازم يكون بين ٢ و٨٠ حرف"));
    }
    if !(-90.0..=90.0).contains(&body.lat) {
        return Err(ApiError::Validation("خط العرض غلط"));
    }
    if !(-180.0..=180.0).contains(&body.lng) {
        return Err(ApiError::Validation("خط الطول غلط"));
    }
    let radius = body.radius_m.unwrap_or(150);
    if !(MIN_RADIUS_M..=MAX_RADIUS_M).contains(&radius) {
        return Err(ApiError::Validation("نطاق الموقع لازم يكون بين ٥٠ و١٠٠٠ متر"));
    }
    check_second_point(body.second_lat, body.second_lng, body.lat, body.lng)?;

    let db = db(env)?;
    let taken = bound(
        &db,
        "SELECT id FROM sites WHERE name_ar = ?1",
        &[wasm_bindgen::JsValue::from_str(&name)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check site name"))?;
    if taken.is_some() {
        return Err(ApiError::Conflict("فيه موقع بنفس الاسم"));
    }

    let id = crate::parts::security::session::uuid_like()?;
    let audit_new = serde_json::json!({
        "name_ar": name,
        "lat": body.lat,
        "lng": body.lng,
        "radius_m": radius,
        "has_second_point": body.second_lat.is_some(),
    })
    .to_string();
    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO sites (id, name_ar, lat, lng, second_lat, second_lng, radius_m, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active')",
                vec![
                    wasm_bindgen::JsValue::from_str(&id),
                    wasm_bindgen::JsValue::from_str(&name),
                    wasm_bindgen::JsValue::from_f64(body.lat),
                    wasm_bindgen::JsValue::from_f64(body.lng),
                    opt_float(&body.second_lat),
                    opt_float(&body.second_lng),
                    wasm_bindgen::JsValue::from_f64(radius as f64),
                ],
            ),
            audit(&actor, "site.created", "sites", &id, None, Some(audit_new)),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "id": id,
            "name_ar": name,
            "lat": body.lat,
            "lng": body.lng,
            "second_lat": body.second_lat,
            "second_lng": body.second_lng,
            "radius_m": radius,
            "status": "active",
        }),
        201,
    )
}

#[derive(Deserialize)]
struct UpdateSiteBody {
    name_ar: Option<String>,
    lat: Option<f64>,
    lng: Option<f64>,
    radius_m: Option<i64>,
    second_lat: Option<Option<f64>>,
    second_lng: Option<Option<f64>>,
}

/// `PATCH /v1/sites/:id` — الموقع المقفول ما بيتعدلش.
pub async fn update_site(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "sites.edit").await?;
    let db = db(env)?;
    let current = bound(
        &db,
        "SELECT id, name_ar, lat, lng, second_lat, second_lng, radius_m, status, closed_at, closed_reason
           FROM sites WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<SiteRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site"))?
    .ok_or(ApiError::NotFound)?;
    if current.status == "closed" {
        return Err(ApiError::Conflict("الموقع مقفول — مش بيتعدل"));
    }

    let body: UpdateSiteBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الموقع غير صحيحة"))?;
    let name = match body.name_ar {
        Some(text) => text.trim().to_string(),
        None => current.name_ar.clone(),
    };
    if !(2..=80).contains(&name.chars().count()) {
        return Err(ApiError::Validation("اسم الموقع لازم يكون بين ٢ و٨٠ حرف"));
    }
    let lat = body.lat.unwrap_or(current.lat);
    let lng = body.lng.unwrap_or(current.lng);
    if !(-90.0..=90.0).contains(&lat) {
        return Err(ApiError::Validation("خط العرض غلط"));
    }
    if !(-180.0..=180.0).contains(&lng) {
        return Err(ApiError::Validation("خط الطول غلط"));
    }
    let radius = body.radius_m.unwrap_or(current.radius_m);
    if !(MIN_RADIUS_M..=MAX_RADIUS_M).contains(&radius) {
        return Err(ApiError::Validation("نطاق الموقع لازم يكون بين ٥٠ و١٠٠٠ متر"));
    }
    let second_lat = body.second_lat.unwrap_or(current.second_lat);
    let second_lng = body.second_lng.unwrap_or(current.second_lng);
    check_second_point(second_lat, second_lng, lat, lng)?;

    let clash = bound(
        &db,
        "SELECT id FROM sites WHERE name_ar = ?1 AND id <> ?2",
        &[
            wasm_bindgen::JsValue::from_str(&name),
            wasm_bindgen::JsValue::from_str(id),
        ],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check site name"))?;
    if clash.is_some() {
        return Err(ApiError::Conflict("فيه موقع بنفس الاسم"));
    }

    let old = serde_json::json!({
        "name_ar": current.name_ar,
        "lat": current.lat,
        "lng": current.lng,
        "radius_m": current.radius_m,
    })
    .to_string();
    let new = serde_json::json!({
        "name_ar": name,
        "lat": lat,
        "lng": lng,
        "radius_m": radius,
    })
    .to_string();
    run_batch_n(
        &db,
        vec![
            (
                "UPDATE sites SET name_ar = ?1, lat = ?2, lng = ?3, second_lat = ?4, second_lng = ?5,
                        radius_m = ?6, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?7",
                vec![
                    wasm_bindgen::JsValue::from_str(&name),
                    wasm_bindgen::JsValue::from_f64(lat),
                    wasm_bindgen::JsValue::from_f64(lng),
                    opt_float(&second_lat),
                    opt_float(&second_lng),
                    wasm_bindgen::JsValue::from_f64(radius as f64),
                    wasm_bindgen::JsValue::from_str(id),
                ],
            ),
            audit(&actor, "site.updated", "sites", id, Some(old), Some(new)),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "id": id,
            "name_ar": name,
            "lat": lat,
            "lng": lng,
            "second_lat": second_lat,
            "second_lng": second_lng,
            "radius_m": radius,
            "status": current.status,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct CloseSiteBody {
    reason: Option<String>,
}

/// `POST /v1/sites/:id/close` — قفل مش حذف: الموظفين بيبقوا بدون موقع والمشرف بيتشال.
pub async fn close_site(mut req: Request, env: &Env, cfg: &Config, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "sites.close").await?;
    let db = db(env)?;
    let current = bound(
        &db,
        "SELECT status FROM sites WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site"))?
    .ok_or(ApiError::NotFound)?;
    if current.status == "closed" {
        return Err(ApiError::Conflict("الموقع مقفول بالفعل"));
    }

    let body: CloseSiteBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("سبب القفل مطلوب"))?;
    let reason = body.reason.unwrap_or_default().trim().to_string();
    if reason.is_empty() || reason.chars().count() > 200 {
        return Err(ApiError::Validation("سبب القفل مطلوب (٢٠٠ حرف كحد أقصى)"));
    }

    let moved = bound(
        &db,
        "SELECT count(*) AS c FROM employees WHERE site_id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to count site employees"))?
    .map(|row| row.c)
    .unwrap_or(0);

    let audit_new = serde_json::json!({
        "status": "closed",
        "reason": reason,
        "employees_without_site": moved,
    })
    .to_string();
    // انتقال واحد ذرّي: جملة القفل بشرط الحالة + علامة عملية فريدة، وكل جملة تانية
    // (حذف المشرف، تصفير مواقع الموظفين، التدقيق) مشروطة بنفس العلامة.
    // الطلب اللي ما ملكش الانتقال: الحارس بيفشل المعاملة كلها → ٤٠٩ ومفيش أي أثر.
    let op_id = crate::parts::security::session::uuid_like()?;
    let result = run_batch_n(
        &db,
        vec![
            (
                "UPDATE sites SET status = 'closed', closed_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        closed_reason = ?1, close_op_id = ?3, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?2 AND status = 'active'",
                vec![
                    wasm_bindgen::JsValue::from_str(&reason),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            // حارس: الانتقال ما حصلش في الطلب ده → المعاملة كلها ترجع.
            (
                "INSERT INTO guard_abort (marker)
                 SELECT 'state_changed' WHERE NOT EXISTS (SELECT 1 FROM sites WHERE id = ?1 AND close_op_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "DELETE FROM site_supervisors
                  WHERE site_id = ?1
                    AND EXISTS (SELECT 1 FROM sites WHERE id = ?1 AND close_op_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "UPDATE employees SET site_id = NULL, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE site_id = ?1
                    AND EXISTS (SELECT 1 FROM sites WHERE id = ?1 AND close_op_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            if crate::parts::security::routes::fault(&req, cfg, "site_close_tx")? {
                // عطل محقون: الجملة دي بتفشل، فالقفل نفسه بيرجع — مفيش موقع مقفول نصّ قفل.
                ("INSERT INTO audit_log (actor_user_id) VALUES (NULL)", Vec::new())
            } else {
                audit(
                    &actor,
                    "site.closed",
                    "sites",
                    id,
                    Some(serde_json::json!({ "status": current.status }).to_string()),
                    Some(audit_new),
                )
            },
        ],
    )
    .await;
    if result.is_err() {
        // المعاملة رجعت كلها. لو الموقع لسه مفتوح → فشل حقيقي (٥٠٠) ومفيش أثر.
        // لو بقى مقفول بعلامة غير علامتنا → طلب تاني ملك الانتقال (٤٠٩).
        #[derive(Deserialize)]
        struct CloseState {
            status: String,
            close_op_id: Option<String>,
        }
        let state = bound(
            &db,
            "SELECT status, close_op_id FROM sites WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(id)],
        )?
        .first::<CloseState>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read site"))?
        .ok_or(ApiError::NotFound)?;
        if state.status == "active" {
            worker::console_error!("site close rolled back for {id}");
            return Err(ApiError::Internal("failed to close site"));
        }
        let _ = state.close_op_id;
        return Err(ApiError::Conflict("الموقع مقفول بالفعل"));
    }

    http::json(
        &serde_json::json!({
            "site_id": id,
            "status": "closed",
            "employees_without_site": moved,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct SiteShiftsBody {
    shift_ids: Vec<String>,
}

/// `PUT /v1/sites/:id/shifts` — بحد أقصى ورديتين، والأولى أساسية.
pub async fn set_site_shifts(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "sites.edit").await?;
    let db = db(env)?;
    let site = bound(
        &db,
        "SELECT status FROM sites WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site"))?
    .ok_or(ApiError::NotFound)?;
    if site.status == "closed" {
        return Err(ApiError::Conflict("الموقع مقفول — مش بيتعدل"));
    }

    let body: SiteShiftsBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("لازم تبعت shift_ids بالترتيب (الأولى أساسية)"))?;
    if body.shift_ids.is_empty() {
        return Err(ApiError::Validation("الموقع لازم يكون له وردية واحدة على الأقل"));
    }
    if body.shift_ids.len() > MAX_SITE_SHIFTS {
        return Err(ApiError::Validation("الموقع بيتحمل ورديتين كحد أقصى"));
    }
    let unique: HashSet<&String> = body.shift_ids.iter().collect();
    if unique.len() != body.shift_ids.len() {
        return Err(ApiError::Validation("فيه وردية مكررة"));
    }
    for shift_id in &body.shift_ids {
        let exists = bound(
            &db,
            "SELECT id FROM shifts WHERE id = ?1 AND active = 1",
            &[wasm_bindgen::JsValue::from_str(shift_id)],
        )?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read shift"))?;
        if exists.is_none() {
            return Err(ApiError::Validation("فيه وردية مش موجودة أو مقفولة"));
        }
    }

    let used = bound(
        &db,
        "SELECT shift_id, count(*) AS n FROM employees WHERE site_id = ?1 GROUP BY shift_id",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to count employees on shifts"))?
    .results::<ShiftIdRow>()
    .map_err(|_| ApiError::Internal("failed to count employees on shifts"))?;
    let blocking: Vec<&ShiftIdRow> = used
        .iter()
        .filter(|row| !row.shift_id.is_empty() && !unique.contains(&row.shift_id))
        .collect();
    if !blocking.is_empty() {
        return Err(ApiError::Conflict(
            "فيه موظفين على ورديات هتتشال من الموقع — انقلهم الأول",
        ));
    }

    let mut statements: Vec<(&'static str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
    statements.push((
        "DELETE FROM site_shifts WHERE site_id = ?1",
        vec![wasm_bindgen::JsValue::from_str(id)],
    ));
    for (index, shift_id) in body.shift_ids.iter().enumerate() {
        statements.push((
            "INSERT INTO site_shifts (site_id, shift_id, is_primary) VALUES (?1, ?2, ?3)",
            vec![
                wasm_bindgen::JsValue::from_str(id),
                wasm_bindgen::JsValue::from_str(shift_id),
                wasm_bindgen::JsValue::from_f64(if index == 0 { 1.0 } else { 0.0 }),
            ],
        ));
    }
    let audit_new = serde_json::json!({
        "shift_ids": body.shift_ids,
        "primary_shift_id": body.shift_ids.first(),
    })
    .to_string();
    statements.push(audit(&actor, "site.shifts_set", "sites", id, None, Some(audit_new)));
    run_batch_n(&db, statements).await?;

    http::json(
        &serde_json::json!({
            "site_id": id,
            "shift_ids": body.shift_ids,
            "primary_shift_id": body.shift_ids.first(),
        }),
        200,
    )
}

#[derive(Deserialize)]
struct SiteSupervisorBody {
    employee_id: Option<String>,
}

/// `PUT /v1/sites/:id/supervisor` — مشرف واحد لكل موقع، ووظيفته لازم تسمح.
pub async fn set_site_supervisor(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "sites.edit").await?;
    let db = db(env)?;
    let site = bound(
        &db,
        "SELECT status FROM sites WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read site"))?
    .ok_or(ApiError::NotFound)?;
    if site.status != "active" {
        return Err(ApiError::Conflict("الموقع مقفول — مش ينفع تربط عليه مشرف"));
    }

    let body: SiteSupervisorBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("لازم تبعت employee_id (أو null عشان تشيل المشرف)"))?;
    let employee_id = body.employee_id.unwrap_or_default();
    let employee_id = employee_id.trim().to_string();

    if employee_id.is_empty() {
        run_batch_n(
            &db,
            vec![
                (
                    "DELETE FROM site_supervisors WHERE site_id = ?1",
                    vec![wasm_bindgen::JsValue::from_str(id)],
                ),
                audit(
                    &actor,
                    "site.supervisor_cleared",
                    "sites",
                    id,
                    None,
                    Some("null".to_string()),
                ),
            ],
        )
        .await?;
        return http::json(&serde_json::json!({ "site_id": id, "supervisor": null }), 200);
    }

    #[derive(Deserialize)]
    struct SupervisorCheck {
        id: String,
        name_ar: String,
        status: String,
        can_supervise: Option<i64>,
    }
    let found = bound(
        &db,
        "SELECT e.id, e.name_ar, e.status, f.can_supervise FROM employees e
           LEFT JOIN job_title_flags f ON f.job_id = e.job_id WHERE e.id = ?1",
        &[wasm_bindgen::JsValue::from_str(&employee_id)],
    )?
    .first::<SupervisorCheck>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .ok_or(ApiError::NotFound)?;
    if found.can_supervise != Some(1) {
        return Err(ApiError::Validation(
            "الموظف ده وظيفته مش «مشرف عام» — ما ينفعش يبقى مشرف",
        ));
    }
    if found.status != "active" {
        return Err(ApiError::Conflict("الموظف ده مش على رأس العمل"));
    }

    let audit_new = serde_json::json!({ "supervisor_employee_id": employee_id }).to_string();
    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO site_supervisors (site_id, employee_id, assigned_by_user_id, assigned_at)
                 VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                 ON CONFLICT(site_id) DO UPDATE SET employee_id = excluded.employee_id,
                   assigned_by_user_id = excluded.assigned_by_user_id, assigned_at = excluded.assigned_at",
                vec![
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                ],
            ),
            audit(&actor, "site.supervisor_set", "sites", id, None, Some(audit_new)),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "site_id": id,
            "supervisor": { "id": found.id, "name_ar": found.name_ar },
        }),
        200,
    )
}

/// `GET /v1/shifts`
pub async fn list_shifts(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require(req, env, "shifts.view").await?;
    let db = db(env)?;
    let shifts = bound(
        &db,
        "SELECT id, name_ar, start_time, duration_min, active FROM shifts ORDER BY start_time, name_ar",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read shifts"))?
    .results::<ShiftRow>()
    .map_err(|_| ApiError::Internal("failed to read shifts"))?;
    http::json(&serde_json::json!({ "shifts": shifts }), 200)
}

#[derive(Deserialize)]
struct ShiftBody {
    name_ar: String,
    start_time: String,
    duration_min: i64,
}

fn valid_start_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    let hours: u32 = text[0..2].parse().unwrap_or(99);
    let minutes: u32 = text[3..5].parse().unwrap_or(99);
    text[0..2].chars().all(|c| c.is_ascii_digit())
        && text[3..5].chars().all(|c| c.is_ascii_digit())
        && hours <= 23
        && minutes <= 59
}

/// `POST /v1/shifts`
pub async fn create_shift(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "shifts.edit").await?;
    let body: ShiftBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الوردية غير صحيحة"))?;
    let name = body.name_ar.trim().to_string();
    if !(2..=60).contains(&name.chars().count()) {
        return Err(ApiError::Validation("اسم الوردية لازم يكون بين ٢ و٦٠ حرف"));
    }
    if !valid_start_time(&body.start_time) {
        return Err(ApiError::Validation("وقت البداية لازم HH:MM"));
    }
    if !(60..=1440).contains(&body.duration_min) {
        return Err(ApiError::Validation("مدة الوردية لازم تكون بين ٦٠ و١٤٤٠ دقيقة"));
    }

    let db = db(env)?;
    let taken = bound(
        &db,
        "SELECT id FROM shifts WHERE name_ar = ?1",
        &[wasm_bindgen::JsValue::from_str(&name)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check shift name"))?;
    if taken.is_some() {
        return Err(ApiError::Conflict("فيه وردية بنفس الاسم"));
    }

    let id = crate::parts::security::session::uuid_like()?;
    let audit_new = serde_json::json!({
        "name_ar": name,
        "start_time": body.start_time,
        "duration_min": body.duration_min,
    })
    .to_string();
    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO shifts (id, name_ar, start_time, duration_min) VALUES (?1, ?2, ?3, ?4)",
                vec![
                    wasm_bindgen::JsValue::from_str(&id),
                    wasm_bindgen::JsValue::from_str(&name),
                    wasm_bindgen::JsValue::from_str(&body.start_time),
                    wasm_bindgen::JsValue::from_f64(body.duration_min as f64),
                ],
            ),
            audit(&actor, "shift.created", "shifts", &id, None, Some(audit_new)),
        ],
    )
    .await?;

    http::json(
        &serde_json::json!({
            "id": id,
            "name_ar": name,
            "start_time": body.start_time,
            "duration_min": body.duration_min,
            "active": 1,
        }),
        201,
    )
}

#[derive(Deserialize)]
struct UpdateShiftBody {
    name_ar: Option<String>,
    start_time: Option<String>,
    duration_min: Option<i64>,
    active: Option<bool>,
}

/// `PATCH /v1/shifts/:id`
pub async fn update_shift(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "shifts.edit").await?;
    let db = db(env)?;
    let current = bound(
        &db,
        "SELECT id, name_ar, start_time, duration_min, active FROM shifts WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<ShiftRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read shift"))?
    .ok_or(ApiError::NotFound)?;

    let body: UpdateShiftBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الوردية غير صحيحة"))?;
    let name = match body.name_ar {
        Some(text) => text.trim().to_string(),
        None => current.name_ar.clone(),
    };
    if !(2..=60).contains(&name.chars().count()) {
        return Err(ApiError::Validation("اسم الوردية لازم يكون بين ٢ و٦٠ حرف"));
    }
    let start_time = body.start_time.unwrap_or(current.start_time.clone());
    if !valid_start_time(&start_time) {
        return Err(ApiError::Validation("وقت البداية لازم HH:MM"));
    }
    let duration = body.duration_min.unwrap_or(current.duration_min);
    if !(60..=1440).contains(&duration) {
        return Err(ApiError::Validation("مدة الوردية لازم تكون بين ٦٠ و١٤٤٠ دقيقة"));
    }
    let active = match body.active {
        Some(value) => {
            if value {
                1
            } else {
                0
            }
        }
        None => current.active,
    };
    // قفل الوردية: الشرط جوه جملة الـUPDATE نفسها (ذرّي)، ومش بنقفلها وفيه موظفين نشطين عليها.
    let locking = current.active == 1 && active == 0;

    let clash = bound(
        &db,
        "SELECT id FROM shifts WHERE name_ar = ?1 AND id <> ?2",
        &[
            wasm_bindgen::JsValue::from_str(&name),
            wasm_bindgen::JsValue::from_str(id),
        ],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check shift name"))?;
    if clash.is_some() {
        return Err(ApiError::Conflict("فيه وردية بنفس الاسم"));
    }

    let old = serde_json::json!({
        "name_ar": current.name_ar,
        "start_time": current.start_time,
        "duration_min": current.duration_min,
        "active": current.active,
    })
    .to_string();
    let new = serde_json::json!({
        "name_ar": name,
        "start_time": start_time,
        "duration_min": duration,
        "active": active,
    })
    .to_string();
    let result = run_batch_n(
        &db,
        vec![
            (
                "UPDATE shifts SET name_ar = ?1, start_time = ?2, duration_min = ?3, active = ?4,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?5
                    AND (?4 = 1 OR NOT EXISTS (
                          SELECT 1 FROM employees WHERE shift_id = ?5 AND status = 'active'))",
                vec![
                    wasm_bindgen::JsValue::from_str(&name),
                    wasm_bindgen::JsValue::from_str(&start_time),
                    wasm_bindgen::JsValue::from_f64(duration as f64),
                    wasm_bindgen::JsValue::from_f64(active as f64),
                    wasm_bindgen::JsValue::from_str(id),
                ],
            ),
            // حارس: طلبنا القفل (active = 0) وفيه موظفين نشطين → المعاملة كلها ترجع.
            (
                "INSERT INTO guard_abort (marker)
                 SELECT 'state_changed' WHERE ?1 = 0
                   AND EXISTS (SELECT 1 FROM employees WHERE shift_id = ?2 AND status = 'active')",
                vec![
                    wasm_bindgen::JsValue::from_f64(active as f64),
                    wasm_bindgen::JsValue::from_str(id),
                ],
            ),
            audit(&actor, "shift.updated", "shifts", id, Some(old), Some(new)),
        ],
    )
    .await;
    if result.is_err() {
        if locking {
            let busy = bound(
                &db,
                "SELECT count(*) AS c FROM employees WHERE shift_id = ?1 AND status = 'active'",
                &[wasm_bindgen::JsValue::from_str(id)],
            )?
            .first::<CountRow>(None)
            .await
            .map_err(|_| ApiError::Internal("failed to count employees on shift"))?
            .map(|row| row.c)
            .unwrap_or(0);
            worker::console_log!("shift {id} still has {busy} active employees");
            return Err(ApiError::Conflict(
                "فيه موظفين نشطين على الوردية دي — انقلهم قبل ما تقفلها",
            ));
        }
        return Err(ApiError::Internal("failed to update shift"));
    }

    http::json(
        &serde_json::json!({
            "id": id,
            "name_ar": name,
            "start_time": start_time,
            "duration_min": duration,
            "active": active,
        }),
        200,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn الوقت_الصحيح_بس() {
        assert!(valid_start_time("08:00"));
        assert!(valid_start_time("23:59"));
        assert!(!valid_start_time("24:00"));
        assert!(!valid_start_time("8:00"));
        assert!(!valid_start_time("08:60"));
        assert!(!valid_start_time("0800"));
    }

    #[test]
    fn المسافة_بين_نقطتين() {
        // نفس النقطة = صفر.
        assert!(distance_m((31.2, 29.9), (31.2, 29.9)) < 0.001);
        // ٠.٠٠٤٥ درجة عرض ≈ ٥٠٠ متر.
        let gap = distance_m((31.2, 29.9), (31.2045, 29.9));
        assert!(gap > 490.0 && gap < 510.0, "gap = {gap}");
    }

    #[test]
    fn النقطة_التانية_لازم_مع_بعضها() {
        assert!(check_second_point(Some(31.2), None, 31.1, 29.9).is_err());
        assert!(check_second_point(None, Some(29.9), 31.1, 29.9).is_err());
        assert!(check_second_point(None, None, 31.1, 29.9).is_ok());
        assert!(check_second_point(Some(31.1), Some(29.9), 31.1, 29.9).is_ok());
        // أبعد من ٥٠٠ متر.
        assert!(check_second_point(Some(31.2), Some(29.9), 31.1, 29.9).is_err());
    }
}

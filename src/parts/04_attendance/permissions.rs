//! الجزء ٤ — بند ١: مفاتيح الصلاحيات.
//!
//! القواعد من `docs/reference/permissions.md` + مواصفة الأدوار:
//! - مدير التشغيل (ops) بس اللي يشوف كتالوج المفاتيح ويعدّل أي صلاحية — دور أو شخص.
//! - المشرف العام بيشتغل على الافتراضي بتاع دوره؛ أي مفتاح زيادة قرار ops.
//! - مفاتيح أقسام المرتبات والاعتمادات والأمان لـops بس (`is_sensitive` / `min_rank`).
//! - كل تعديل بيتسجل في `audit_log` (مين، امتى، إيه).
//!
//! كل الفحوص جوه نفس المعاملة اللي بتنفّذ التعديل، ومفيش مسار تاني بيقدر يعدّل.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, run_batch_n};

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// مدير التشغيل بس. أي دور تاني = 403 حتى لو معاه `permissions.edit`.
async fn require_ops(req: &Request, env: &Env) -> Result<crate::parts::security::routes::UserRow, ApiError> {
    let actor = require(req, env, "permissions.edit").await?;
    if actor.role_code != "ops" {
        return Err(ApiError::Forbidden("صلاحيات الأدوار والتعديل عليها لمدير التشغيل بس"));
    }
    Ok(actor)
}

#[derive(Deserialize, serde::Serialize)]
struct CatalogRow {
    key: String,
    section: String,
    label_ar: String,
    is_sensitive: i64,
    min_rank: i64,
}

/// `GET /v1/permissions` — كتالوج المفاتيح بأقسامها (ops بس).
pub async fn list_permissions(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_ops(req, env).await?;
    let db = db(env)?;
    let rows = bound(
        &db,
        "SELECT key, section, label_ar, is_sensitive, min_rank FROM permissions ORDER BY section, key",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read permissions"))?
    .results::<CatalogRow>()
    .map_err(|_| ApiError::Internal("failed to read permissions"))?;

    let mut sections: Vec<(String, Vec<CatalogRow>)> = Vec::new();
    for row in rows {
        match sections.last_mut() {
            Some((section, keys)) if section == &row.section => keys.push(row),
            _ => sections.push((row.section.clone(), vec![row])),
        }
    }
    let sections: Vec<serde_json::Value> = sections
        .into_iter()
        .map(|(section, keys)| serde_json::json!({ "section": section, "keys": keys }))
        .collect();
    http::json(&serde_json::json!({ "sections": sections }), 200)
}

#[derive(Deserialize, serde::Serialize)]
struct RoleRow {
    id: String,
    code: String,
    label_ar: String,
    rank: i64,
}

#[derive(Deserialize)]
struct RolePermissionRow {
    permission_key: String,
}

/// `GET /v1/roles` — الأدوار ورتبها ومفاتيحها الافتراضية (ops بس).
pub async fn list_roles(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_ops(req, env).await?;
    let db = db(env)?;
    let roles = bound(
        &db,
        "SELECT id, code, label_ar, rank FROM roles ORDER BY rank",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read roles"))?
    .results::<RoleRow>()
    .map_err(|_| ApiError::Internal("failed to read roles"))?;

    let mut out = Vec::new();
    for role in roles {
        let keys = bound(
            &db,
            "SELECT permission_key FROM role_permissions WHERE role_id = ?1 ORDER BY permission_key",
            &[wasm_bindgen::JsValue::from_str(&role.id)],
        )?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read role permissions"))?
        .results::<RolePermissionRow>()
        .map_err(|_| ApiError::Internal("failed to read role permissions"))?;
        out.push(serde_json::json!({
            "id": role.id,
            "code": role.code,
            "label_ar": role.label_ar,
            "rank": role.rank,
            "permissions": keys.into_iter().map(|row| row.permission_key).collect::<Vec<_>>(),
        }));
    }
    http::json(&serde_json::json!({ "roles": out }), 200)
}

#[derive(Deserialize)]
struct RolePermissionsBody {
    #[serde(default)]
    grant: Vec<String>,
    #[serde(default)]
    revoke: Vec<String>,
}

/// `PUT /v1/roles/:code/permissions` — الافتراضي بتاع الدور (ops بس).
///
/// القيود: مفتاح مش موجود = 422؛ مفتاح حساس (`is_sensitive = 1`) مايتفتحش لدور غير ops = 422؛
/// الدور ops نفسه مايتقفلش عليه مفتاح (هو اللي بيدي الصلاحيات) = 422.
pub async fn set_role_permissions(mut req: Request, env: &Env, code: &str) -> Result<Response, ApiError> {
    let actor = require_ops(&req, env).await?;
    let body: RolePermissionsBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الصلاحيات غير صحيحة"))?;
    if body.grant.is_empty() && body.revoke.is_empty() {
        return Err(ApiError::Validation("مفيش أي مفتاح في الطلب"));
    }
    let db = db(env)?;
    let role = bound(
        &db,
        "SELECT id, code, label_ar, rank FROM roles WHERE code = ?1",
        &[wasm_bindgen::JsValue::from_str(code)],
    )?
    .first::<RoleRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read role"))?
    .ok_or(ApiError::NotFound)?;

    for key in body.grant.iter().chain(body.revoke.iter()) {
        let found = bound(
            &db,
            "SELECT key, section, label_ar, is_sensitive, min_rank FROM permissions WHERE key = ?1",
            &[wasm_bindgen::JsValue::from_str(key)],
        )?
        .first::<CatalogRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read permission"))?;
        let Some(permission) = found else {
            return Err(ApiError::Validation("مفتاح صلاحية مش موجود"));
        };
        // الحساس بيتفتح للرتبة اللي `min_rank` بيسمح بها أو أعلى (ops دايمًا).
        // الستة `final.*` حدها المشرف العام بعد `0052`؛ باقي الحساس بيبدأ من نائب المدير.
        if role.code != "ops" && permission.is_sensitive == 1 && role.rank < permission.min_rank {
            return Err(ApiError::Validation(
                "المفتاح ده حساس ورتبة الدور أقل من الحد المسموح",
            ));
        }
    }
    if role.code == "ops" && !body.revoke.is_empty() {
        return Err(ApiError::Validation(
            "مدير التشغيل بيملك كل الصلاحيات — مينفعش تتقفل عليه",
        ));
    }

    let mut statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
    for key in &body.grant {
        statements.push((
            "INSERT INTO role_permissions (role_id, permission_key) VALUES (?1, ?2)
             ON CONFLICT(role_id, permission_key) DO NOTHING",
            vec![
                wasm_bindgen::JsValue::from_str(&role.id),
                wasm_bindgen::JsValue::from_str(key),
            ],
        ));
    }
    for key in &body.revoke {
        statements.push((
            "DELETE FROM role_permissions WHERE role_id = ?1 AND permission_key = ?2",
            vec![
                wasm_bindgen::JsValue::from_str(&role.id),
                wasm_bindgen::JsValue::from_str(key),
            ],
        ));
    }
    statements.push((
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, ?2, 'role.permissions', 'role', ?3, ?4, ?5)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&actor.role_code),
            wasm_bindgen::JsValue::from_str(&role.code),
            wasm_bindgen::JsValue::from_str(&format!("revoke:{}", body.revoke.join(","))),
            wasm_bindgen::JsValue::from_str(&format!("grant:{}", body.grant.join(","))),
        ],
    ));
    run_batch_n(&db, statements).await?;

    http::json(
        &serde_json::json!({
            "role": role.code,
            "granted": body.grant,
            "revoked": body.revoke,
        }),
        200,
    )
}

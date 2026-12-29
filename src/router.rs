//! الموجّه: جدول مسارات رفيع. مفيش منطق هنا — بيختار المعالج وخلاص.

use worker::{Env, Method, Request, Response};

use crate::config::Config;
use crate::error::ApiError;
use crate::parts::foundation;

pub fn method_name(method: &Method) -> &'static str {
    match method {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
        Method::Head => "HEAD",
        Method::Options => "OPTIONS",
        _ => "OTHER",
    }
}

async fn hash_bench(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let expected = cfg
        .migrate_token
        .as_deref()
        .ok_or(ApiError::Forbidden("admin token is not configured"))?;
    let provided = req
        .headers()
        .get("x-migrate-token")
        .map_err(|_| ApiError::Internal("failed to read admin header"))?
        .unwrap_or_default();
    if !crate::secure::ct_eq(&provided, expected) {
        return Err(ApiError::Forbidden("bad admin token"));
    }
    let _ = env;
    let measurements = crate::parts::security::hash::run_all();
    crate::http::json(&measurements, 200)
}

async fn hash_selftest(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let pepper = match env.secret("PASSWORD_PEPPER") {
        Ok(secret) => secret.to_string(),
        Err(_) => {
            return Err(ApiError::Forbidden(
                "PASSWORD_PEPPER is not configured",
            ))
        }
    };
    if !crate::secure::ct_eq(&pepper, &pepper) {
        return Err(ApiError::Internal("unreachable"));
    }
    let _ = (req, cfg);
    let report = crate::parts::security::hash::self_test(&pepper);
    crate::http::json(&report, 200)
}

/// `/v1/employees/<id>/<action>` — (المعرّف، الفعل) لو المسار بالشكل ده.
fn employee_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/employees/")?;
    let (id, action) = rest.split_once('/')?;
    let action = match action {
        "status" => "status",
        "salary" => "salary",
        _ => return None,
    };
    Some((action, id.to_string()))
}

/// `/v1/employees/<id>` — معرّف الموظف لو المسار بالشكل ده بالظبط.
fn employee_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/employees/")?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(rest.to_string())
}

/// `/v1/users/<id>/<action>` — بيرجّع (الفعل، المعرّف) لو المسار بالشكل ده.
fn user_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/users/")?;
    let (id, action) = rest.split_once('/')?;
    let action = match action {
        "block" => "block",
        "unblock" => "unblock",
        "permissions" => "permissions",
        "reset-password" => "reset-password",
        _ => return None,
    };
    Some((action, id.to_string()))
}

/// `/v1/devices/<id>/block`
fn device_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/devices/")?;
    let (id, action) = rest.split_once('/')?;
    match action {
        "block" => Some(("block", id.to_string())),
        "approve" => Some(("approve", id.to_string())),
        _ => None,
    }
}

fn is_user_action(path: &str, action: &str) -> bool {
    matches!(user_action(path), Some((found, _)) if found == action)
}

pub async fn route(req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let path = req.path();
    let method = method_name(&req.method());

    let allowed: &[&str] = match path.as_str() {
        "/" | "/v1/health" => &["GET"],
        "/v1/admin/migrate" | "/v1/admin/db-check" | "/v1/admin/hash-bench" | "/v1/admin/hash-selftest" | "/v1/admin/crypto-bench"
        | "/v1/admin/backfill-mobile-index" | "/v1/admin/verify-mobile-index"
        | "/v1/admin/backfill-employee-pii" => &["POST"],
        "/v1/bootstrap"
        | "/v1/auth/login"
        | "/v1/auth/logout"
        | "/v1/auth/password"
        | "/v1/auth/reset"
        | "/v1/auth/reset/confirm"
        | "/v1/auth/devices"
        | "/v1/users"
        | "/v1/employees" => &["POST"],
        "/v1/me/permissions" | "/v1/me/notifications" => &["GET"],
        _ if employee_id(&path).is_some() => &["GET", "PATCH"],
        _ if employee_action(&path).is_some() => &["POST"],
        _ if is_user_action(&path, "block") || is_user_action(&path, "unblock") => &["POST"],
        _ if is_user_action(&path, "permissions") => &["PUT"],
        _ if is_user_action(&path, "reset-password") => &["POST"],
        _ if matches!(device_action(&path), Some((action, _)) if action == "block" || action == "approve") => &["POST"],
        _ => return Err(ApiError::NotFound),
    };

    if !allowed.contains(&method) {
        return Err(ApiError::MethodNotAllowed(allowed));
    }

    match path.as_str() {
        "/" => foundation::index(),
        "/v1/health" => foundation::health(cfg),
        "/v1/admin/migrate" => foundation::migrate(&req, env, cfg).await,
        "/v1/admin/db-check" => foundation::db_check::run(&req, env, cfg).await,
        "/v1/admin/hash-bench" => hash_bench(&req, env, cfg).await,
        "/v1/admin/hash-selftest" => hash_selftest(&req, env, cfg).await,
        "/v1/admin/crypto-bench" => crate::parts::security::routes::crypto_bench(req, env, cfg).await,
        "/v1/admin/backfill-mobile-index" => {
            crate::parts::security::routes::backfill_mobile_index(&req, env).await
        }
        "/v1/admin/backfill-employee-pii" => {
            crate::parts::security::routes::backfill_employee_pii(&req, env).await
        }
        "/v1/admin/verify-mobile-index" => {
            crate::parts::security::routes::verify_mobile_index(&req, env).await
        }
        "/v1/bootstrap" => crate::parts::security::routes::bootstrap(req, env, cfg).await,
        "/v1/auth/login" => crate::parts::security::routes::login(req, env, cfg).await,
        "/v1/auth/logout" => crate::parts::security::routes::logout(&req, env, cfg).await,
        "/v1/auth/password" => crate::parts::security::routes::change_password(req, env, cfg).await,
        "/v1/me/permissions" => crate::parts::security::routes::my_permissions(&req, env).await,
        "/v1/me/notifications" => crate::parts::security::routes::my_notifications(req, env).await,
        "/v1/auth/reset" => crate::parts::security::routes::reset_password(req, env, cfg).await,
        "/v1/auth/reset/confirm" => crate::parts::security::routes::reset_password_confirm(req, env, cfg).await,
        "/v1/auth/devices" => crate::parts::security::routes::register_device(req, env, cfg).await,
        "/v1/users" => crate::parts::security::routes::create_user(req, env, cfg).await,
        "/v1/employees" => crate::parts::people::routes::create_employee(req, env, cfg).await,
        _ if employee_id(&path).is_some() => {
            let id = employee_id(&path).unwrap_or_default();
            match method_name(&req.method()) {
                "GET" => crate::parts::people::routes::get_employee(&req, env, &id).await,
                "PATCH" => crate::parts::people::routes::patch_employee(req, env, &id).await,
                _ => Err(ApiError::MethodNotAllowed(&["GET", "PATCH"])),
            }
        }
        _ if employee_action(&path).is_some() => {
            let (action, id) = employee_action(&path).unwrap_or_default();
            match action {
                "status" => crate::parts::people::routes::set_employee_status(req, env, &id).await,
                "salary" => crate::parts::people::routes::set_salary(req, env, &id).await,
                _ => Err(ApiError::NotFound),
            }
        }
        _ => match user_action(&path) {
            Some(("block", id)) => crate::parts::security::routes::block_user(req, env, cfg, &id).await,
            Some(("unblock", id)) => crate::parts::security::routes::unblock_user(req, env, cfg, &id).await,
            Some(("permissions", id)) => crate::parts::security::routes::set_permission(req, env, cfg, &id).await,
            Some(("reset-password", id)) => {
                crate::parts::security::routes::admin_reset_password(req, env, cfg, &id).await
            }
            _ => match device_action(&path) {
                Some(("block", id)) => crate::parts::security::routes::block_device(req, env, cfg, &id).await,
                Some(("approve", id)) => {
                    crate::parts::security::routes::approve_device(req, env, cfg, &id).await
                }
                _ => Err(ApiError::NotFound),
            },
            _ => Err(ApiError::NotFound),
        },
        _ => Err(ApiError::NotFound),
    }
}

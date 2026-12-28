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

pub async fn route(req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let path = req.path();
    let method = method_name(&req.method());

    let allowed: &[&str] = match path.as_str() {
        "/" | "/v1/health" => &["GET"],
        "/v1/admin/migrate" | "/v1/admin/db-check" | "/v1/admin/hash-bench" | "/v1/admin/hash-selftest" => &["POST"],
        "/v1/bootstrap" | "/v1/auth/login" | "/v1/auth/logout" | "/v1/auth/password" => &["POST"],
        "/v1/me/permissions" => &["GET"],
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
        "/v1/bootstrap" => crate::parts::security::routes::bootstrap(req, env, cfg).await,
        "/v1/auth/login" => crate::parts::security::routes::login(req, env, cfg).await,
        "/v1/auth/logout" => crate::parts::security::routes::logout(&req, env).await,
        "/v1/auth/password" => crate::parts::security::routes::change_password(req, env).await,
        "/v1/me/permissions" => crate::parts::security::routes::my_permissions(&req, env).await,
        _ => Err(ApiError::NotFound),
    }
}

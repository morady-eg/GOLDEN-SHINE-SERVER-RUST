//! الجزء ٠ — الأرضية: فحص الصحة، تعريف الخدمة، وترحيلات القاعدة.

use serde::Serialize;
use worker::{Env, Request, Response};

use crate::config::Config;
use crate::db;
use crate::error::ApiError;
use crate::http;
use crate::secure;

pub mod db_check;

const SERVICE: &str = "golden-shine-payroll";

#[derive(Serialize)]
struct IndexBody {
    service: &'static str,
    docs: &'static str,
    health: &'static str,
}

#[derive(Serialize)]
struct HealthBody {
    ok: bool,
    service: &'static str,
    version: String,
    deployment_id: Option<String>,
    deployment_tag: Option<String>,
    environment: String,
    time: String,
}

#[derive(Serialize)]
struct MigrateBody {
    applied: Vec<String>,
    pending: usize,
}

pub fn index() -> Result<Response, ApiError> {
    http::json(
        &IndexBody {
            service: SERVICE,
            docs: "docs/reference/plan.md",
            health: "/v1/health",
        },
        200,
    )
}

pub fn health(cfg: &Config) -> Result<Response, ApiError> {
    http::json(
        &HealthBody {
            ok: true,
            service: SERVICE,
            version: cfg.app_version.clone(),
            // الربط `CF_VERSION_METADATA` مش مضبوط في البيئة المحلية؛ بيتقرا في جزء النشر.
            deployment_id: None,
            deployment_tag: None,
            environment: cfg.environment.clone(),
            time: iso_now(),
        },
        200,
    )
}

pub async fn migrate(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let expected = cfg
        .migrate_token
        .as_deref()
        .ok_or(ApiError::Forbidden("migrate token is not configured"))?;

    let provided = req
        .headers()
        .get("x-migrate-token")
        .map_err(|_| ApiError::Internal("failed to read migrate header"))?
        .unwrap_or_default();

    if !secure::ct_eq(&provided, expected) {
        return Err(ApiError::Forbidden("bad migrate token"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    let applied = db::apply_pending(&db).await?;
    let total = crate::migrations::MIGRATIONS.len();
    let applied_now = db::applied_versions(&db).await?.len();

    http::json(
        &MigrateBody {
            pending: total.saturating_sub(applied_now),
            applied,
        },
        200,
    )
}

fn iso_now() -> String {
    js_sys::Date::new_0()
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
}

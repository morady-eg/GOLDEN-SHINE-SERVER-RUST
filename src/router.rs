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

/// حارس توكن مسارات الإدارة: نفس `x-migrate-token` بتاع الترحيل.
/// مسار إداري من غير الحارس ده = ثغرة إنكار خدمة (كل طلب بيشغّل عمليات PBKDF2 على Worker
/// على الخطة المجانية)، وده اللي كان حاصل في `hash-selftest`.
fn require_admin_token(req: &Request, cfg: &Config) -> Result<(), ApiError> {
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
    Ok(())
}

async fn hash_bench(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    require_admin_token(req, cfg)?;
    let _ = env;
    let measurements = crate::parts::security::hash::run_all();
    crate::http::json(&measurements, 200)
}

async fn hash_selftest(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    // نفس حارس `hash-bench`: من غير توكن الإدارة مفيش أي هاش بيتعمل.
    require_admin_token(req, cfg)?;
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

/// `/v1/employees/<id>/id-cards/<side>` — (المعرّف، الوجه).
fn id_card_path(path: &str) -> Option<(String, &'static str)> {
    let rest = path.strip_prefix("/v1/employees/")?;
    let (id, tail) = rest.split_once("/id-cards/")?;
    match tail {
        "front" => Some((id.to_string(), "front")),
        "back" => Some((id.to_string(), "back")),
        _ => None,
    }
}

/// `/v1/sites/<id>/<action>` — (الفعل، المعرّف) للأفعال المعروفة بس.
fn site_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/sites/")?;
    let (id, action) = rest.split_once('/')?;
    if id.is_empty() {
        return None;
    }
    let action = match action {
        "close" => "close",
        "shifts" => "shifts",
        "supervisor" => "supervisor",
        _ => return None,
    };
    Some((action, id.to_string()))
}

/// `/v1/sites/<id>` — معرّف الموقع لو المسار بالشكل ده بالظبط.
fn site_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/sites/")?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(rest.to_string())
}

/// `/v1/attendance-rules/overrides/<scopeType>/<scopeId>`.
fn override_scope(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("/v1/attendance-rules/overrides/")?;
    let (scope_type, scope_id) = rest.split_once('/')?;
    if scope_type.is_empty() || scope_id.is_empty() || scope_id.contains('/') {
        return None;
    }
    Some((scope_type.to_string(), scope_id.to_string()))
}

/// `/v1/attendance/<id>/review/<action>`.
fn review_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/attendance/")?;
    let (id, tail) = rest.split_once("/review/")?;
    if id.is_empty() {
        return None;
    }
    let action = match tail {
        "approve" => "approve",
        "reject" => "reject",
        "edit" => "edit",
        _ => return None,
    };
    Some((action, id.to_string()))
}

/// `/v1/leaves/<id>/<action>` — اعتماد أو رفض طلب راحة.
fn leave_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/leaves/")?;
    let (id, action) = rest.split_once('/')?;
    if id.is_empty() {
        return None;
    }
    let action = match action {
        "approve" => "approve",
        "reject" => "reject",
        _ => return None,
    };
    Some((action, id.to_string()))
}

/// `/v1/leaves/<id>` — معرّف طلب الراحة.
fn leave_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/leaves/")?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(rest.to_string())
}

/// `/v1/rest-days/<id>/cancel`.
fn rest_day_cancel(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/rest-days/")?;
    let id = rest.strip_suffix("/cancel")?;
    if id.is_empty() || id.contains('/') {
        return None;
    }
    Some(id.to_string())
}


/// `/v1/expenses/<id>` — معرّف المصروف.
/// `/v1/me/notifications/<id>/read` — معرّف الإشعار.
fn notification_read(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/me/notifications/")?;
    let id = rest.strip_suffix("/read")?;
    if id.is_empty() || id.contains('/') {
        return None;
    }
    Some(id.to_string())
}

fn money_id(path: &str, prefix: &str) -> Option<String> {
    let rest = path.strip_prefix(prefix)?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(rest.to_string())
}

/// `/v1/expenses/<id>/<action>` — (الفعل، المعرّف).
fn money_action(path: &str, prefix: &str, actions: &[&'static str]) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix(prefix)?;
    let (id, action) = rest.split_once('/')?;
    if id.is_empty() {
        return None;
    }
    let found = actions.iter().find(|known| **known == action)?;
    Some((*found, id.to_string()))
}

/// `/v1/payroll/months/<month>/<action|employees/<id>>` — (الشهر، الفعل، معرّف الموظف).
fn payroll_path(path: &str) -> Option<(String, &'static str, Option<String>)> {
    let rest = path.strip_prefix("/v1/payroll/months/")?;
    let mut parts = rest.split('/');
    let month = parts.next()?;
    if month.len() != 7 {
        return None;
    }
    match parts.next() {
        Some("compute") => Some((month.to_string(), "compute", None)),
        Some("summary") => Some((month.to_string(), "summary", None)),
        Some("readiness") => Some((month.to_string(), "readiness", None)),
        Some("close") => Some((month.to_string(), "close", None)),
        Some("approve") => Some((month.to_string(), "approve", None)),
        Some("reopen") => Some((month.to_string(), "reopen", None)),
        Some("status") => Some((month.to_string(), "status", None)),
        Some("employees") => {
            let id = parts.next()?;
            if id.is_empty() || parts.next().is_some() {
                return None;
            }
            Some((month.to_string(), "payslip", Some(id.to_string())))
        }
        _ => None,
    }
}

/// `/v1/settings/<key>` — مفتاح الإعداد.
fn setting_key(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/settings/")?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(rest.to_string())
}

/// `/v1/settings/<key>/reset` — إعادة الإعداد لقيمته الافتراضية.
fn setting_reset_key(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/settings/")?;
    let key = rest.strip_suffix("/reset")?;
    if key.is_empty() || key.contains('/') {
        return None;
    }
    Some(key.to_string())
}

/// `/v1/approvals/<id>/<action>`.
fn approval_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/approvals/")?;
    let (id, action) = rest.split_once('/')?;
    if id.is_empty() {
        return None;
    }
    let action = match action {
        "approve" => "approve",
        "reject" => "reject",
        _ => return None,
    };
    Some((action, id.to_string()))
}

/// `/v1/roles/<code>/permissions`.
fn role_permissions_code(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/roles/")?;
    let code = rest.strip_suffix("/permissions")?;
    if code.is_empty() || code.contains('/') {
        return None;
    }
    Some(code.to_string())
}

/// `/v1/site-groups/<id>/sites`.
fn group_sites_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/site-groups/")?;
    let id = rest.strip_suffix("/sites")?;
    if id.is_empty() || id.contains('/') {
        return None;
    }
    Some(id.to_string())
}

/// `/v1/shifts/<id>` — معرّف الوردية.
fn shift_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/shifts/")?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(rest.to_string())
}

/// `/v1/employees/<id>/<action>` — (المعرّف، الفعل) لو المسار بالشكل ده.
fn employee_action(path: &str) -> Option<(&'static str, String)> {
    let rest = path.strip_prefix("/v1/employees/")?;
    let (id, action) = rest.split_once('/')?;
    let action = match action {
        "status" => "status",
        "salary" => "salary",
        "photo" => "photo",
        _ => return None,
    };
    Some((action, id.to_string()))
}

/// `/v1/employees/<id>` — معرّف الموظف لو المسار بالشكل ده بالظبط.
fn employee_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/v1/employees/")?;
    if rest.is_empty() || rest.contains('/') || rest == "import" {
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
        // db-check بيقبل GET كمان: ده مسار التحقق بعد النشر (قراءة فقط، بلا أي كتابة).
        "/v1/admin/db-check" => &["POST", "GET"],
        "/v1/admin/migrate" | "/v1/admin/hash-bench" | "/v1/admin/hash-selftest" | "/v1/admin/crypto-bench"
        | "/v1/admin/backfill-mobile-index" | "/v1/admin/verify-mobile-index"
        | "/v1/admin/backfill-employee-pii"
        | "/v1/admin/run-jobs"
        | "/v1/admin/tick" => &["POST"],
        "/v1/admin/error-report" => &["GET"],
        "/v1/admin/backup-run" => &["POST"],
        "/v1/admin/backup-runs" => &["GET"],
        "/v1/admin/backup-object" => &["GET"],
        "/v1/bootstrap"
        | "/v1/auth/login"
        | "/v1/auth/logout"
        | "/v1/auth/password"
        | "/v1/auth/reset"
        | "/v1/auth/reset/confirm"
        | "/v1/auth/devices"
        | "/v1/users"
        | "/v1/employees" => &["POST"],
        "/v1/me/permissions" | "/v1/me/notifications" | "/v1/me/notifications/summary"
        | "/v1/me" | "/v1/me/devices" | "/v1/me/file" | "/v1/me/photo" | "/v1/me/objections" => &["GET"],
        "/v1/me/push-tokens" => &["POST", "DELETE"],
        _ if notification_read(&path).is_some() => &["POST"],
        "/v1/employees/import" => &["POST"],
        _ if employee_id(&path).is_some() => &["GET", "PATCH", "DELETE"],
        _ if employee_action(&path).map(|(action, _)| action) == Some("photo") => &["PUT"],
        _ if employee_action(&path).is_some() => &["POST"],
        _ if id_card_path(&path).is_some() => &["PUT"],
        "/v1/job-titles" => &["POST"],
        "/v1/sites" | "/v1/shifts" | "/v1/site-groups" => &["GET", "POST"],
        "/v1/attendance-rules" => &["GET", "PATCH"],
        "/v1/attendance-rules/effective" | "/v1/attendance-rules/window" => &["GET"],
        "/v1/permissions" | "/v1/roles" | "/v1/approvals" | "/v1/settings" => &["GET"],
        "/v1/leaves" => &["GET", "POST"],
        "/v1/expenses" | "/v1/extra-shifts" | "/v1/penalties" | "/v1/bonuses" | "/v1/objections" => &["GET", "POST"],
        "/v1/penalty-catalog" => &["GET", "POST"],
        _ if money_action(&path, "/v1/expenses/", &["approve", "reject", "cancel"]).is_some() => &["POST"],
        _ if money_action(&path, "/v1/extra-shifts/", &["approve", "reject", "cancel", "price"]).is_some() => &["POST"],
        _ if money_action(&path, "/v1/penalties/", &["approve", "cancel", "cancel-request"]).is_some() => &["POST"],
        _ if money_action(&path, "/v1/bonuses/", &["cancel"]).is_some() => &["POST"],
        _ if money_action(&path, "/v1/objections/", &["decide"]).is_some() => &["POST"],
        _ if money_id(&path, "/v1/expenses/").is_some() => &["PATCH"],
        _ if money_id(&path, "/v1/penalty-catalog/").is_some() => &["PATCH"],
        _ if matches!(payroll_path(&path).map(|(_, action, _)| action),
                      Some("compute") | Some("close") | Some("approve") | Some("reopen")) => &["POST"],
        _ if payroll_path(&path).is_some() => &["GET"],
        "/v1/me/payslip" => &["GET"],
        "/v1/attendance/check-in" => &["POST"],
        "/v1/attendance/day" | "/v1/attendance/calendar" => &["GET"],
        _ if review_action(&path).is_some() => &["POST"],
        _ if leave_id(&path).is_some() => &["PATCH"],
        _ if leave_action(&path).is_some() => &["POST"],
        _ if rest_day_cancel(&path).is_some() => &["POST"],
        _ if setting_reset_key(&path).is_some() => &["POST"],
        _ if setting_key(&path).is_some() => &["PUT"],
        _ if approval_action(&path).is_some() => &["POST"],
        _ if role_permissions_code(&path).is_some() => &["PUT"],
        _ if override_scope(&path).is_some() => &["PUT", "DELETE"],
        _ if group_sites_id(&path).is_some() => &["PUT"],
        _ if site_action(&path).map(|(action, _)| action) == Some("close") => &["POST"],
        _ if site_action(&path).is_some() => &["PUT"],
        _ if site_id(&path).is_some() => &["GET", "PATCH"],
        _ if shift_id(&path).is_some() => &["PATCH"],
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
        "/v1/admin/error-report" => crate::parts::monitoring::errors::report(&req, env).await,
        "/v1/admin/backup-run" => crate::parts::monitoring::backups::run_now(&req, env, cfg).await,
        "/v1/admin/backup-runs" => crate::parts::monitoring::backups::list_runs(&req, env).await,
        "/v1/admin/backup-object" => {
            // قراءة كائن من مساحة النسخ: نفس توكن الإدارة، ومفيش أي كتابة.
            require_admin_token(&req, cfg)?;
            crate::parts::monitoring::backups::read_object(&req, env, cfg).await
        }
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
        "/v1/admin/run-jobs" => crate::parts::notifications::cron::run_now(&req, env, cfg).await,
        "/v1/admin/tick" => crate::parts::notifications::cron::tick_now(&req, env, cfg).await,
        "/v1/admin/verify-mobile-index" => {
            crate::parts::security::routes::verify_mobile_index(&req, env).await
        }
        "/v1/bootstrap" => crate::parts::security::routes::bootstrap(req, env, cfg).await,
        "/v1/auth/login" => crate::parts::security::routes::login(req, env, cfg).await,
        "/v1/auth/logout" => crate::parts::security::routes::logout(&req, env, cfg).await,
        "/v1/auth/password" => crate::parts::security::routes::change_password(req, env, cfg).await,
        "/v1/me" => crate::parts::security::me::profile(&req, env).await,
        "/v1/me/devices" => crate::parts::security::me::devices(&req, env).await,
        "/v1/me/file" => crate::parts::security::me::file(&req, env).await,
        "/v1/me/photo" => crate::parts::security::me::photo(&req, env).await,
        "/v1/me/objections" => crate::parts::money::objections::list_own(&req, env).await,
        "/v1/me/permissions" => crate::parts::security::routes::my_permissions(&req, env).await,
        "/v1/me/notifications" => crate::parts::notifications::feed::list(&req, env).await,
        "/v1/me/notifications/summary" => crate::parts::notifications::feed::summary(&req, env).await,
        "/v1/me/push-tokens" => match method {
            "POST" => crate::parts::notifications::tokens::register(req, env).await,
            _ => crate::parts::notifications::tokens::deactivate(req, env).await,
        },
        _ if notification_read(&path).is_some() => {
            let id = notification_read(&path).unwrap_or_default();
            crate::parts::notifications::feed::mark_read(&req, env, &id).await
        }
        "/v1/auth/reset" => crate::parts::security::routes::reset_password(req, env, cfg).await,
        "/v1/auth/reset/confirm" => crate::parts::security::routes::reset_password_confirm(req, env, cfg).await,
        "/v1/auth/devices" => crate::parts::security::routes::register_device(req, env, cfg).await,
        "/v1/users" => crate::parts::security::routes::create_user(req, env, cfg).await,
        "/v1/employees" => crate::parts::people::routes::create_employee(req, env, cfg).await,
        "/v1/employees/import" => crate::parts::people::routes::import_employees(req, env, cfg).await,
        _ if employee_id(&path).is_some() => {
            let id = employee_id(&path).unwrap_or_default();
            match method_name(&req.method()) {
                "GET" => crate::parts::people::routes::get_employee(&req, env, &id).await,
                "PATCH" => crate::parts::people::routes::patch_employee(req, env, &id).await,
                "DELETE" => crate::parts::people::routes::delete_employee(&req, env, &id).await,
                _ => Err(ApiError::MethodNotAllowed(&["GET", "PATCH", "DELETE"])),
            }
        }
        _ if employee_action(&path).is_some() => {
            let (action, id) = employee_action(&path).unwrap_or_default();
            match action {
                "status" => crate::parts::people::routes::set_employee_status(req, env, &id).await,
                "salary" => crate::parts::people::routes::set_salary(req, env, &id).await,
                "photo" => crate::parts::people::routes::put_photo(req, env, &id).await,
                _ => Err(ApiError::NotFound),
            }
        }
        _ if id_card_path(&path).is_some() => {
            let (id, side) = id_card_path(&path).unwrap_or_default();
            crate::parts::people::routes::put_id_card(req, env, &id, side).await
        }
        "/v1/job-titles" => crate::parts::people::routes::create_job_title(req, env).await,
        "/v1/sites" => match method {
            "GET" => crate::parts::time::routes::list_sites(&req, env).await,
            _ => crate::parts::time::routes::create_site(req, env).await,
        },
        "/v1/shifts" => match method {
            "GET" => crate::parts::time::routes::list_shifts(&req, env).await,
            _ => crate::parts::time::routes::create_shift(req, env).await,
        },
        "/v1/attendance-rules" => match method {
            "GET" => crate::parts::time::rules_routes::get_rules(&req, env).await,
            _ => crate::parts::time::rules_routes::update_rules(req, env).await,
        },
        "/v1/attendance-rules/effective" => {
            crate::parts::time::rules_routes::effective_rules(&req, env).await
        }
        "/v1/attendance-rules/window" => {
            crate::parts::time::rules_routes::shift_window(&req, env).await
        }
        "/v1/permissions" => crate::parts::attendance::permissions::list_permissions(&req, env).await,
        "/v1/roles" => crate::parts::attendance::permissions::list_roles(&req, env).await,
        "/v1/approvals" => crate::parts::attendance::approvals::list_requests(&req, env).await,
        "/v1/settings" => crate::parts::attendance::settings::list_settings(&req, env).await,
        "/v1/attendance/check-in" => crate::parts::attendance::classify::check_in(req, env).await,
        "/v1/attendance/day" => crate::parts::attendance::classify::get_day(&req, env).await,
        "/v1/attendance/calendar" => crate::parts::attendance::classify::get_calendar(&req, env).await,
        _ if review_action(&path).is_some() => {
            let (action, id) = review_action(&path).unwrap_or_default();
            crate::parts::attendance::classify::review(req, env, &id, action).await
        }
        "/v1/leaves" => match method {
            "GET" => crate::parts::attendance::leaves::list_leaves(&req, env).await,
            _ => crate::parts::attendance::leaves::create_leave(req, env).await,
        },
        "/v1/expenses" => match method {
            "GET" => crate::parts::money::expenses::list(&req, env).await,
            _ => crate::parts::money::expenses::create(req, env).await,
        },
        _ if money_action(&path, "/v1/expenses/", &["approve", "reject", "cancel"]).is_some() => {
            let (action, id) = money_action(&path, "/v1/expenses/", &["approve", "reject", "cancel"]).unwrap_or_default();
            match action {
                "approve" => crate::parts::money::expenses::approve(req, env, &id).await,
                "reject" => crate::parts::money::expenses::reject(req, env, &id).await,
                _ => crate::parts::money::expenses::cancel(req, env, &id).await,
            }
        }
        _ if money_id(&path, "/v1/expenses/").is_some() => {
            let id = money_id(&path, "/v1/expenses/").unwrap_or_default();
            crate::parts::money::expenses::edit(req, env, &id).await
        }
        "/v1/extra-shifts" => match method {
            "GET" => crate::parts::money::extra_shifts::list(&req, env).await,
            _ => crate::parts::money::extra_shifts::create(req, env).await,
        },
        _ if money_action(&path, "/v1/extra-shifts/", &["approve", "reject", "cancel", "price"]).is_some() => {
            let (action, id) = money_action(&path, "/v1/extra-shifts/", &["approve", "reject", "cancel", "price"]).unwrap_or_default();
            match action {
                "approve" => crate::parts::money::extra_shifts::approve(req, env, &id).await,
                "reject" => crate::parts::money::extra_shifts::reject(req, env, &id).await,
                "cancel" => crate::parts::money::extra_shifts::cancel(req, env, &id).await,
                _ => crate::parts::money::extra_shifts::set_price(req, env, &id).await,
            }
        }
        "/v1/penalty-catalog" => match method {
            "GET" => crate::parts::money::penalties::list_catalog(&req, env).await,
            _ => crate::parts::money::penalties::create_catalog(req, env).await,
        },
        _ if money_id(&path, "/v1/penalty-catalog/").is_some() => {
            let id = money_id(&path, "/v1/penalty-catalog/").unwrap_or_default();
            crate::parts::money::penalties::patch_catalog(req, env, &id).await
        }
        "/v1/penalties" => match method {
            "GET" => crate::parts::money::penalties::list(&req, env).await,
            _ => crate::parts::money::penalties::sign(req, env).await,
        },
        _ if money_action(&path, "/v1/penalties/", &["approve", "cancel", "cancel-request"]).is_some() => {
            let (action, id) = money_action(&path, "/v1/penalties/", &["approve", "cancel", "cancel-request"]).unwrap_or_default();
            match action {
                "approve" => crate::parts::money::penalties::approve(req, env, &id).await,
                "cancel" => crate::parts::money::penalties::cancel(req, env, &id).await,
                _ => crate::parts::money::penalties::decide_cancel_request(req, env, &id).await,
            }
        }
        "/v1/bonuses" => match method {
            "GET" => crate::parts::money::bonuses::list(&req, env).await,
            _ => crate::parts::money::bonuses::create(req, env).await,
        },
        _ if money_action(&path, "/v1/bonuses/", &["cancel"]).is_some() => {
            let (_, id) = money_action(&path, "/v1/bonuses/", &["cancel"]).unwrap_or_default();
            crate::parts::money::bonuses::cancel(req, env, &id).await
        }
        "/v1/objections" => match method {
            "GET" => crate::parts::money::objections::list(&req, env).await,
            _ => crate::parts::money::objections::create(req, env).await,
        },
        _ if money_action(&path, "/v1/objections/", &["decide"]).is_some() => {
            let (_, id) = money_action(&path, "/v1/objections/", &["decide"]).unwrap_or_default();
            crate::parts::money::objections::decide(req, env, &id).await
        }
        _ if payroll_path(&path).is_some() => {
            let (month, action, employee) = payroll_path(&path).unwrap_or_default();
            match action {
                "compute" => crate::parts::payroll::routes::compute_month(req, env, &month).await,
                "summary" => crate::parts::payroll::routes::summary(req, env, &month).await,
                "readiness" => crate::parts::payroll::routes::readiness(req, env, &month).await,
                "close" => crate::parts::payroll::routes::close_month(req, env, &month).await,
                "approve" => crate::parts::payroll::routes::approve_month(req, env, &month).await,
                "reopen" => crate::parts::payroll::routes::reopen_month(req, env, &month).await,
                "status" => crate::parts::payroll::routes::month_state(req, env, &month).await,
                _ => crate::parts::payroll::routes::employee_payslip(
                    req,
                    env,
                    &month,
                    &employee.unwrap_or_default(),
                )
                .await,
            }
        }
        "/v1/me/payslip" => crate::parts::payroll::routes::my_payslip(req, env).await,
        _ if leave_id(&path).is_some() => {
            let id = leave_id(&path).unwrap_or_default();
            crate::parts::attendance::leaves::change_leave(req, env, &id).await
        }
        _ if leave_action(&path).is_some() => {
            let (action, id) = leave_action(&path).unwrap_or_default();
            if action == "approve" {
                crate::parts::attendance::leaves::approve_leave(req, env, &id).await
            } else {
                crate::parts::attendance::leaves::reject_leave(req, env, &id).await
            }
        }
        _ if rest_day_cancel(&path).is_some() => {
            let id = rest_day_cancel(&path).unwrap_or_default();
            crate::parts::attendance::leaves::cancel_rest_day(req, env, &id).await
        }
        _ if setting_reset_key(&path).is_some() => {
            let key = setting_reset_key(&path).unwrap_or_default();
            crate::parts::attendance::settings::reset_setting(&req, env, &key).await
        }
        _ if setting_key(&path).is_some() => {
            let key = setting_key(&path).unwrap_or_default();
            crate::parts::attendance::settings::update_setting(req, env, &key).await
        }
        _ if approval_action(&path).is_some() => {
            let (action, id) = approval_action(&path).unwrap_or_default();
            if action == "approve" {
                crate::parts::attendance::approvals::approve(req, env, &id).await
            } else {
                crate::parts::attendance::approvals::reject(req, env, &id).await
            }
        }
        _ if role_permissions_code(&path).is_some() => {
            let code = role_permissions_code(&path).unwrap_or_default();
            crate::parts::attendance::permissions::set_role_permissions(req, env, &code).await
        }
        _ if override_scope(&path).is_some() => {
            let (scope_type, scope_id) = override_scope(&path).unwrap_or_default();
            match method {
                "PUT" => {
                    crate::parts::time::rules_routes::set_override(req, env, &scope_type, &scope_id).await
                }
                _ => {
                    crate::parts::time::rules_routes::clear_override(&req, env, &scope_type, &scope_id).await
                }
            }
        }
        "/v1/site-groups" => match method {
            "GET" => crate::parts::time::rules_routes::list_site_groups(&req, env).await,
            _ => crate::parts::time::rules_routes::create_site_group(req, env).await,
        },
        _ if group_sites_id(&path).is_some() => {
            let id = group_sites_id(&path).unwrap_or_default();
            crate::parts::time::rules_routes::set_group_sites(req, env, &id).await
        }
        _ if site_action(&path).map(|(action, _)| action) == Some("close") => {
            let (_, id) = site_action(&path).unwrap_or_default();
            crate::parts::time::routes::close_site(req, env, cfg, &id).await
        }
        _ if site_action(&path).map(|(action, _)| action) == Some("shifts") => {
            let (_, id) = site_action(&path).unwrap_or_default();
            crate::parts::time::routes::set_site_shifts(req, env, &id).await
        }
        _ if site_action(&path).map(|(action, _)| action) == Some("supervisor") => {
            let (_, id) = site_action(&path).unwrap_or_default();
            crate::parts::time::routes::set_site_supervisor(req, env, &id).await
        }
        _ if site_id(&path).is_some() => match method {
            "GET" => {
                let id = site_id(&path).unwrap_or_default();
                crate::parts::time::routes::get_site(&req, env, &id).await
            }
            _ => {
                let id = site_id(&path).unwrap_or_default();
                crate::parts::time::routes::update_site(req, env, &id).await
            }
        },
        _ if shift_id(&path).is_some() => {
            let id = shift_id(&path).unwrap_or_default();
            crate::parts::time::routes::update_shift(req, env, &id).await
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

//! مسارات الجزء ١: التأسيس، الدخول، الخروج، الصلاحيات، كلمة المرور.
//!
//! القواعد المطبقة: جلسة واحدة لكل حساب (تُلغى السابقة)، توكن في الهيدر فقط،
//! نفس الرد ونفس التكلفة تقريبًا لحساب مش موجود، قفل بعد ٣ محاولات، وتحديد محاولات لكل IP.

use serde::{Deserialize, Serialize};
use worker::{Env, Request, Response};

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::hash;
use crate::parts::security::session;

/// بيبني statement مربوطة، ويرجّع خطأ داخلي لو الربط فشل.
fn bound(db: &worker::D1Database, sql: &str, values: &[wasm_bindgen::JsValue]) -> Result<worker::D1PreparedStatement, ApiError> {
    db.prepare(sql)
        .bind(values)
        .map_err(|_| ApiError::Internal("failed to bind statement"))
}

/// بينفّذ statement وبيتجاهل نتيجتها (للكتابات اللي مش بتفرق معانا).
async fn run_quiet(db: &worker::D1Database, sql: &str, values: &[wasm_bindgen::JsValue]) {
    if let Ok(statement) = bound(db, sql, values) {
        let _ = statement.run().await;
    }
}

const MAX_FAILED_PER_ACCOUNT: i64 = 3;
const MAX_FAILED_PER_IP: i64 = 20;

#[derive(Deserialize)]
struct LoginBody {
    mobile: String,
    password: String,
    device_fingerprint: String,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    device_name: Option<String>,
}

#[derive(Serialize)]
struct LoginResponse {
    token: String,
    expires_at: String,
    must_change_password: bool,
    user: UserView,
    permissions: Vec<String>,
}

#[derive(Serialize)]
struct UserView {
    id: String,
    mobile: String,
    role: String,
    employee_id: Option<String>,
}

#[derive(Deserialize)]
struct BootstrapBody {
    mobile: String,
    password: String,
    #[serde(default)]
    full_name: Option<String>,
}

#[derive(Serialize)]
struct BootstrapResponse {
    user_id: String,
    mobile: String,
    role: String,
}

#[derive(Deserialize)]
struct ChangePasswordBody {
    current_password: String,
    new_password: String,
}

#[derive(Deserialize)]
struct PermissionsRow {
    role_code: String,
}

#[derive(Deserialize)]
struct UserRow {
    id: String,
    mobile: String,
    role_code: String,
    employee_id: Option<String>,
    password_hash: String,
    password_salt: String,
    password_iterations: i64,
    must_change: i64,
    status: String,
}

/// بيقرا توكن الجلسة من الهيدر فقط.
pub fn bearer(req: &Request) -> Option<String> {
    let header = req.headers().get("authorization").ok().flatten()?;
    let trimmed = header.trim();
    let token = trimmed.strip_prefix("Bearer ").or_else(|| trimmed.strip_prefix("bearer "))?;
    Some(token.trim().to_string())
}

async fn settings_int(env: &Env, key: &str, fallback: i64) -> i64 {
    let db = match env.d1("DB") {
        Ok(db) => db,
        Err(_) => return fallback,
    };
    let statement = match bound(&db, "SELECT value FROM settings WHERE key = ?1", &[wasm_bindgen::JsValue::from_str(key)]) {
        Ok(statement) => statement,
        Err(_) => return fallback,
    };
    match statement.first::<SettingRow>(None).await {
        Ok(Some(row)) => row.value.parse::<i64>().unwrap_or(fallback),
        _ => fallback,
    }
}

#[derive(Deserialize)]
struct SettingRow {
    value: String,
}

async fn permissions_for(env: &Env, user_id: &str) -> Vec<String> {
    let db = match env.d1("DB") {
        Ok(db) => db,
        Err(_) => return Vec::new(),
    };
    let query = "SELECT permission_key AS key FROM role_permissions
                 WHERE role_id = (SELECT role_id FROM users WHERE id = ?1)
                   AND permission_key NOT IN (
                     SELECT permission_key FROM user_permissions WHERE user_id = ?1 AND effect = 'revoke'
                   )
                 UNION
                 SELECT permission_key AS key FROM user_permissions
                 WHERE user_id = ?1 AND effect = 'grant'
                 ORDER BY key";
    match bound(&db, query, &[wasm_bindgen::JsValue::from_str(user_id)]) {
        Ok(statement) => match statement.all().await {
            Ok(rows) => rows
                .results::<KeyRow>()
                .map(|rows| rows.into_iter().map(|row| row.key).collect())
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    }
}

#[derive(Deserialize)]
struct KeyRow {
    key: String,
}

/// `POST /v1/bootstrap` — تأسيس أول مدير تشغيل. مقفول لو التوكن مش مضبوط أو فيه مستخدمين.
pub async fn bootstrap(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let expected = cfg
        .bootstrap_token
        .as_deref()
        .ok_or(ApiError::Forbidden("bootstrap is disabled"))?;
    let provided = req
        .headers()
        .get("x-bootstrap-token")
        .map_err(|_| ApiError::Internal("failed to read bootstrap header"))?
        .unwrap_or_default();
    if !crate::secure::ct_eq(&provided, expected) {
        return Err(ApiError::Forbidden("bad bootstrap token"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    let existing = db
        .prepare("SELECT count(*) AS c FROM users")
        .first::<CountRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to count users"))?
        .map(|row| row.c)
        .unwrap_or(0);
    if existing > 0 {
        return Err(ApiError::Conflict("النظام متأسس بالفعل"));
    }

    let body: BootstrapBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات التأسيس غير صحيحة"))?;
    let min_length = settings_int(env, "security.password_min_length", 12).await;
    if (body.password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور قصيرة"));
    }

    let pepper = pepper(env)?;
    let stored = hash::hash_password(&pepper, &body.password, hash::ITERATIONS);
    let user_id = session::uuid_like();

    bound(
        &db,
        "INSERT INTO users (id, mobile, role_id, employee_id, password_hash, password_salt,
                            password_algo, password_iterations, must_change, status)
         VALUES (?1, ?2, 'role-ops', NULL, ?3, ?4, 'pbkdf2-sha256', ?5, 0, 'active')",
        &[
            wasm_bindgen::JsValue::from_str(&user_id),
            wasm_bindgen::JsValue::from_str(&body.mobile),
            wasm_bindgen::JsValue::from_str(&stored.hash_hex),
            wasm_bindgen::JsValue::from_str(&stored.salt_hex),
            wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to create the first user"))?;

    let _ = body.full_name;
    http::json(
        &BootstrapResponse {
            user_id,
            mobile: body.mobile,
            role: "ops".to_string(),
        },
        201,
    )
}

fn pepper(env: &Env) -> Result<String, ApiError> {
    env.secret("PASSWORD_PEPPER")
        .map(|secret| secret.to_string())
        .map_err(|_| ApiError::Internal("PASSWORD_PEPPER is not configured"))
}

/// `POST /v1/auth/login`
pub async fn login(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let body: LoginBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الدخول غير صحيحة"))?;

    let ip = req
        .headers()
        .get("cf-connecting-ip")
        .ok()
        .flatten()
        .unwrap_or_default();

    // تحديد المحاولات: لكل حساب ولكل IP
    let failed_account = count_failures(&db, "mobile", &body.mobile).await;
    let failed_ip = count_failures(&db, "ip", &ip).await;
    if failed_account >= MAX_FAILED_PER_ACCOUNT || failed_ip >= MAX_FAILED_PER_IP {
        record_attempt(&db, &body.mobile, None, &ip, false, "rate_limited").await;
        return Err(ApiError::TooManyRequests);
    }

    let user = bound(
        &db,
        "SELECT u.id, u.mobile, r.code AS role_code, u.employee_id, u.password_hash,
                u.password_salt, u.password_iterations, u.must_change, u.status
         FROM users u JOIN roles r ON r.id = u.role_id
         WHERE u.mobile = ?1",
        &[wasm_bindgen::JsValue::from_str(&body.mobile)],
    )?
    .first::<UserRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read user"))?;

    let pepper = pepper(env)?;
    let dummy_salt = "00000000000000000000000000000000";

    let (valid, user) = match user {
        Some(user) => {
            let valid = hash::verify_password(
                &pepper,
                &body.password,
                &user.password_salt,
                &user.password_hash,
                user.password_iterations.max(1000) as u32,
            );
            (valid, Some(user))
        }
        None => {
            // نفس التكلفة تقريبًا لحساب مش موجود
            let _ = hash::verify_password(&pepper, &body.password, dummy_salt, dummy_salt, hash::ITERATIONS);
            (false, None)
        }
    };

    if !valid {
        record_attempt(&db, &body.mobile, user.as_ref().map(|u| u.id.as_str()), &ip, false, "bad_credentials").await;
        return Err(ApiError::Unauthorized);
    }

    let user = match user {
        Some(user) => user,
        None => return Err(ApiError::Unauthorized),
    };
    if user.status != "active" {
        record_attempt(&db, &body.mobile, Some(&user.id), &ip, false, "blocked").await;
        return Err(ApiError::Forbidden("الحساب موقوف"));
    }

    // جهاز واحد وجلسة واحدة: تسجيل الجهاز وإلغاء الجلسات القديمة
    let device_id = session::uuid_like();
    run_quiet(
        &db,
        "INSERT INTO devices (id, user_id, fingerprint, name, platform)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(user_id, fingerprint) DO UPDATE SET last_seen_at = ?6",
        &[
            wasm_bindgen::JsValue::from_str(&device_id),
            wasm_bindgen::JsValue::from_str(&user.id),
            wasm_bindgen::JsValue::from_str(&body.device_fingerprint),
            wasm_bindgen::JsValue::from_str(body.device_name.as_deref().unwrap_or("")),
            wasm_bindgen::JsValue::from_str(body.platform.as_deref().unwrap_or("android")),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
        ],
    )
    .await;

    session::revoke_all(&db, &user.id, "new_login")
        .await
        .map_err(|_| ApiError::Internal("failed to revoke previous sessions"))?;

    let ttl_hours = settings_int(env, "security.session_ttl_hours", 12).await;
    let token = session::random_token();
    let expires_at = session::iso_after_hours(ttl_hours);
    let session_id = session::uuid_like();

    bound(
        &db,
        "INSERT INTO sessions (id, user_id, token_hash, device_id, expires_at, ip, user_agent)
         VALUES (?1, ?2, ?3, NULL, ?4, ?5, NULL)",
        &[
            wasm_bindgen::JsValue::from_str(&session_id),
            wasm_bindgen::JsValue::from_str(&user.id),
            wasm_bindgen::JsValue::from_str(&session::sha256_hex(&token)),
            wasm_bindgen::JsValue::from_str(&expires_at),
            wasm_bindgen::JsValue::from_str(&ip),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to create session"))?;

    run_quiet(
        &db,
        "UPDATE users SET last_login_at = ?1 WHERE id = ?2",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(&user.id),
        ],
    )
    .await;

    record_attempt(&db, &body.mobile, Some(&user.id), &ip, true, "ok").await;
    let permissions = permissions_for(env, &user.id).await;
    let _ = cfg;

    http::json(
        &LoginResponse {
            token,
            expires_at,
            must_change_password: user.must_change == 1,
            user: UserView {
                id: user.id,
                mobile: user.mobile,
                role: user.role_code,
                employee_id: user.employee_id,
            },
            permissions,
        },
        200,
    )
}

async fn count_failures(db: &worker::D1Database, column: &str, value: &str) -> i64 {
    let query = format!(
        "SELECT count(*) AS c FROM login_attempts
         WHERE {column} = ?1 AND success = 0 AND at >= ?2"
    );
    let since = session::iso_after_hours(-1);
    match bound(
        &db,
        &query,
        &[
            wasm_bindgen::JsValue::from_str(value),
            wasm_bindgen::JsValue::from_str(&since),
        ],
    ) {
        Ok(statement) => statement
            .first::<CountRow>(None)
            .await
            .ok()
            .flatten()
            .map(|row| row.c)
            .unwrap_or(0),
        Err(_) => 0,
    }
}

async fn record_attempt(
    db: &worker::D1Database,
    mobile: &str,
    user_id: Option<&str>,
    ip: &str,
    success: bool,
    reason: &str,
) {
    run_quiet(
        db,
        "INSERT INTO login_attempts (mobile, user_id, ip, success, reason)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        &[
            wasm_bindgen::JsValue::from_str(mobile),
            wasm_bindgen::JsValue::from_str(user_id.unwrap_or("")),
            wasm_bindgen::JsValue::from_str(ip),
            wasm_bindgen::JsValue::from_f64(if success { 1.0 } else { 0.0 }),
            wasm_bindgen::JsValue::from_str(reason),
        ],
    )
    .await;
}

#[derive(Deserialize)]
struct CountRow {
    c: i64,
}

/// بيدوّر على الجلسة من التوكن، ويرجّع المستخدم لو الجلسة سارية.
pub async fn current_user(env: &Env, token: &str) -> Result<Option<UserRow>, ApiError> {
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let row = bound(
        &db,
        "SELECT u.id, u.mobile, r.code AS role_code, u.employee_id, u.password_hash,
                u.password_salt, u.password_iterations, u.must_change, u.status
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         JOIN roles r ON r.id = u.role_id
         WHERE s.token_hash = ?1 AND s.revoked_at IS NULL AND s.expires_at > ?2",
        &[
            wasm_bindgen::JsValue::from_str(&session::sha256_hex(token)),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
        ],
    )?
    .first::<UserRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read session"))?;
    Ok(row)
}

/// `POST /v1/auth/logout`
pub async fn logout(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    bound(
        &db,
        "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'logout' WHERE token_hash = ?2",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(&session::sha256_hex(&token)),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to revoke session"))?;

    http::json(&OkBody { ok: true }, 200)
}

#[derive(Serialize)]
struct OkBody {
    ok: bool,
}

/// `GET /v1/me/permissions`
pub async fn my_permissions(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let permissions = permissions_for(env, &user.id).await;
    http::json(
        &PermissionView {
            role: user.role_code,
            permissions,
        },
        200,
    )
}

#[derive(Serialize)]
struct PermissionView {
    role: String,
    permissions: Vec<String>,
}

/// `POST /v1/auth/password` — تغيير كلمة المرور، وبيقطع كل الجلسات.
pub async fn change_password(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(&req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let body: ChangePasswordBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات غير صحيحة"))?;

    let pepper = pepper(env)?;
    let valid = hash::verify_password(
        &pepper,
        &body.current_password,
        &user.password_salt,
        &user.password_hash,
        user.password_iterations.max(1000) as u32,
    );
    if !valid {
        return Err(ApiError::Unauthorized);
    }

    let min_length = settings_int(env, "security.password_min_length", 12).await;
    if (body.new_password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور الجديدة قصيرة"));
    }

    let stored = hash::hash_password(&pepper, &body.new_password, hash::ITERATIONS);
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    bound(
        &db,
        "UPDATE users SET password_hash = ?1, password_salt = ?2, password_iterations = ?3,
                          must_change = 0, updated_at = ?4
         WHERE id = ?5",
        &[
            wasm_bindgen::JsValue::from_str(&stored.hash_hex),
            wasm_bindgen::JsValue::from_str(&stored.salt_hex),
            wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(&user.id),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to update password"))?;

    session::revoke_all(&db, &user.id, "password_changed")
        .await
        .map_err(|_| ApiError::Internal("failed to revoke sessions"))?;

    http::json(&OkBody { ok: true }, 200)
}

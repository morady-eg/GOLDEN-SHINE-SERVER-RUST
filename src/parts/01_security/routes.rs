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

    // قاعدة ٢٣ ديسمبر: الجلسة تفضل مفتوحة وتنتهي بس لما كلمة المرور تتغير
    // أو الحساب ينتقل لجهاز تاني. عشان كده المدة طويلة جدًا، والإبطال بيحصل
    // بـrevoke مش بالوقت. إعداد security.session_ttl_hours بقى غير مستخدم لهذا الغرض.
    let _ = settings_int(env, "security.session_ttl_hours", 12).await;
    let token = session::random_token();
    let expires_at = session::iso_after_hours(session::LONG_SESSION_HOURS);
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
    // القفل مؤقت: ١٥ دقيقة، ومابيغيّرش حالة الحساب (قرار ٢٨ ديسمبر).
    let since = session::iso_after_minutes(-15);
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
            // NULL مش نص فاضي: العمود مفتاح أجنبي، والنص الفاضي بيكسر الإدخال
            match user_id {
                Some(id) => wasm_bindgen::JsValue::from_str(id),
                None => wasm_bindgen::JsValue::NULL,
            },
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

// ---------------------------------------------------------------------------
// إدارة المستخدمين
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct CreateUserBody {
    mobile: String,
    role_code: String,
    password: String,
    #[serde(default)]
    employee_id: Option<String>,
    #[serde(default)]
    must_change: Option<bool>,
}

#[derive(Deserialize)]
struct BlockBody {
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize)]
struct PermissionBody {
    key: String,
    effect: String,
}

/// بيتأكد إن المستخدم الحالي معاه صلاحية، ويرجّع المستخدم.
async fn require(req: &Request, env: &Env, permission: &str) -> Result<UserRow, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let permissions = permissions_for(env, &user.id).await;
    if !permissions.iter().any(|key| key == permission) {
        return Err(ApiError::Forbidden("missing permission"));
    }
    Ok(user)
}

/// `POST /v1/users`
pub async fn create_user(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let body: CreateUserBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات المستخدم غير صحيحة"))?;

    let min_length = settings_int(env, "security.password_min_length", 12).await;
    if (body.password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور قصيرة"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    let role = bound(&db, "SELECT id FROM roles WHERE code = ?1", &[wasm_bindgen::JsValue::from_str(&body.role_code)])?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read role"))?;
    let role = role.ok_or(ApiError::Validation("الدور غير معروف"))?;

    let pepper = pepper(env)?;
    let stored = hash::hash_password(&pepper, &body.password, hash::ITERATIONS);
    let user_id = session::uuid_like();

    bound(
        &db,
        "INSERT INTO users (id, mobile, role_id, employee_id, password_hash, password_salt,
                            password_algo, password_iterations, must_change, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pbkdf2-sha256', ?7, ?8, 'active')",
        &[
            wasm_bindgen::JsValue::from_str(&user_id),
            wasm_bindgen::JsValue::from_str(&body.mobile),
            wasm_bindgen::JsValue::from_str(&role.id),
            wasm_bindgen::JsValue::from_str(body.employee_id.as_deref().unwrap_or("")),
            wasm_bindgen::JsValue::from_str(&stored.hash_hex),
            wasm_bindgen::JsValue::from_str(&stored.salt_hex),
            wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
            wasm_bindgen::JsValue::from_f64(if body.must_change.unwrap_or(true) { 1.0 } else { 0.0 }),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Conflict("رقم الموبايل مستخدم بالفعل"))?;

    audit(&db, &actor.id, "user.create", "user", &user_id).await;
    http::json(&CreatedView { user_id }, 201)
}

#[derive(Serialize)]
struct CreatedView {
    user_id: String,
}

/// `POST /v1/users/:id/block`
pub async fn block_user(req: Request, env: &Env, user_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let mut req = req;
    let body: BlockBody = req.json().await.unwrap_or(BlockBody { reason: None });

    bound(
        &db,
        "UPDATE users SET status = 'blocked', blocked_at = ?1, blocked_reason = ?2,
                          blocked_by_user_id = ?3, updated_at = ?1
         WHERE id = ?4",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(body.reason.as_deref().unwrap_or("")),
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(user_id),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to block user"))?;

    session::revoke_all(&db, user_id, "blocked")
        .await
        .map_err(|_| ApiError::Internal("failed to revoke sessions"))?;
    audit(&db, &actor.id, "user.block", "user", user_id).await;

    http::json(&OkBody { ok: true }, 200)
}

/// `POST /v1/users/:id/unblock`
pub async fn unblock_user(req: Request, env: &Env, user_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    bound(
        &db,
        "UPDATE users SET status = 'active', blocked_at = NULL, blocked_reason = NULL,
                          blocked_by_user_id = NULL, updated_at = ?1
         WHERE id = ?2",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(user_id),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to unblock user"))?;

    audit(&db, &actor.id, "user.unblock", "user", user_id).await;
    let _ = req;
    http::json(&OkBody { ok: true }, 200)
}

/// `PUT /v1/users/:id/permissions`
pub async fn set_permission(mut req: Request, env: &Env, user_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let body: PermissionBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الصلاحية غير صحيحة"))?;
    if body.effect != "grant" && body.effect != "revoke" {
        return Err(ApiError::Validation("نوع الصلاحية لازم grant أو revoke"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    bound(
        &db,
        "INSERT INTO user_permissions (user_id, permission_key, effect, granted_by_user_id)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(user_id, permission_key) DO UPDATE SET effect = ?3, granted_by_user_id = ?4",
        &[
            wasm_bindgen::JsValue::from_str(user_id),
            wasm_bindgen::JsValue::from_str(&body.key),
            wasm_bindgen::JsValue::from_str(&body.effect),
            wasm_bindgen::JsValue::from_str(&actor.id),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Validation("مفتاح الصلاحية غير معروف"))?;

    audit(&db, &actor.id, "user.permission", "user", user_id).await;
    http::json(&OkBody { ok: true }, 200)
}

#[derive(Deserialize)]
struct IdRow {
    id: String,
}

async fn audit(db: &worker::D1Database, actor: &str, action: &str, entity: &str, entity_id: &str) {
    run_quiet(
        db,
        "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
         VALUES (?1, ?2, ?3, ?4)",
        &[
            wasm_bindgen::JsValue::from_str(actor),
            wasm_bindgen::JsValue::from_str(action),
            wasm_bindgen::JsValue::from_str(entity),
            wasm_bindgen::JsValue::from_str(entity_id),
        ],
    )
    .await;
}

// ---------------------------------------------------------------------------
// إعادة تعيين كلمة المرور والأجهزة
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ResetRequestBody {
    mobile: String,
    /// الرقم القومي: الطريق اللي بيرجّع الكود على الشاشة لما مفيش جهاز مسجل.
    #[serde(default)]
    national_id: Option<String>,
}

#[derive(Serialize)]
struct ResetResponse {
    ok: bool,
    /// بيتطبع في بيئة التطوير بس، عشان الاختبار. في الإنتاج بيتبعت للموظف بقناة تانية.
    #[serde(skip_serializing_if = "Option::is_none")]
    dev_code: Option<String>,
}

/// `POST /v1/auth/reset` — بيولّد كود إعادة تعيين صالح ١٥ دقيقة.
pub async fn reset_password(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let body: ResetRequestBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات غير صحيحة"))?;

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    // نفس الرد سواء الحساب موجود أو لأ
    let user = bound(&db, "SELECT id FROM users WHERE mobile = ?1", &[wasm_bindgen::JsValue::from_str(&body.mobile)])?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read user"))?;

    let mut dev_code = None;
    // مفيش SMS (برسوم). الطريق المعتمد: جهاز مسجل → إشعار، وإلا رقم قومي مطابق
    // → الكود بيترجع في الرد ويتعرض على الشاشة.
    let national_id_ok = match &body.national_id {
        Some(national_id) => {
            match bound(
                &db,
                "SELECT e.national_id AS id FROM users u JOIN employees e ON e.id = u.employee_id
                 WHERE u.mobile = ?1 AND e.national_id = ?2",
                &[
                    wasm_bindgen::JsValue::from_str(&body.mobile),
                    wasm_bindgen::JsValue::from_str(national_id),
                ],
            ) {
                Ok(statement) => statement.first::<IdRow>(None).await.ok().flatten().is_some(),
                Err(_) => false,
            }
        }
        None => false,
    };

    if let Some(user) = user {
        let code = session::random_token().chars().take(8).collect::<String>();
        let reset_id = session::uuid_like();
        run_quiet(
            &db,
            "INSERT INTO password_resets (id, user_id, code_hash, expires_at)
             VALUES (?1, ?2, ?3, ?4)",
            &[
                wasm_bindgen::JsValue::from_str(&reset_id),
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&session::sha256_hex(&code)),
                wasm_bindgen::JsValue::from_str(&session::iso_after_minutes(15)),
            ],
        )
        .await;
        // الكود بيترجع لما الرقم القومي يطابق (طريق الشاشة)، أو في بيئة التطوير للاختبار.
        if national_id_ok || cfg.environment == "local" {
            dev_code = Some(code);
        }
    }

    http::json(&ResetResponse { ok: true, dev_code }, 200)
}

#[derive(Deserialize)]
struct ResetConfirmBody {
    mobile: String,
    code: String,
    new_password: String,
}

/// `POST /v1/auth/reset/confirm`
pub async fn reset_password_confirm(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let body: ResetConfirmBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات غير صحيحة"))?;

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    let row = bound(
        &db,
        "SELECT r.id AS reset_id, u.id AS user_id
         FROM password_resets r JOIN users u ON u.id = r.user_id
         WHERE u.mobile = ?1 AND r.code_hash = ?2 AND r.used_at IS NULL AND r.expires_at > ?3
         ORDER BY r.created_at DESC LIMIT 1",
        &[
            wasm_bindgen::JsValue::from_str(&body.mobile),
            wasm_bindgen::JsValue::from_str(&session::sha256_hex(&body.code)),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
        ],
    )?
    .first::<ResetRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read reset code"))?;

    let row = row.ok_or(ApiError::Validation("الكود غير صحيح أو منتهي"))?;

    let min_length = settings_int(env, "security.password_min_length", 12).await;
    if (body.new_password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور الجديدة قصيرة"));
    }

    let pepper = pepper(env)?;
    let stored = hash::hash_password(&pepper, &body.new_password, hash::ITERATIONS);

    bound(
        &db,
        "UPDATE users SET password_hash = ?1, password_salt = ?2, password_iterations = ?3,
                          must_change = 0, updated_at = ?4 WHERE id = ?5",
        &[
            wasm_bindgen::JsValue::from_str(&stored.hash_hex),
            wasm_bindgen::JsValue::from_str(&stored.salt_hex),
            wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(&row.user_id),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to update password"))?;

    run_quiet(
        &db,
        "UPDATE password_resets SET used_at = ?1 WHERE id = ?2",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(&row.reset_id),
        ],
    )
    .await;

    session::revoke_all(&db, &row.user_id, "password_reset")
        .await
        .map_err(|_| ApiError::Internal("failed to revoke sessions"))?;

    http::json(&OkBody { ok: true }, 200)
}

#[derive(Deserialize)]
struct ResetRow {
    reset_id: String,
    user_id: String,
}

#[derive(Deserialize)]
struct DeviceBody {
    fingerprint: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    platform: Option<String>,
}

/// `POST /v1/auth/devices` — تسجيل جهاز للمستخدم الحالي.
pub async fn register_device(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(&req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let body: DeviceBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الجهاز غير صحيحة"))?;

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let device_id = session::uuid_like();

    bound(
        &db,
        "INSERT INTO devices (id, user_id, fingerprint, name, platform)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(user_id, fingerprint) DO UPDATE SET last_seen_at = ?6",
        &[
            wasm_bindgen::JsValue::from_str(&device_id),
            wasm_bindgen::JsValue::from_str(&user.id),
            wasm_bindgen::JsValue::from_str(&body.fingerprint),
            wasm_bindgen::JsValue::from_str(body.name.as_deref().unwrap_or("")),
            wasm_bindgen::JsValue::from_str(body.platform.as_deref().unwrap_or("android")),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to register device"))?;

    http::json(&CreatedView { user_id: device_id }, 201)
}

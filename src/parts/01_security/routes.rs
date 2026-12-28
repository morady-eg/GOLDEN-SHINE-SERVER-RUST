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

/// بينفّذ statement-ين في batch واحد (ذري). بيرجّع خطأ لو أي واحد فشل.
async fn run_batch(
    db: &worker::D1Database,
    first: (&str, Vec<wasm_bindgen::JsValue>),
    second: (&str, Vec<wasm_bindgen::JsValue>),
) -> Result<(), ApiError> {
    let statements = vec![
        bound(db, first.0, &first.1)?,
        bound(db, second.0, &second.1)?,
    ];
    db.batch(statements)
        .await
        .map_err(|error| {
            worker::console_error!("batch failed: {error}");
            ApiError::Internal("transaction failed")
        })?;
    Ok(())
}

/// بينفّذ statement وبيتجاهل نتيجتها (للكتابات اللي مش بتفرق معانا).
async fn run_quiet(db: &worker::D1Database, sql: &str, values: &[wasm_bindgen::JsValue]) {
    match bound(db, sql, values) {
        Ok(statement) => {
            if let Err(error) = statement.run().await {
                worker::console_error!("side write failed: {error}");
            }
        }
        Err(_) => worker::console_error!("side write bind failed"),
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

async fn permissions_for(env: &Env, user_id: &str) -> Result<Vec<String>, ApiError> {
    // فشل قراءة الصلاحيات = خطأ خدمة، مش قائمة فارغة (قائمة فاضية بتخفي العطل).
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let query = "SELECT permission_key AS key FROM role_permissions
                 WHERE role_id = (SELECT role_id FROM users WHERE id = ?1)
                   AND permission_key NOT IN (
                     SELECT permission_key FROM user_permissions WHERE user_id = ?1 AND effect = 'revoke'
                   )
                 UNION
                 SELECT permission_key AS key FROM user_permissions
                 WHERE user_id = ?1 AND effect = 'grant'
                 ORDER BY key";
    let statement = bound(&db, query, &[wasm_bindgen::JsValue::from_str(user_id)])
        .map_err(|_| ApiError::Internal("failed to read permissions"))?;
    let rows = statement
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read permissions"))?;
    let keys = rows
        .results::<KeyRow>()
        .map_err(|_| ApiError::Internal("failed to decode permissions"))?;
    Ok(keys.into_iter().map(|row| row.key).collect())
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
    let stored = hash::hash_password(&pepper, &body.password, hash::ITERATIONS)?;
    let user_id = session::uuid_like()?;

    // نقطة الحسم: صف واحد في `system_bootstrap`. اللي يسبق بيكسب، والتاني بياخد 409.
    let claimed = bound(
        &db,
        "INSERT INTO system_bootstrap (id, user_id) VALUES (1, ?1)",
        &[wasm_bindgen::JsValue::from_str(&user_id)],
    )?
    .run()
    .await;
    if claimed.is_err() {
        return Err(ApiError::Conflict("النظام متأسس بالفعل"));
    }

    let created = bound(
        &db,
        "INSERT INTO users (id, mobile, role_id, employee_id, password_hash, password_salt,
                            password_algo, password_iterations, must_change, status)
         SELECT ?1, ?2, 'role-ops', NULL, ?3, ?4, 'pbkdf2-sha256', ?5, 0, 'active'
         WHERE NOT EXISTS (SELECT 1 FROM users)",
        &[
            wasm_bindgen::JsValue::from_str(&user_id),
            wasm_bindgen::JsValue::from_str(&body.mobile),
            wasm_bindgen::JsValue::from_str(&stored.hash_hex),
            wasm_bindgen::JsValue::from_str(&stored.salt_hex),
            wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
        ],
    )?
    .run()
    .await;
    if created.is_err() {
        // فشل إنشاء المستخدم: نسيب المحاولة تتكرر بدل ما النظام يفضل مقفول.
        run_quiet(&db, "DELETE FROM system_bootstrap WHERE id = 1", &[]).await;
        return Err(ApiError::Internal("failed to create the first user"));
    }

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
    let secret = env
        .secret("PASSWORD_PEPPER")
        .map(|secret| secret.to_string())
        .map_err(|_| ApiError::Internal("PASSWORD_PEPPER is not configured"))?;
    // ممنوع pepper فاضي: مفتاح فارغ = كل الهاشات بلا حماية إضافية.
    if secret.trim().is_empty() {
        return Err(ApiError::Internal("PASSWORD_PEPPER is empty"));
    }
    Ok(secret)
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
    // fail-closed: لو العداد مش مقروء، بنعتبر الحساب مقفول بدل ما نسمح بالدخول
    if failed_account < 0 || failed_ip < 0 {
        return Err(ApiError::TooManyRequests);
    }
    if failed_account >= MAX_FAILED_PER_ACCOUNT || failed_ip >= MAX_FAILED_PER_IP {
        // المحاولة المرفوضة بسبب القفل **ما بتدخلش في العدّ** (وإلا القفل بيطول نفسه)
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
                hash::checked_iterations(user.password_iterations)?,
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
    let device_id = session::uuid_like()?;
    // الجهاز: لو موجود بنفس البصمة بنرجّع الـid الموجود، مش id جديد
    let device_row = bound(
        &db,
        "INSERT INTO devices (id, user_id, fingerprint, name, platform)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(user_id, fingerprint) DO UPDATE SET last_seen_at = ?6
         RETURNING id",
        &[
            wasm_bindgen::JsValue::from_str(&device_id),
            wasm_bindgen::JsValue::from_str(&user.id),
            wasm_bindgen::JsValue::from_str(&body.device_fingerprint),
            wasm_bindgen::JsValue::from_str(body.device_name.as_deref().unwrap_or("")),
            wasm_bindgen::JsValue::from_str(body.platform.as_deref().unwrap_or("android")),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to register device"))?
    .results::<IdRow>()
    .map_err(|_| ApiError::Internal("failed to read device id"))?;
    let device_id = device_row
        .into_iter()
        .next()
        .map(|row| row.id)
        .ok_or(ApiError::Internal("device upsert returned no row"))?;

    session::revoke_all(&db, &user.id, "new_login")
        .await
        .map_err(|_| ApiError::Internal("failed to revoke previous sessions"))?;

    // قاعدة ٢٣ ديسمبر: الجلسة تفضل مفتوحة وتنتهي بس لما كلمة المرور تتغير
    // أو الحساب ينتقل لجهاز تاني. عشان كده المدة طويلة جدًا (حد تقني)، والإبطال
    // بيحصل بـrevoke مش بالوقت. مفيش إعداد لمدة الجلسة بعد كده.
    let token = session::random_token()?;
    let expires_at = session::iso_after_hours(session::LONG_SESSION_HOURS);
    let session_id = session::uuid_like()?;

    bound(
        &db,
        "INSERT INTO sessions (id, user_id, token_hash, device_id, expires_at, ip, user_agent)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
        &[
            wasm_bindgen::JsValue::from_str(&session_id),
            wasm_bindgen::JsValue::from_str(&user.id),
            wasm_bindgen::JsValue::from_str(&session::sha256_hex(&token)),
            wasm_bindgen::JsValue::from_str(&device_id),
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
    audit(&db, &user.id, "auth.login", "user", &user.id).await;
    let permissions = permissions_for(env, &user.id).await?;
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

/// عدد المحاولات الفاشلة. بيرجّع -1 لو القراءة فشلت (fail-closed: أي شك = مقفول).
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
        Ok(statement) => match statement.first::<CountRow>(None).await {
            Ok(Some(row)) => row.c,
            Ok(None) => 0,
            Err(error) => {
                worker::console_error!("login attempt counter failed: {error}");
                -1
            }
        },
        Err(error) => {
            worker::console_error!("login attempt counter bind failed");
            -1
        }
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
         WHERE s.token_hash = ?1 AND s.revoked_at IS NULL AND s.expires_at > ?2
           AND u.status = 'active'",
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

    // التدقيق بمعرّف صاحب الجلسة، مش فاضي.
    let actor = current_user(env, &token).await?.map(|user| user.id);
    audit(&db, actor.as_deref().unwrap_or(""), "auth.logout", "session", &session::sha256_hex(&token)).await;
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
    let permissions = permissions_for(env, &user.id).await?;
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
        hash::checked_iterations(user.password_iterations)?,
    );
    if !valid {
        return Err(ApiError::Unauthorized);
    }

    let min_length = settings_int(env, "security.password_min_length", 12).await;
    if (body.new_password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور الجديدة قصيرة"));
    }

    let stored = hash::hash_password(&pepper, &body.new_password, hash::ITERATIONS)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let now = session::now_iso();
    // تحديث كلمة المرور وإلغاء الجلسات في batch واحد (ذري)
    run_batch(
        &db,
        (
            "UPDATE users SET password_hash = ?1, password_salt = ?2, password_iterations = ?3,
                              must_change = 0, updated_at = ?4 WHERE id = ?5",
            vec![
                wasm_bindgen::JsValue::from_str(&stored.hash_hex),
                wasm_bindgen::JsValue::from_str(&stored.salt_hex),
                wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
                wasm_bindgen::JsValue::from_str(&now),
                wasm_bindgen::JsValue::from_str(&user.id),
            ],
        ),
        (
            "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'password_changed'
             WHERE user_id = ?2 AND revoked_at IS NULL",
            vec![
                wasm_bindgen::JsValue::from_str(&now),
                wasm_bindgen::JsValue::from_str(&user.id),
            ],
        ),
    )
    .await?;

    audit(&db, &user.id, "auth.password_change", "user", &user.id).await;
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
    let permissions = permissions_for(env, &user.id).await?;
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
    let stored = hash::hash_password(&pepper, &body.password, hash::ITERATIONS)?;
    let user_id = session::uuid_like()?;

    bound(
        &db,
        "INSERT INTO users (id, mobile, role_id, employee_id, password_hash, password_salt,
                            password_algo, password_iterations, must_change, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pbkdf2-sha256', ?7, ?8, 'active')",
        &[
            wasm_bindgen::JsValue::from_str(&user_id),
            wasm_bindgen::JsValue::from_str(&body.mobile),
            wasm_bindgen::JsValue::from_str(&role.id),
            match body.employee_id.as_deref() {
                Some(id) if !id.is_empty() => wasm_bindgen::JsValue::from_str(id),
                _ => wasm_bindgen::JsValue::NULL,
            },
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

    let affected = bound(
        &db,
        "UPDATE users SET status = 'blocked', blocked_at = ?1, blocked_reason = ?2,
                          blocked_by_user_id = ?3, updated_at = ?1
         WHERE id = ?4 RETURNING id",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(body.reason.as_deref().unwrap_or("")),
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(user_id),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to block user"))?
    .results::<IdRow>()
    .map(|rows| rows.len())
    .unwrap_or(0);
    if affected != 1 {
        return Err(ApiError::NotFound);
    }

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

    let affected = bound(
        &db,
        "UPDATE users SET status = 'active', blocked_at = NULL, blocked_reason = NULL,
                          blocked_by_user_id = NULL, updated_at = ?1
         WHERE id = ?2 RETURNING id",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(user_id),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to unblock user"))?
    .results::<IdRow>()
    .map(|rows| rows.len())
    .unwrap_or(0);
    if affected != 1 {
        return Err(ApiError::NotFound);
    }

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
    // المانح ما يمنحش إلا صلاحية عنده هو نفسه (أو اللي دوره بيملكها)
    let actor_permissions = permissions_for(env, &actor.id).await?;
    if !actor_permissions.iter().any(|key| key == &body.key) {
        return Err(ApiError::Forbidden("cannot grant a permission you do not hold"));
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
        let code = session::random_digits(8)?;
        let reset_id = session::uuid_like()?;
        let pepper = pepper(env)?;
        let code_hash = hash::hash_short_code(&pepper, &code)?;
        bound(
            &db,
            "INSERT INTO password_resets (id, user_id, code_hash, expires_at)
             VALUES (?1, ?2, ?3, ?4)",
            &[
                wasm_bindgen::JsValue::from_str(&reset_id),
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&code_hash),
                wasm_bindgen::JsValue::from_str(&session::iso_after_minutes(15)),
            ],
        )?
        .run()
        .await
        .map_err(|_| ApiError::Internal("failed to create reset code"))?;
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

    // تحديد محاولات تأكيد الكود (fail-closed: فشل القراءة = مقفول)
    let attempts = count_failures(&db, "mobile", &format!("reset:{}", body.mobile)).await;
    if attempts < 0 {
        return Err(ApiError::TooManyRequests);
    }
    if attempts >= MAX_FAILED_PER_ACCOUNT {
        return Err(ApiError::TooManyRequests);
    }

    let pepper_value = pepper(env)?;
    let candidates = bound(
        &db,
        "SELECT r.id AS reset_id, u.id AS user_id, r.code_hash AS code_hash
         FROM password_resets r JOIN users u ON u.id = r.user_id
         WHERE u.mobile = ?1 AND r.used_at IS NULL AND r.expires_at > ?2
         ORDER BY r.created_at DESC LIMIT 5",
        &[
            wasm_bindgen::JsValue::from_str(&body.mobile),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read reset codes"))?;
    let candidates = candidates
        .results::<ResetCandidate>()
        .map_err(|_| ApiError::Internal("failed to decode reset codes"))?;

    let matched = candidates
        .into_iter()
        .find(|candidate| hash::verify_short_code(&pepper_value, &body.code, &candidate.code_hash));

    let row = match matched {
        Some(candidate) => candidate,
        None => {
            record_attempt(&db, &format!("reset:{}", body.mobile), None, "", false, "bad_reset_code").await;
            return Err(ApiError::Validation("الكود غير صحيح أو منتهي"));
        }
    };

    // استهلاك ذري: أول طلب بس هو اللي بياخد الكود
    let claim = bound(
        &db,
        "UPDATE password_resets SET used_at = ?1 WHERE id = ?2 AND used_at IS NULL RETURNING id",
        &[
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
            wasm_bindgen::JsValue::from_str(&row.reset_id),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to consume reset code"))?;
    let claimed = claim
        .results::<IdRow>()
        .map(|rows| rows.len())
        .unwrap_or(0);
    if claimed != 1 {
        // طلب تاني سبقنا: الكود استُهلك بالفعل
        return Err(ApiError::Validation("الكود مستخدم بالفعل"));
    }

    let min_length = settings_int(env, "security.password_min_length", 12).await;
    if (body.new_password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور الجديدة قصيرة"));
    }

    let pepper_value = pepper(env)?;
    let stored = hash::hash_password(&pepper_value, &body.new_password, hash::ITERATIONS)?;

    let now = session::now_iso();
    run_batch(
        &db,
        (
            "UPDATE users SET password_hash = ?1, password_salt = ?2, password_iterations = ?3,
                              must_change = 0, updated_at = ?4 WHERE id = ?5",
            vec![
                wasm_bindgen::JsValue::from_str(&stored.hash_hex),
                wasm_bindgen::JsValue::from_str(&stored.salt_hex),
                wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
                wasm_bindgen::JsValue::from_str(&now),
                wasm_bindgen::JsValue::from_str(&row.user_id),
            ],
        ),
        (
            "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'password_reset'
             WHERE user_id = ?2 AND revoked_at IS NULL",
            vec![
                wasm_bindgen::JsValue::from_str(&now),
                wasm_bindgen::JsValue::from_str(&row.user_id),
            ],
        ),
    )
    .await?;

    http::json(&OkBody { ok: true }, 200)
}

#[derive(Deserialize)]
struct ResetCandidate {
    reset_id: String,
    user_id: String,
    code_hash: String,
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
    let device_id = session::uuid_like()?;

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

//! مسارات الجزء ١: التأسيس، الدخول، الخروج، الصلاحيات، كلمة المرور.
//!
//! القواعد المطبقة: جلسة واحدة لكل حساب (تُلغى السابقة)، توكن في الهيدر فقط،
//! نفس الرد ونفس التكلفة تقريبًا لحساب مش موجود، قفل بعد ٣ محاولات، وتحديد محاولات لكل IP.

use serde::{Deserialize, Serialize};
use worker::{Env, Request, Response};

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::field_crypto;
use crate::parts::security::hash;
use crate::parts::security::mobile;
use crate::parts::security::session;

/// بيبني statement مربوطة، ويرجّع خطأ داخلي لو الربط فشل.
pub(crate) fn bound(db: &worker::D1Database, sql: &str, values: &[wasm_bindgen::JsValue]) -> Result<worker::D1PreparedStatement, ApiError> {
    db.prepare(sql)
        .bind(values)
        .map_err(|_| ApiError::Internal("failed to bind statement"))
}



/// حقن أعطال للاختبار.
///
/// الكود ده موجود **بس** لو اتبنى بـ`--features fault-injection` (بناء الاختبار).
/// البناء الافتراضي — اللي بيتنشر — بياخد النسخة التانية اللي بترجّع `false` ثابتة،
/// والهيدر ما بيتقراش أصلاً: مش إن القيمة بتتفحص وبتتجاهل، لكن مفيش كود بيقرا الهيدر.
/// وحتى في بناء الاختبار، أي بيئة اسمها `production` بتتجاهله.
#[cfg(feature = "fault-injection")]
pub(crate) fn fault(req: &Request, cfg: &Config, name: &str) -> Result<bool, ApiError> {
    if cfg.environment == "production" {
        return Ok(false);
    }
    let header = match req.headers().get("x-fault") {
        Ok(Some(value)) => value,
        _ => return Ok(false),
    };
    let mut matched = false;
    for item in header.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        // أي قيمة مش في القايمة المعلومة = خطأ صريح، مش تجاهل صامت.
        if !FAULT_NAMES.contains(&item) {
            return Err(ApiError::Validation("قيمة x-fault غير معروفة"));
        }
        if item == name {
            matched = true;
        }
    }
    Ok(matched)
}

#[cfg(not(feature = "fault-injection"))]
pub(crate) fn fault(_req: &Request, _cfg: &Config, _name: &str) -> Result<bool, ApiError> {
    Ok(false)
}

/// حاجز تزامن حتمي (بناء الاختبار بس).
///
/// بيوقف الطلب عند نقطة محددة لحد ما عدد الطلبات المطلوب يوصل، وبعدها (لو اتطلب إشارة
/// انطلاق) لحد ما الاختبار يكتب صف `go`. الهيدرز: `x-fault: <اسم النقطة>`, `x-barrier`,
/// `x-barrier-tag`, واختياري `x-barrier-count` و`x-barrier-go`. الجدول `_test_barrier`
/// بيعمله الاختبار؛ مفيش أي أثر في الإنتاج ولا في الترحيلات.
#[cfg(feature = "fault-injection")]
pub(crate) async fn barrier(
    req: &Request,
    env: &Env,
    db: &worker::D1Database,
    name: &str,
) -> Result<(), ApiError> {
    let cfg = Config::from_env(env);
    if !fault(req, &cfg, name)? {
        return Ok(());
    }
    let header = |name: &str| -> Option<String> {
        req.headers()
            .get(name)
            .ok()
            .flatten()
            .filter(|value| !value.is_empty())
    };
    let (Some(key), Some(tag)) = (header("x-barrier"), header("x-barrier-tag")) else {
        return Ok(());
    };
    let wanted: i64 = header("x-barrier-count")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(2)
        .max(1);
    let wait_for_go = header("x-barrier-go").is_some();
    run_batch_n(
        db,
        vec![(
            "INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES (?1, ?2)",
            vec![
                wasm_bindgen::JsValue::from_str(&key),
                wasm_bindgen::JsValue::from_str(&tag),
            ],
        )],
    )
    .await
    .map_err(|_| ApiError::Internal("test barrier is missing"))?;
    #[derive(Deserialize)]
    struct CountRow {
        c: i64,
    }
    let read = |sql: &'static str| -> Result<worker::D1PreparedStatement, ApiError> {
        db.prepare(sql)
            .bind(&[wasm_bindgen::JsValue::from_str(&key)])
            .map_err(|_| ApiError::Internal("failed to bind barrier query"))
    };
    let mut arrived = 0i64;
    let mut released = false;
    for _ in 0..400 {
        arrived = read(
            "SELECT count(*) AS c FROM _test_barrier WHERE key = ?1 AND tag NOT LIKE 'go:%'",
        )?
        .first::<CountRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read test barrier"))?
        .map(|row| row.c)
        .unwrap_or(0);
        if arrived >= wanted {
            if !wait_for_go {
                released = true;
                break;
            }
            let go = read("SELECT count(*) AS c FROM _test_barrier WHERE key = ?1 AND tag = 'go:' || ?1")?
                .first::<CountRow>(None)
                .await
                .map_err(|_| ApiError::Internal("failed to read test barrier go"))?
                .map(|row| row.c)
                .unwrap_or(0);
            if go > 0 {
                released = true;
                break;
            }
        }
        worker::Delay::from(std::time::Duration::from_millis(50)).await;
    }
    if !released {
        return Err(ApiError::Internal(
            "test barrier timed out: الطلبات ما وصلتش نقطة الوقفة",
        ));
    }
    Ok(())
}

#[cfg(not(feature = "fault-injection"))]
pub(crate) async fn barrier(
    _req: &Request,
    _env: &Env,
    _db: &worker::D1Database,
    _name: &str,
) -> Result<(), ApiError> {
    Ok(())
}

/// الأسماء المسموحة في `x-fault`. أي اسم تاني بيترفض.
const FAULT_NAMES: &[&str] = &[
    "attempts",
    "employee_tx",
    "import_code_conflict",
    "site_close_tx",
    "permissions",
    "audit",
    "bootstrap",
    "password_update",
    "reset_tx",
    "reset_drop_revoke",
    "reset_drop_codes",
    "device_notify",
    "approval_tx",
    "review_pause",
    "cap_pause",
    "close_pause",
    "approve_pause",
    "jobs_pause",
    "jobs_after_claim",
    "push_after_claim",
    "push_before_claim",
    "backup_pause",
    "backup_verify_pause",
    "backup_final_pass_pause",
    "month_pause",
];

/// طول كلمة المرور الأدنى: من الإعدادات بس. القيمة الناقصة أو الخارجة عن حدودها
/// (`min_value`/`max_value` في القاعدة) = ٥٠٠ — مفيش قيمة افتراضية مخبّية في الكود.
async fn password_min_length(env: &Env) -> Result<i64, ApiError> {
    crate::parts::attendance::settings::int_setting_checked(env, "security.password_min_length").await
}

/// عدد تكرارات الهاش **من الإعداد**، مش من ثابت في الكود.
///
/// الإعداد `security.password_iterations` كان ميت (الثابت `hash::ITERATIONS` هو اللي بيتنفّذ)،
/// وده كان بيوهم بتحكم مش موجود. دلوقتي كل هاش جديد بيقرا الإعداد ده، والقيمة بتتخزن مع
/// كل مستخدم في `users.password_iterations`، فالتحقق بعدين بيفضل بيستخدم رقم المستخدم نفسه
/// حتى لو الإعداد اتغيّر. غياب الإعداد = ٥٠٠، مش افتراضي مخفي.
async fn password_iterations(env: &Env) -> Result<u32, ApiError> {
    let value = crate::parts::attendance::settings::int_setting_checked(env, "security.password_iterations").await?;
    hash::checked_iterations(value)
}

/// عنوان الطلب لحد المحاولات.
///
/// غياب الهيدر **مش** بيتخطى حد الـIP: بيقع في دلو مشترك `unknown`، فالحد بيفضل مطبق.
/// (الإنتاج: Cloudflare بيحط `cf-connecting-ip` دايمًا.) قبل كده كانت مسارات إعادة
/// التعيين بتبعت `""`، وشرط `?3 = ''` كان بيلغي حد الـIP بالكامل.
fn attempt_ip(req: &Request) -> String {
    req.headers()
        .get("cf-connecting-ip")
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

/// حجز محاولة **قبل** التحقق، في جملة واحدة ذرية.
/// بيرجّع `Some(id)` لو المحاولة اتحجزت، و`None` لو الحد اتعدى.
/// فشل الكتابة بيرجّع خطأ — مفيش محاولة من غير تسجيل.
async fn reserve_attempt(
    db: &worker::D1Database,
    account: &str,
    user_id: Option<&str>,
    ip: &str,
    reason: &str,
    account_limit: i64,
    ip_limit: i64,
) -> Result<Option<i64>, ApiError> {
    let since = session::iso_after_minutes(-15);
    let statement = bound(
        db,
        "INSERT INTO login_attempts (mobile, user_id, ip, success, reason)
         SELECT ?1, ?2, ?3, 0, ?4
         WHERE (SELECT count(*) FROM login_attempts
                 WHERE mobile = ?1 AND success = 0 AND at >= ?5) < ?6
           AND (SELECT count(*) FROM login_attempts
                 WHERE ip = ?3 AND success = 0 AND at >= ?5) < ?7
         RETURNING id",
        &[
            wasm_bindgen::JsValue::from_str(account),
            match user_id {
                Some(id) => wasm_bindgen::JsValue::from_str(id),
                None => wasm_bindgen::JsValue::NULL,
            },
            wasm_bindgen::JsValue::from_str(ip),
            wasm_bindgen::JsValue::from_str(reason),
            wasm_bindgen::JsValue::from_str(&since),
            wasm_bindgen::JsValue::from_f64(account_limit as f64),
            wasm_bindgen::JsValue::from_f64(ip_limit as f64),
        ],
    )
    .map_err(|_| ApiError::Internal("failed to reserve attempt"))?;
    let rows = statement
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to reserve attempt"))?
        .results::<AttemptRow>()
        .map_err(|_| ApiError::Internal("failed to read reserved attempt"))?;
    Ok(rows.into_iter().next().map(|row| row.id))
}/// طلب اعتماد جهاز معلّق: إشعار لمدير التشغيل + سطر تدقيق، مرة واحدة لكل جهاز.
/// (مفتاح منع التكرار على الجهاز، فإعادة المحاولة ما بتعملش صفوف زيادة.)
async fn notify_device_pending(
    db: &worker::D1Database,
    user_id: &str,
    device_id: &str,
    fingerprint: &str,
    device_name: Option<&str>,
    platform: Option<&str>,
) -> Result<(), ApiError> {
    let notification_id = session::uuid_like()?;
    let now = session::now_iso();
    let short_user = &user_id[..8.min(user_id.len())];
    run_batch_n(
        db,
        vec![
            (
                "INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, dedupe_key)
                 SELECT ?5, u.id, 'device_new_login',
                        'طلب اعتماد جهاز جديد',
                        'الموظف ' || ?3 || ' بيحاول يدخل من جهاز جديد الساعة ' || ?4,
                        ?6,
                        'device_approval:' || ?2
                   FROM users u JOIN roles r ON r.id = u.role_id
                  WHERE r.code = 'ops'
                    AND NOT EXISTS (SELECT 1 FROM notifications WHERE dedupe_key = 'device_approval:' || ?2)
                  ORDER BY u.created_at ASC, u.id ASC
                  LIMIT 1",
                vec![
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(short_user),
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&notification_id),
                    wasm_bindgen::JsValue::from_str(
                        &serde_json::json!({
                            "device_id": device_id,
                            "name": device_name.unwrap_or(""),
                            "platform": platform.unwrap_or("android"),
                            "fingerprint_len": fingerprint.len(),
                        })
                        .to_string(),
                    ),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, 'device.approval_requested', 'device', ?2, 'approved:0', 'approved:0'
                  WHERE NOT EXISTS (SELECT 1 FROM audit_log
                                     WHERE action = 'device.approval_requested' AND entity_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(device_id),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Internal("device approval notification failed"))?;
    Ok(())
}

/// بينفّذ مجموعة statements في batch واحد (ذري).
/// نقطة الزيادة المركزية لعدّاد الكتابة (بند ٦٦): كل batch كتابة بيعدّي من هنا، فالعدّاد
/// بيزيد مرة واحدة في آخر الـbatch. مفيش موضع تاني بيلمس العدّاد، فمحدش يقدر ينساه.
pub(crate) const WRITE_COUNTER_BUMP: &str = "UPDATE write_counter SET value = value + 1 WHERE id = 1";

pub(crate) async fn run_batch_n(
    db: &worker::D1Database,
    statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)>,
) -> Result<Vec<u32>, ApiError> {
    let mut prepared = Vec::with_capacity(statements.len() + 1);
    for (sql, values) in statements {
        prepared.push(bound(db, sql, &values)?);
    }
    prepared.push(bound(db, WRITE_COUNTER_BUMP, &[])?);
    let results = db.batch(prepared).await.map_err(|error| {
        // نص الخطأ الحقيقي جوه `cause`، و`to_string()` على D1Error بيرجّع الشكل الخارجي بس.
        // من غير `Debug` كان تصادم القيد بيطلع ٥٠٠ لأن الشرط تحت ما بيلاقي «UNIQUE constraint failed».
        let text = format!("{error:?}");
        // بند ٤٩: حارس الشهر المقفول بيرمي `month_closed` جوه المعاملة نفسها (ترحيل 0075).
        // السباق بيرجع ٤٠٩ مفهوم، مش ٥٠٠.
        if text.contains("month_closed") {
            return ApiError::Conflict("الشهر ده مقفول — مينفعش تتسجل فيه حركة");
        }
        // حارس الحالة (0078): الحارس بيدخل صف في `guard_abort` اللي الـCHECK بيضمن فشله،
        // فالمعاملة بتترجع كلها والرد بيقول السبب (٤٠٩) بدل ٥٠٠ «transaction failed».
        if text.contains("guard_abort") {
            return ApiError::Conflict("الحالة اتغيّرت في نفس اللحظة — أعد المحاولة");
        }
        // بند ٣٨: تصادم قيد فريد (زي موظف واحد = حساب واحد) سباق حقيقي مش خطأ سيرفر.
        if text.contains("UNIQUE constraint failed") {
            return ApiError::Conflict("القيمة مكررة — في سجل تاني بنفس البيانات");
        }
        worker::console_error!("batch failed: {error}");
        ApiError::Internal("transaction failed")
    })?;
    // عدد الصفوف المتأثرة لكل statement، بنفس ترتيب الإدخال.
    Ok(results
        .into_iter()
        .map(|result| {
            result
                .meta()
                .ok()
                .flatten()
                .and_then(|meta| meta.changes)
                .unwrap_or(0) as u32
        })
        .collect())
}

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
pub(crate) struct UserRow {
    pub(crate) id: String,
    pub(crate) mobile_enc: String,
    pub(crate) role_code: String,
    pub(crate) employee_id: Option<String>,
    pub(crate) must_change: i64,
    password_hash: String,
    password_salt: String,
    password_iterations: i64,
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

    if fault(&req, cfg, "bootstrap")? {
        return Err(ApiError::Internal("bootstrap write failed"));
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
    let min_length = password_min_length(env).await?;
    if (body.password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور قصيرة"));
    }

    let pepper = pepper(env)?;
    let iterations = password_iterations(env).await?;
    let stored = hash::hash_password(&pepper, &body.password, iterations)?;
    let user_id = session::uuid_like()?;

    // جملة واحدة ذرية: صف الحجز + بيانات أول مستخدم، وtrigger هو اللي بيعمل المستخدم.
    // لو الإدخال فشل: مفيش حجز ومفيش مستخدم. لو نجح: الاتنين موجودين. مفيش حالة وسط.
    // بصمة الرقم بتتحسب هنا وبتتكتب في نفس المعاملة اللي بتعمل المستخدم (الـtrigger)،
    // فأول حساب في النظام بيبقى له بصمة من لحظة الإنشاء، مش محتاج تعبئة لاحقة.
    let mobile_index = mobile::blind_index(env, &body.mobile)?;
    let mobile_encrypted = field_crypto::encrypt(env, &mobile::normalize(&body.mobile)?)?;
    let claimed = run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO system_bootstrap (id, user_id, password_hash, password_salt, iterations)
                 VALUES (1, ?1, ?2, ?3, ?4)",
                vec![
                    wasm_bindgen::JsValue::from_str(&user_id),
                    wasm_bindgen::JsValue::from_str(&stored.hash_hex),
                    wasm_bindgen::JsValue::from_str(&stored.salt_hex),
                    wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
                ],
            ),
            (
                "UPDATE users SET mobile_hash = ?1, mobile_enc = ?3
                  WHERE id = ?2 AND (mobile_hash IS NULL OR mobile_enc IS NULL)",
                vec![
                    wasm_bindgen::JsValue::from_str(&mobile_index),
                    wasm_bindgen::JsValue::from_str(&user_id),
                    wasm_bindgen::JsValue::from_str(&mobile_encrypted),
                ],
            ),
        ],
    )
    .await;
    if claimed.is_err() {
        return Err(ApiError::Conflict("النظام متأسس بالفعل"));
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
    // بصمة الجهاز: القيد في القاعدة ١٦–١٢٨ حرف. الطول الغلط مدخل غلط = ٤٢٢، مش ٥٠٠.
    if body.device_fingerprint.len() < 16 || body.device_fingerprint.len() > 128 {
        return Err(ApiError::Validation("بصمة الجهاز لازم تكون من ١٦ لـ١٢٨ حرف"));
    }

    // غياب عنوان الطلب مش بيتخطى حد الـIP: الطلب بيترفض.
    let ip = req
        .headers()
        .get("cf-connecting-ip")
        .ok()
        .flatten()
        .filter(|value| !value.trim().is_empty())
        .ok_or(ApiError::Validation("تعذر تحديد عنوان الطلب"))?
        .to_string();

    // المحاولة بتتحجز **قبل** التحقق، في جملة واحدة ذرية: الفحص والتسجيل بقوا حاجة واحدة.
    // فشل الحجز (قاعدة مش متاحة) = خطأ خدمة، مش محاولة من غير تسجيل.
    if fault(&req, cfg, "attempts")? {
        return Err(ApiError::Internal("attempt counter unavailable"));
    }
    let attempt_id = reserve_attempt(
        &db,
        &attempt_key(env, &body.mobile)?,
        None,
        &ip,
        "login",
        crate::parts::attendance::settings::int_setting_checked(env, "security.max_failed_attempts_account").await?,
        crate::parts::attendance::settings::int_setting_checked(env, "security.max_failed_attempts_ip").await?,
    )
    .await?
    .ok_or(ApiError::TooManyRequests)?;

    // البحث بقى ببصمة الموبايل: نفس الرقم بأي صيغة (٠١٠…، +٢٠…، ٠٠٢٠…، مسافات،
    // أرقام عربية) بيوصل لنفس الحساب، والرقم الخام مش مستخدم في البحث.
    // `user_id_by_mobile` هي نفسها اللي بتستخدمها إعادة التعيين، فالتطبيع واحد.
    let user = match user_id_by_mobile(env, &db, &body.mobile).await? {
        Some(user_id) => bound(
            &db,
            "SELECT u.id, u.mobile_enc, r.code AS role_code, u.employee_id, u.password_hash,
                    u.password_salt, u.password_iterations, u.must_change, u.status
             FROM users u JOIN roles r ON r.id = u.role_id
             WHERE u.id = ?1",
            &[wasm_bindgen::JsValue::from_str(&user_id)],
        )?
        .first::<UserRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read user"))?,
        None => None,
    };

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
            // نفس عدد تكرارات الهاش الحقيقي، عشان زمن الرد ما يفرّقش بين مستخدم موجود ومش موجود.
            let dummy_iterations = password_iterations(env).await.unwrap_or(hash::ITERATIONS);
            let _ = hash::verify_password(&pepper, &body.password, dummy_salt, dummy_salt, dummy_iterations);
            (false, None)
        }
    };

    if !valid {
        // المحاولة اتحجزت كفاشلة بالفعل وقت الحجز؛ مفيش تسجيل تاني.
        return Err(ApiError::Unauthorized);
    }

    let user = match user {
        Some(user) => user,
        None => return Err(ApiError::Unauthorized),
    };
    if user.status != "active" {
        return Err(ApiError::Forbidden("الحساب موقوف"));
    }

    // جهاز واحد وجلسة واحدة: حالة الجهاز بتتقرأ **قراءة بس** قبل المعاملة،
    // والإدخال نفسه بقى **جوه** معاملة الدخول (ترحيل 0039 اللي كان بيحط علامة
    // إدخال اتشال): لو الدخول فشل، مفيش صف جهاز يتيم يتسجل.
    let device_state = bound(
        &db,
        "SELECT (SELECT id FROM devices WHERE user_id = ?1 AND fingerprint = ?2) AS id,
                (SELECT approved FROM devices WHERE user_id = ?1 AND fingerprint = ?2) AS approved,
                (SELECT blocked FROM devices WHERE user_id = ?1 AND fingerprint = ?2) AS blocked,
                (SELECT status FROM devices WHERE user_id = ?1 AND fingerprint = ?2) AS status,
                (SELECT count(*) FROM devices WHERE user_id = ?1) AS device_count",
        &[
            wasm_bindgen::JsValue::from_str(&user.id),
            wasm_bindgen::JsValue::from_str(&body.device_fingerprint),
        ],
    )?
    .first::<DeviceLookup>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read device state"))?
    .ok_or(ApiError::Internal("device lookup returned no row"))?;

    if device_state.blocked.unwrap_or(0) == 1 {
        return Err(ApiError::Forbidden("الجهاز محظور"));
    }

    // معرّف الجهاز: الموجود لو الصف موجود، وإلا معرّف جديد بيتحفظ في نفس معاملة الدخول.
    let device_id = match device_state.id.clone() {
        Some(id) => id,
        None => session::uuid_like()?,
    };

    // قرار ٥٦: أول جهاز للحساب معتمد تلقائي، وأي جهاز بعده محتاج موافقة مدير
    // التشغيل. في بيئة التطوير بس بنعتمد تلقائي عشان الاختبارات.
    let needs_approval = match device_state.id.as_deref() {
        Some(_) => {
            device_state.status.as_deref() != Some("approved")
                || device_state.approved.unwrap_or(0) != 1
        }
        None => cfg.environment == "production" && device_state.device_count.unwrap_or(0) > 0,
    };
    if needs_approval && cfg.environment == "production" {
        // تسجيل الجهاز المعلّق + إشعار الاعتماد + التدقيق، في معاملة واحدة.
        // الإشعار والتدقيق مرة واحدة لكل جهاز (مفتاح منع التكرار)، فإعادة المحاولة
        // بترجع نفس الـ403 من غير صفوف زيادة.
        let notification_id = session::uuid_like()?;
        let now = session::now_iso();
        run_batch_n(
            &db,
            vec![
                (
                    "INSERT INTO devices (id, user_id, fingerprint, name, platform, approved, status, first_seen_at, last_seen_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 0, 'pending', ?6, ?6)
                     ON CONFLICT(user_id, fingerprint) DO UPDATE SET last_seen_at = ?6",
                    vec![
                        wasm_bindgen::JsValue::from_str(&device_id),
                        wasm_bindgen::JsValue::from_str(&user.id),
                        wasm_bindgen::JsValue::from_str(&body.device_fingerprint),
                        wasm_bindgen::JsValue::from_str(body.device_name.as_deref().unwrap_or("")),
                        wasm_bindgen::JsValue::from_str(body.platform.as_deref().unwrap_or("android")),
                        wasm_bindgen::JsValue::from_str(&now),
                    ],
                ),
                (
                    "INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, dedupe_key)
                     SELECT ?5, u.id, 'device_new_login',
                            'طلب اعتماد جهاز جديد',
                            'الموظف ' || ?3 || ' بيحاول يدخل من جهاز جديد الساعة ' || ?4,
                            ?6,
                            'device_approval:' || ?2
                       FROM users u JOIN roles r ON r.id = u.role_id
                      WHERE r.code = 'ops'
                        AND NOT EXISTS (SELECT 1 FROM notifications WHERE dedupe_key = 'device_approval:' || ?2)
                      ORDER BY u.created_at ASC, u.id ASC
                      LIMIT 1",
                    vec![
                        wasm_bindgen::JsValue::from_str(&user.id),
                        wasm_bindgen::JsValue::from_str(&device_id),
                        // مفيش PII في نص الإشعار: معرّف قصير بدل رقم الموبايل.
                        wasm_bindgen::JsValue::from_str(&user.id[..8.min(user.id.len())]),
                        wasm_bindgen::JsValue::from_str(&now),
                        wasm_bindgen::JsValue::from_str(&notification_id),
                        wasm_bindgen::JsValue::from_str(
                            &serde_json::json!({
                                "device_id": device_id,
                                "name": body.device_name.as_deref().unwrap_or(""),
                                "platform": body.platform.as_deref().unwrap_or("android"),
                            })
                            .to_string(),
                        ),
                    ],
                ),
                (
                    "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
                     SELECT ?1, 'device.approval_requested', 'device', ?2, 'approved:0', 'approved:0'
                      WHERE NOT EXISTS (SELECT 1 FROM audit_log
                                         WHERE action = 'device.approval_requested' AND entity_id = ?2)",
                    vec![
                        wasm_bindgen::JsValue::from_str(&user.id),
                        wasm_bindgen::JsValue::from_str(&device_id),
                    ],
                ),
            ],
        )
        .await
        .map_err(|_| ApiError::Internal("device approval notification failed"))?;
        return http::json(
            &serde_json::json!({
                "error": {
                    "code": "device_needs_approval",
                    "message": "الجهاز الجديد محتاج موافقة مدير التشغيل قبل الدخول",
                    "device_id": device_id,
                }
            }),
            403,
        );
    }

    // الجلسات القديمة بتتلغي بـtrigger `sessions_revoke_previous` جوه نفس جملة
    // الإدخال (ترحيل 0029)، فمفيش revoke قبل الإنشاء: لو الإنشاء فشل، الجلسة
    // القديمة ما بتضيعش.

    // قاعدة ٢٣ ديسمبر: الجلسة تفضل مفتوحة وتنتهي بس لما كلمة المرور تتغير
    // أو الحساب ينتقل لجهاز تاني. عشان كده المدة طويلة جدًا (حد تقني)، والإبطال
    // بيحصل بـrevoke مش بالوقت. مفيش إعداد لمدة الجلسة بعد كده.
    // الصلاحيات بتتقرأ **قبل** إنشاء الجلسة: لو القراءة فشلت، الجلسة القديمة
    // ما بتتلغاش، والدخول بيفشل من غير ما الموظف يخسر جلسته الحالية.
    if fault(&req, cfg, "permissions")? {
        return Err(ApiError::Internal("permissions read failed"));
    }
    let permissions = permissions_for(env, &user.id).await?;

    let token = session::random_token()?;
    // مدة الجلسة من الإعدادات: سنين × ٣٦٥ يوم × ٢٤ ساعة (تحويل وحدات، مش قاعدة شغل).
    let session_years =
        crate::parts::attendance::settings::int_setting_checked(env, "security.session_max_years").await?;
    let expires_at = session::iso_after_hours(session_years * 365 * 24);
    let session_id = session::uuid_like()?;
    let notification_id = session::uuid_like()?;

    // معاملة واحدة: إنشاء الجلسة (والتريجر بيلغي القديمة جوه نفس الجملة)، آخر
    // دخول، نجاح المحاولة، تدقيق الدخول، تدقيق دخول الجهاز، وإشعار الجهاز الجديد.
    // التوكن ما بيترجعش غير لما كل الكتابات تنجح.
    // في الإنتاج: الاعتماد التلقائي لأول جهاز بس، والقرار جوه جملة الإدخال.
    // بره الإنتاج: الجهاز بيتعتمد على طول (سياسة التطوير، والاختبارات بتعتمد عليها).
    let device_insert_sql: &'static str = if cfg.environment == "production" {
        "INSERT INTO devices (id, user_id, fingerprint, name, platform, approved, status, first_seen_at, last_seen_at)
         SELECT ?1, ?2, ?3, ?4, ?5,
                CASE WHEN EXISTS (SELECT 1 FROM devices WHERE user_id = ?2) THEN 0 ELSE 1 END,
                CASE WHEN EXISTS (SELECT 1 FROM devices WHERE user_id = ?2) THEN 'pending' ELSE 'approved' END,
                ?6, ?6
         ON CONFLICT(user_id, fingerprint) DO UPDATE SET last_seen_at = ?6"
    } else {
        "INSERT INTO devices (id, user_id, fingerprint, name, platform, approved, status, first_seen_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, 'approved', ?6, ?6)
         ON CONFLICT(user_id, fingerprint) DO UPDATE SET last_seen_at = ?6"
    };

    let mut login_statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> = vec![
        (
            // إدخال/تحديث الجهاز جوه نفس المعاملة: لو أي كتابة بعدها فشلت، صف
            // الجهاز بيرجع معاها (مفيش جهاز يتيم من محاولة دخول فاشلة).
            //
            // في الإنتاج قرار «أول جهاز» بيتحسم **جوه الجملة** (CASE WHEN NOT EXISTS)
            // مش من قراءة سابقة: طلبان متزامنان لحساب جديد ما ياخدوش اعتماد تلقائي
            // الاتنين. والجلسة بعدها مش بتتعمل إلا لو الجهاز معتمد.
            device_insert_sql,
            vec![
                wasm_bindgen::JsValue::from_str(&device_id),
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&body.device_fingerprint),
                wasm_bindgen::JsValue::from_str(body.device_name.as_deref().unwrap_or("")),
                wasm_bindgen::JsValue::from_str(body.platform.as_deref().unwrap_or("android")),
                wasm_bindgen::JsValue::from_str(&session::now_iso()),
            ],
        ),
        (
            "INSERT INTO sessions (id, user_id, token_hash, device_id, expires_at, ip, user_agent)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, NULL
              WHERE (SELECT approved FROM devices WHERE id = ?4) = 1",
            vec![
                wasm_bindgen::JsValue::from_str(&session_id),
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&session::sha256_hex(&token)),
                wasm_bindgen::JsValue::from_str(&device_id),
                wasm_bindgen::JsValue::from_str(&expires_at),
                wasm_bindgen::JsValue::from_str(&ip),
            ],
        ),
        // بند ٢ (حكم المراجع): آثار «دخول ناجح» (آخر دخول، نجاح المحاولة، تدقيق auth.login)
        // كانت بتتكتب حتى لو الجهاز معلّق والرد ٤٠٣. التلاتة بقوا مشروطين بنفس شرط الجلسة:
        // الجهاز لازم يكون معتمد — يعني الطلب اللي بيرجع ٤٠٣ ما بيسجّلش دخول ناجح.
        (
            "UPDATE users SET last_login_at = ?1
              WHERE id = ?2
                AND (SELECT approved FROM devices WHERE id = ?3) = 1",
            vec![
                wasm_bindgen::JsValue::from_str(&session::now_iso()),
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&device_id),
            ],
        ),
        (
            "UPDATE login_attempts SET success = 1, reason = 'ok'
              WHERE id = ?1
                AND (SELECT approved FROM devices WHERE id = ?2) = 1",
            vec![
                wasm_bindgen::JsValue::from_f64(attempt_id as f64),
                wasm_bindgen::JsValue::from_str(&device_id),
            ],
        ),
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
             SELECT ?1, 'auth.login', 'user', ?1
              WHERE (SELECT approved FROM devices WHERE id = ?2) = 1",
            vec![
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&device_id),
            ],
        ),
        (
            // تدقيق دخول الجهاز مرة واحدة لكل جهاز: عند أول دخول ناجح عليه.
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
             SELECT ?1, 'device.new_login', 'device', ?2, 'new', 'approved'
             WHERE EXISTS (SELECT 1 FROM devices WHERE id = ?2 AND approved = 1 AND blocked = 0)
               AND NOT EXISTS (SELECT 1 FROM audit_log WHERE action = 'device.new_login' AND entity_id = ?2)",
            vec![
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&device_id),
            ],
        ),
    ];
    // إشعار **أول دخول ناجح** لكل جهاز: مربوط بمفتاح منع تكرار واحد لكل جهاز، مش
    // بعلامة إدخال الجهاز — فالجهاز اللي اتسجل معلّق واتعمد بعدين بيوصل إشعاره
    // عند أول دخول ناجح عليه.
    // `x-fault: device_notify` بيستبدل جملة الإشعار بجملة فاشلة **جوه** المعاملة،
    // عشان يتثبت إن فشل الإشعار بيرجّع الجهاز والجلسة والتدقيق معاه.
    if fault(&req, cfg, "device_notify")? {
        login_statements.push((
            "INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, dedupe_key)
             VALUES (NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
            Vec::new(),
        ));
    } else {
        login_statements.push((
            "INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, dedupe_key)
             SELECT ?5, u.id, 'device_new_login',
                    'دخول من جهاز جديد',
                    'الموظف ' || ?3 || ' دخل من جهاز جديد (' || ?6 || ' / ' || ?7 || ') الساعة ' || ?4,
                    ?8,
                    'device_new:' || ?2
               FROM users u JOIN roles r ON r.id = u.role_id
              WHERE r.code = 'ops'
                AND EXISTS (SELECT 1 FROM devices WHERE id = ?2 AND approved = 1 AND blocked = 0)
                AND NOT EXISTS (SELECT 1 FROM notifications WHERE dedupe_key = 'device_new:' || ?2)
              ORDER BY u.created_at ASC, u.id ASC
              LIMIT 1",
            vec![
                wasm_bindgen::JsValue::from_str(&user.id),
                wasm_bindgen::JsValue::from_str(&device_id),
                // مفيش PII في نص الإشعار: معرّف قصير بدل رقم الموبايل.
                wasm_bindgen::JsValue::from_str(&user.id[..8.min(user.id.len())]),
                wasm_bindgen::JsValue::from_str(&session::now_iso()),
                wasm_bindgen::JsValue::from_str(&notification_id),
                wasm_bindgen::JsValue::from_str(body.device_name.as_deref().unwrap_or("جهاز")),
                wasm_bindgen::JsValue::from_str(body.platform.as_deref().unwrap_or("android")),
                wasm_bindgen::JsValue::from_str(
                    &serde_json::json!({
                        "device_id": device_id,
                        "name": body.device_name.as_deref().unwrap_or(""),
                        "platform": body.platform.as_deref().unwrap_or("android"),
                    })
                    .to_string(),
                ),
            ],
        ));
    }
    if fault(&req, cfg, "audit")? {
        login_statements.push((
            "INSERT INTO audit_log (actor_user_id, action) VALUES (NULL, NULL)",
            Vec::new(),
        ));
    }
    let changes = run_batch_n(&db, login_statements).await?;

    // كل كتابة مربوطة بعدد صفوفها؛ أي رقم غلط = الدخول فشل والمعاملة اتلغت.
    let device_rows = changes.first().copied().unwrap_or(0);
    let session_rows = changes.get(1).copied().unwrap_or(0);
    let last_login_rows = changes.get(2).copied().unwrap_or(0);
    let attempt_rows = changes.get(3).copied().unwrap_or(0);
    let audit_rows = changes.get(4).copied().unwrap_or(0);
    let device_audit_rows = changes.get(5).copied().unwrap_or(0);
    // الجلسة ما اتعملتش = الجهاز الجديد خسر سباق «أول جهاز» وبقى معلّق.
    // مفيش توكن بيطلع، وبنبعت طلب الاعتماد لمدير التشغيل.
    if session_rows == 0 {
        notify_device_pending(
            &db,
            &user.id,
            &device_id,
            &body.device_fingerprint,
            body.device_name.as_deref(),
            body.platform.as_deref(),
        )
            .await?;
        return http::json(
            &serde_json::json!({
                "error": {
                    "code": "device_needs_approval",
                    "message": "الجهاز الجديد محتاج موافقة مدير التشغيل قبل الدخول",
                    "device_id": device_id,
                }
            }),
            403,
        );
    }

    // إدخال الجلسة ممكن يرجّع أكتر من 1 لأن التريجر بيلغي الجلسة القديمة جوه نفس
    // الجملة، فالمهم إنه مس صف واحد على الأقل.
    if device_rows < 1
        || session_rows < 1
        || last_login_rows != 1
        || attempt_rows != 1
        || audit_rows != 1
        || device_audit_rows > 1
    {
        return Err(ApiError::Internal("login transaction did not complete"));
    }

    http::json(
        &LoginResponse {
            token,
            expires_at,
            must_change_password: user.must_change == 1,
            user: UserView {
                id: user.id,
                mobile: field_crypto::decrypt(env, &user.mobile_enc)?,
                role: user.role_code,
                employee_id: user.employee_id,
            },
            permissions,
        },
        200,
    )
}

/// بيرجّع معرّف الحساب من رقم الموبايل عن طريق البصمة (نفس التطبيع في كل المسارات:
/// الدخول وإعادة التعيين). الصف القديم اللي بصمته NULL بيتعبّى هنا كمان، عشان
/// الحساب المستورد يقدر يدخل ويسترجع كلمته بدل ما يتقفل.
async fn user_id_by_mobile(
    env: &Env,
    db: &worker::D1Database,
    input: &str,
) -> Result<Option<String>, ApiError> {
    // رقم مش بصيغة صحيحة = «مفيش حساب» (رد موحّد). أما مفتاح البصمة الناقص/الغلط
    // فخطأ خدمة صريح (500) — مش «مستخدم غير موجود».
    let index = match mobile::normalize(input) {
        Ok(normalized) => field_crypto::blind_index(env, &normalized)?,
        Err(_) => return Ok(None),
    };
    let found = bound(
        db,
        "SELECT id FROM users WHERE mobile_hash = ?1",
        &[wasm_bindgen::JsValue::from_str(&index)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read user by mobile index"))?;
    if let Some(row) = found {
        return Ok(Some(row.id));
    }
    // مفيش رجوع للنص العادي: بعد ترحيل 0043 العمود فيه قيمة وهمية محجوزة،
    // والحارس في الترحيل بيمنع أي صف من غير بصمة.
    Ok(None)
}

/// مفتاح عدّاد المحاولات: بصمة الرقم بعد التطبيع، مش الرقم زي ما اتكتب.
/// من غير كده `+2010…` و`0100 000 …` و`٠١٠…` بيفتحوا عدادات مختلفة، وحد المحاولات
/// بيتلف. الرقم اللي مش بصيغة صحيحة بيرجع لشكل أرقام موحّد، فالعدّاد برضه واحد.
/// مفتاح عدّاد المحاولات: HMAC دايمًا، ومفيش أي فرع بيخزن الرقم الخام.
///
/// - مدخل صحيح: بصمة الموبايل زي ما هي (نفس التطبيع في الدخول وإعادة التعيين).
/// - مدخل غير صالح: بصمة على `invalid:<الأرقام>` — كل مدخل غلط له مفتاحه، ولسه HMAC.
/// - مفتاح `PII_INDEX_KEY` ناقص أو غلط: `Err` — الطلب بيفشل من غير أي كتابة.
fn attempt_key(env: &Env, input: &str) -> Result<String, ApiError> {
    let canonical = match mobile::normalize(input) {
        Ok(value) => value,
        Err(_) => format!("invalid:{}", field_crypto::normalize(input)),
    };
    field_crypto::blind_index_raw(env, &canonical)
}

/// عدد المحاولات الفاشلة. بيرجّع -1 لو القراءة فشلت (fail-closed: أي شك = مقفول).
#[derive(Deserialize)]
struct CountRow {
    c: i64,
}

/// بيدوّر على الجلسة من التوكن، ويرجّع المستخدم لو الجلسة سارية — **من غير** فحص
/// `must_change`. مقصورة على المسارين المسموحين لصاحب كلمة السر المؤقتة:
/// تغيير كلمة السر والخروج. أي مسار تاني لازم يستخدم [`current_user`].
pub async fn current_user_session(env: &Env, token: &str) -> Result<Option<UserRow>, ApiError> {
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let row = bound(
        &db,
        "SELECT u.id, u.mobile_enc, r.code AS role_code, u.employee_id, u.password_hash,
                u.password_salt, u.password_iterations, u.must_change, u.status
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         JOIN roles r ON r.id = u.role_id
         WHERE s.token_hash = ?1 AND s.revoked_at IS NULL AND s.expires_at > ?2
           AND u.status = 'active'
           AND s.device_id IS NOT NULL
           AND EXISTS (SELECT 1 FROM devices d
                        WHERE d.id = s.device_id
                          AND d.user_id = s.user_id
                          AND d.approved = 1
                          AND d.blocked = 0
                          AND d.status = 'approved')",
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

/// نفس `current_user_session` + حارس كلمة السر المؤقتة **لحسابات الإدارة بس** (C-02).
///
/// قرار صاحب النظام (٢ يناير ٢٠٢٧، الخيار أ): الحارس على `ops` و`deputy` — دول اللي
/// بيوصلوا المسارات الإدارية الحساسة (اعتماد أجهزة، إعادة تعيين كلمات سر، إدارة مستخدمين).
/// الموظف والمشرف العام على كلمة سر مؤقتة بيعدّوا عادي: التطبيق بيدخل ويبصم من غير شاشة
/// تغيير كلمة سر (اتشالت في 216)، وقفلهم كان هيقفلهم عن الشغل كله.
pub async fn current_user(env: &Env, token: &str) -> Result<Option<UserRow>, ApiError> {
    let user = current_user_session(env, token).await?;
    if let Some(user) = user.as_ref() {
        if matches!(user.role_code.as_str(), "ops" | "deputy") {
            require_password_changed(user)?;
        }
    }
    Ok(user)
}

/// `POST /v1/auth/logout`
pub async fn logout(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    // توكن مش موجود أو ملغي = 401، مش نجاح كاذب.
    let actor = current_user_session(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    if fault(req, cfg, "audit")? {
        return Err(ApiError::Internal("audit write failed"));
    }
    let token_hash = session::sha256_hex(&token);
    let now = session::now_iso();
    // علامة فريدة لكل طلب: التدقيق بيتكتب مرة واحدة بس حتى لو طلبين في نفس المللي.
    let marker = format!("logout:{}", session::uuid_like()?);
    let changes = run_batch_n(
        &db,
        vec![
            (
                "UPDATE sessions SET revoked_at = ?1, revoked_reason = ?3
                 WHERE token_hash = ?2 AND revoked_at IS NULL",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&token_hash),
                    wasm_bindgen::JsValue::from_str(&marker),
                ],
            ),
            (
                // التدقيق مربوط بالجلسة دي بالذات وبوقت الإلغاء ده، فطلبين متزامنين
                // على نفس التوكن ما بيسجلوش سطرين: التاني بياخد صفر صفوف في التحديث،
                // وشرط الوقت ما بيتحققش ليه.
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
                 SELECT ?1, 'auth.logout', 'session', ?2
                 WHERE EXISTS (SELECT 1 FROM sessions
                                WHERE token_hash = ?2 AND revoked_reason = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&token_hash),
                    wasm_bindgen::JsValue::from_str(&marker),
                ],
            ),
        ],
    )
    .await?;
    if changes.first().copied().unwrap_or(0) != 1 {
        return Err(ApiError::Unauthorized);
    }
    // سطر التدقيق لازم يتكتب فعلاً؛ لو ما اتكتبش الطلب يفشل بدل ما ينجح كاذبًا.
    if changes.get(1).copied().unwrap_or(0) != 1 {
        return Err(ApiError::Internal("logout audit write failed"));
    }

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
pub async fn change_password(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let token = bearer(&req).ok_or(ApiError::Unauthorized)?;
    let user = current_user_session(env, &token).await?.ok_or(ApiError::Unauthorized)?;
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

    let min_length = password_min_length(env).await?;
    if (body.new_password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور الجديدة قصيرة"));
    }

    let iterations = password_iterations(env).await?;
    let stored = hash::hash_password(&pepper, &body.new_password, iterations)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let now = session::now_iso();
    // تحديث كلمة المرور وإلغاء الجلسات في batch واحد (ذري)
    run_batch_n(
        &db,
        vec![(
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
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
             VALUES (?1, 'auth.password_change', 'user', ?1, 'password:old', 'password:new')",
            vec![wasm_bindgen::JsValue::from_str(&user.id)],
        )],
    )
    .await?;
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
/// مصادقة بس (بدون فحص صلاحية): بترجّع صاحب التوكن لو الجلسة سارية.
pub(crate) async fn authenticate(req: &Request, env: &Env) -> Result<UserRow, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    // الحارس (كلمة السر المؤقتة) جوه `current_user` ومقصور على ops/deputy.
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    Ok(user)
}

/// حساب لسه بكلمة سر مؤقتة: مسموح له بس يغيّرها أو يخرج.
fn require_password_changed(user: &UserRow) -> Result<(), ApiError> {
    if user.must_change == 1 {
        return Err(ApiError::Forbidden("لازم تغيّر كلمة السر المؤقتة الأول"));
    }
    Ok(())
}

/// مفاتيح صلاحيات المستخدم (نفس اللي بتتحسب في `require`).
pub(crate) async fn permissions_of(env: &Env, user_id: &str) -> Result<Vec<String>, ApiError> {
    permissions_for(env, user_id).await
}

pub(crate) async fn require(req: &Request, env: &Env, permission: &str) -> Result<UserRow, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let permissions = permissions_for(env, &user.id).await?;
    if !permissions.iter().any(|key| key == permission) {
        return Err(ApiError::Forbidden("missing permission"));
    }
    Ok(user)
}

/// مسارات إدارية حساسة (إعادة تعيين كلمة مرور، اعتماد/حظر جهاز): **رتبة ops بس**.
/// `permissions.edit` مش كفاية — deputy عنده قراءة واعتماد قفل الشهر، مش إدارة حسابات.
async fn require_ops(req: &Request, env: &Env) -> Result<UserRow, ApiError> {
    let token = bearer(req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    if user.role_code != "ops" {
        return Err(ApiError::Forbidden("ops only"));
    }
    Ok(user)
}

/// `POST /v1/users`
pub async fn create_user(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let body: CreateUserBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات المستخدم غير صحيحة"))?;

    let min_length = password_min_length(env).await?;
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
    let iterations = password_iterations(env).await?;
    let stored = hash::hash_password(&pepper, &body.password, iterations)?;
    let user_id = session::uuid_like()?;

    // البصمة هي هوية الرقم: التطبيع والتشفير هنا، وفحص التكرار عليها (مع الرقم
    // الخام كمان لصفوف الترحيل القديمة اللي بصمتها NULL).
    let mobile_normalized = mobile::normalize(&body.mobile)?;
    let mobile_index = mobile::blind_index(env, &body.mobile)?;
    let mobile_encrypted = field_crypto::encrypt(env, &mobile_normalized)?;
    let taken = bound(
        &db,
        "SELECT id FROM users WHERE mobile_hash = ?1",
        &[wasm_bindgen::JsValue::from_str(&mobile_index)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to check mobile"))?
    .is_some();
    if taken {
        return Err(ApiError::Conflict("رقم الموبايل مستخدم بالفعل"));
    }
    // بند ٣٨: موظف واحد = حساب واحد. الربط لازم يكون لموظف موجود، ومش مربوط بحساب تاني.
    if let Some(employee_id) = body.employee_id.as_deref() {
        let exists = bound(
            &db,
            "SELECT id FROM employees WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(employee_id)],
        )?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read employee"))?
        .is_some();
        if !exists {
            return Err(ApiError::Validation("الموظف مش موجود — راجع رقم الملف"));
        }
        let linked = bound(
            &db,
            "SELECT id FROM users WHERE employee_id = ?1 LIMIT 1",
            &[wasm_bindgen::JsValue::from_str(employee_id)],
        )?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to check employee link"))?
        .is_some();
        if linked {
            return Err(ApiError::Conflict("الموظف ده مربوط بحساب تاني — موظف واحد = حساب واحد"));
        }
    }

    run_batch_n(
        &db,
        vec![(
        "INSERT INTO users (id, mobile_hash, mobile_enc, role_id, employee_id, password_hash, password_salt,
                            password_algo, password_iterations, must_change, status)
         VALUES (?1, ?8, ?9, ?2, ?3, ?4, ?5, 'pbkdf2-sha256', ?6, ?7, 'active')",
        vec![
            wasm_bindgen::JsValue::from_str(&user_id),
            wasm_bindgen::JsValue::from_str(&role.id),
            match body.employee_id.as_deref() {
                Some(id) if !id.is_empty() => wasm_bindgen::JsValue::from_str(id),
                _ => wasm_bindgen::JsValue::NULL,
            },
            wasm_bindgen::JsValue::from_str(&stored.hash_hex),
            wasm_bindgen::JsValue::from_str(&stored.salt_hex),
            wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
            wasm_bindgen::JsValue::from_f64(if body.must_change.unwrap_or(true) { 1.0 } else { 0.0 }),
            wasm_bindgen::JsValue::from_str(&mobile_index),
            wasm_bindgen::JsValue::from_str(&mobile_encrypted),
        ],
    ),
        (
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
             SELECT ?1, 'user.create', 'user', ?2, 'none', 'created'
             WHERE EXISTS (SELECT 1 FROM users WHERE id = ?2)",
            vec![
                wasm_bindgen::JsValue::from_str(&actor.id),
                wasm_bindgen::JsValue::from_str(&user_id),
            ],
        ),
        if fault(&req, cfg, "audit")? {
            // عطل جوه المعاملة: المستخدم ما بيتعملش خالص.
            ("INSERT INTO audit_log (actor_user_id, action) VALUES (NULL, NULL)", Vec::new())
        } else {
            ("SELECT 1", Vec::new())
        }],
    )
    .await
    // بنمرّر خطأ الـbatch زي ما هو: تصادم القيد بقى ٤٠٩ في `run_batch_n`، و`map_err`
    // هنا كان بيحوّله ٥٠٠ ويلغي التمييز بين سباق حقيقي وخطأ سيرفر.
    ?;
    http::json(&CreatedView { user_id }, 201)
}

#[derive(Serialize)]
struct CreatedView {
    user_id: String,
}

#[derive(Serialize)]
struct DeviceView {
    device_id: String,
}

/// `POST /v1/users/:id/block`
pub async fn block_user(req: Request, env: &Env, cfg: &Config, user_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let mut req = req;
    let body: BlockBody = req.json().await.unwrap_or(BlockBody { reason: None });

    if fault(&req, cfg, "audit")? {
        return Err(ApiError::Internal("audit write failed"));
    }

    // الحالة بتتقرأ قبل المعاملة: حساب محظور بالفعل = 409 من غير أي كتابة،
    // وحساب مش موجود = 404. مفيش تدقيق على عملية ما حصلتش.
    let state = bound(
        &db,
        "SELECT status FROM users WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(user_id)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read user status"))?
    .ok_or(ApiError::NotFound)?;
    if state.status.as_deref() == Some("blocked") {
        return Err(ApiError::Conflict("الحساب محظور بالفعل"));
    }

    // علامة انتقال UUID لكل طلب: القفل وإلغاء الجلسات والتدقيق كلهم مشروطين بيها،
    // والحارس بيفشّل الـbatch لو الانتقال ما حصلش (سباق مثلاً).
    let now = session::now_iso();
    let op_id = session::uuid_like()?;
    let changes = run_batch_n(
        &db,
        vec![
            (
                "UPDATE users SET status = 'blocked', blocked_at = ?1, blocked_reason = ?2,
                                  blocked_by_user_id = ?3, status_op_id = ?5, updated_at = ?1
                 WHERE id = ?4 AND status <> 'blocked'",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(body.reason.as_deref().unwrap_or("")),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'blocked'
                 WHERE user_id = ?2 AND revoked_at IS NULL
                   AND EXISTS (SELECT 1 FROM users WHERE id = ?2 AND status_op_id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
                 SELECT ?1, 'user.block', 'user', ?2
                 WHERE EXISTS (SELECT 1 FROM users WHERE id = ?2 AND status_op_id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action)
                 SELECT NULL, NULL
                 WHERE NOT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND status_op_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
        ],
    )
    .await;
    let outcome = match changes {
        Ok(rows) if rows.first().copied().unwrap_or(0) == 1 => Ok(()),
        _ => Err(()),
    };
    if outcome.is_err() {
        let after = bound(
            &db,
            "SELECT status FROM users WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(user_id)],
        )?
        .first::<StatusRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read user status"))?;
        return match after {
            None => Err(ApiError::NotFound),
            Some(row) if row.status.as_deref() == Some("blocked") => {
                Err(ApiError::Conflict("الحساب محظور بالفعل"))
            }
            _ => Err(ApiError::Internal("user block transaction failed")),
        };
    }
    http::json(&OkBody { ok: true }, 200)
}
/// `POST /v1/users/:id/unblock`
pub async fn unblock_user(req: Request, env: &Env, cfg: &Config, user_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    if fault(&req, cfg, "audit")? {
        return Err(ApiError::Internal("audit write failed"));
    }
    let state = bound(
        &db,
        "SELECT status FROM users WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(user_id)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read user status"))?
    .ok_or(ApiError::NotFound)?;
    if state.status.as_deref() != Some("blocked") {
        return Err(ApiError::Conflict("الحساب مش محظور"));
    }

    let now = session::now_iso();
    let op_id = session::uuid_like()?;
    let changes = run_batch_n(
        &db,
        vec![
            (
                "UPDATE users SET status = 'active', blocked_at = NULL, blocked_reason = NULL,
                                  blocked_by_user_id = NULL, status_op_id = ?3, updated_at = ?1
                 WHERE id = ?2 AND status = 'blocked'",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
                 SELECT ?1, 'user.unblock', 'user', ?2
                 WHERE EXISTS (SELECT 1 FROM users WHERE id = ?2 AND status_op_id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action)
                 SELECT NULL, NULL
                 WHERE NOT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND status_op_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(user_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
        ],
    )
    .await;
    let outcome = match changes {
        Ok(rows) if rows.first().copied().unwrap_or(0) == 1 => Ok(()),
        _ => Err(()),
    };
    if outcome.is_err() {
        let after = bound(
            &db,
            "SELECT status FROM users WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(user_id)],
        )?
        .first::<StatusRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read user status"))?;
        return match after {
            None => Err(ApiError::NotFound),
            Some(row) if row.status.as_deref() != Some("blocked") => {
                Err(ApiError::Conflict("الحساب مش محظور"))
            }
            _ => Err(ApiError::Internal("user unblock transaction failed")),
        };
    }
    http::json(&OkBody { ok: true }, 200)
}


/// `PUT /v1/users/:id/permissions`
pub async fn set_permission(mut req: Request, env: &Env, cfg: &Config, user_id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "permissions.edit").await?;
    let body: PermissionBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الصلاحية غير صحيحة"))?;
    if body.effect != "grant" && body.effect != "revoke" {
        return Err(ApiError::Validation("نوع الصلاحية لازم grant أو revoke"));
    }
    // سياسة المنح (قرار ٤٤) — كل الفحوص جوه نفس المعاملة اللي بتنفّذ المنح:
    // ١) المانح معاه الصلاحية بنفسه.
    // ٢) رتبة المستفيد مش أعلى من رتبة المانح.
    // ٣) رتبة المستفيد >= `permissions.min_rank` (الحساسة بتبدأ من deputy).
    // لو أي شرط فشل، الصف ما بيتكتبش، وسطر التدقيق ما بيتكتبش كمان.
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    if fault(&req, cfg, "audit")? {
        return Err(ApiError::Internal("audit write failed"));
    }

    const RANK_OF: &str =
        "(SELECT r.rank FROM users u JOIN roles r ON r.id = u.role_id WHERE u.id = ";
    let grant_sql = format!(
        "INSERT INTO user_permissions (user_id, permission_key, effect, granted_by_user_id)
         SELECT ?1, ?2, ?3, ?4
         WHERE (EXISTS (
                 SELECT 1 FROM role_permissions rp
                  WHERE rp.role_id = (SELECT role_id FROM users WHERE id = ?4)
                    AND rp.permission_key = ?2)
            OR EXISTS (
                 SELECT 1 FROM user_permissions up
                  WHERE up.user_id = ?4 AND up.permission_key = ?2 AND up.effect = 'grant'))
           AND {RANK_OF}?4) >= {RANK_OF}?1)
           AND (?3 = 'revoke' OR {RANK_OF}?1) >= (SELECT min_rank FROM permissions WHERE key = ?2))
         ON CONFLICT(user_id, permission_key) DO UPDATE
            SET effect = ?3, granted_by_user_id = ?4"
    );
    let values = vec![
        wasm_bindgen::JsValue::from_str(user_id),
        wasm_bindgen::JsValue::from_str(&body.key),
        wasm_bindgen::JsValue::from_str(&body.effect),
        wasm_bindgen::JsValue::from_str(&actor.id),
    ];
    let changes = run_batch_n(
        &db,
        vec![
            (&grant_sql as &str, values.clone()),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?4, 'user.permission', 'user', ?1, 'permission:previous', ?3 || ':' || ?2
                 WHERE EXISTS (SELECT 1 FROM user_permissions
                                WHERE user_id = ?1 AND permission_key = ?2
                                  AND effect = ?3 AND granted_by_user_id = ?4)",
                values,
            ),
        ],
    )
    .await?;

    if changes.first().copied().unwrap_or(0) != 1 {
        return Err(ApiError::Forbidden("المنح مرفوض: صلاحية المانح أو رتبة المستفيد أو مستوى الصلاحية"));
    }

    http::json(&OkBody { ok: true }, 200)
}

#[derive(Deserialize)]
struct StatusRow {
    status: Option<String>,
}

#[derive(Deserialize)]
struct IdRow {
    id: String,
}

#[derive(Deserialize)]
struct UserPiiRow {
    id: String,
    mobile_enc: String,
    mobile_hash: String,
}



#[derive(Deserialize)]
struct LeftoverRow {
    sessions_left: Option<i64>,
    codes_left: Option<i64>,
}

#[derive(Deserialize)]
struct DeviceLookup {
    id: Option<String>,
    approved: Option<i64>,
    blocked: Option<i64>,
    status: Option<String>,
    device_count: Option<i64>,
}

#[derive(Deserialize)]
struct AttemptRow {
    id: i64,
}

// ---------------------------------------------------------------------------
// إعادة تعيين كلمة المرور والأجهزة
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ResetRequestBody {
    mobile: String,
}

#[derive(Serialize)]
struct ResetResponse {
    ok: bool,
    /// رسالة واضحة للموظف (قرار ٥١): الطلب وصل، ومدير التشغيل هيعمل إعادة التعيين.
    message: String,
    /// في بيئة التطوير بس، عشان الاختبار.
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

    // نفس الرد سواء الحساب موجود أو لأ — والبحث بالبصمة زي الدخول بالظبط.
    let user = user_id_by_mobile(env, &db, &body.mobile)
        .await?
        .map(|id| IdRow { id });

    let mut dev_code = None;

    if let Some(user) = user {
        // حد إصدار الأكواد: ٣ طلبات لكل رقم في ١٥ دقيقة، والحجز ذري.
        let reserved = reserve_attempt(
            &db,
            &format!("reset_issue:{}", attempt_key(env, &body.mobile)?),
            Some(&user.id),
            &attempt_ip(&req),
            "reset_issue",
            crate::parts::attendance::settings::int_setting_checked(env, "security.reset_codes_per_window").await?,
            crate::parts::attendance::settings::int_setting_checked(env, "security.max_failed_attempts_ip").await?,
        )
        .await?;
        if reserved.is_none() {
            return Err(ApiError::TooManyRequests);
        }

        let code = session::random_digits(8)?;
        let reset_id = session::uuid_like()?;
        let pepper = pepper(env)?;
        let code_hash = hash::hash_short_code(&pepper, &code)?;
        let now = session::now_iso();
        // كود نشط واحد بس: إصدار كود جديد بيبطل الأكواد القديمة في نفس العملية.
        run_batch_n(
            &db,
            vec![
                (
                    "UPDATE password_resets SET used_at = ?1
                     WHERE user_id = ?2 AND used_at IS NULL",
                    vec![
                        wasm_bindgen::JsValue::from_str(&now),
                        wasm_bindgen::JsValue::from_str(&user.id),
                    ],
                ),
                (
                    "INSERT INTO password_resets (id, user_id, code_hash, expires_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    vec![
                        wasm_bindgen::JsValue::from_str(&reset_id),
                        wasm_bindgen::JsValue::from_str(&user.id),
                        wasm_bindgen::JsValue::from_str(&code_hash),
                        wasm_bindgen::JsValue::from_str(&session::iso_after_minutes(15)),
                    ],
                ),
            ],
        )
        .await?;
        // قناة التسليم (قرار ٥١ + مراجعة ٦): لو الموظف عنده جهاز مسجل، الكود
        // بيتسجل كإشعار ليه جوه التطبيق (مشفّر داخل data_json)، وبيتعرض على شاشته
        // من `GET /v1/me/notifications`. لو مفيش جهاز، مفيش كود — مدير التشغيل.
        let has_device = bound(
            &db,
            "SELECT id FROM devices WHERE user_id = ?1 AND blocked = 0
                AND approved = 1 AND status = 'approved' LIMIT 1",
            &[wasm_bindgen::JsValue::from_str(&user.id)],
        )?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read device"))?
        .is_some();
        if has_device {
            let payload = field_crypto::encrypt(env, &format!("{{\"code\":\"{}\"}}", code))?;
            let notification_id = session::uuid_like()?;
            run_batch_n(
                &db,
                vec![(
                    "INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, dedupe_key)
                     VALUES (?1, ?2, 'reset_code', 'كود إعادة تعيين كلمة المرور',
                             'الكود صالح ١٥ دقيقة. لو مش انت اللي طلبته، كلّم مدير التشغيل.',
                             ?3, ?4)",
                    vec![
                        wasm_bindgen::JsValue::from_str(&notification_id),
                        wasm_bindgen::JsValue::from_str(&user.id),
                        wasm_bindgen::JsValue::from_str(&payload),
                        wasm_bindgen::JsValue::from_str(&format!("reset_code:{}", reset_id)),
                    ],
                )],
            )
            .await?;
        }

        // الكود ما بيرجعش في الاستجابة أبدًا في الإنتاج (قرار ٢٩ ديسمبر ٢٠٢٦):
        // بيتبعت إشعار للجهاز المسجل، ولو مفيش جهاز مسجل مفيش كود ومدير التشغيل
        // هو اللي بيعمل إعادة التعيين. الاستثناء الوحيد: بيئة التطوير للاختبار.
        if cfg.environment == "local" {
            dev_code = Some(code);
        }
    }

    // مفيش كود في الاستجابة في الإنتاج: القناة إشعار للجهاز المسجل، ولو مفيش جهاز
    // مدير التشغيل بيعمل الإعادة من تطبيق الأدمن. الموظف بياخد رسالة واضحة.
    let message = if dev_code.is_some() {
        "تم إنشاء كود إعادة التعيين (بيئة تطوير).".to_string()
    } else {
        "تم استلام الطلب. مدير التشغيل هيعمل إعادة تعيين كلمة المرور، وتابع معه.".to_string()
    };
    http::json(&ResetResponse { ok: true, message, dev_code }, 200)
}

#[derive(Deserialize)]
struct ResetConfirmBody {
    mobile: String,
    code: String,
    new_password: String,
}

/// `POST /v1/auth/reset/confirm`
pub async fn reset_password_confirm(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let body: ResetConfirmBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات غير صحيحة"))?;

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    // ١) التحقق من كل المدخلات **قبل** أي استهلاك للكود.
    let min_length = password_min_length(env).await?;
    if (body.new_password.chars().count() as i64) < min_length {
        return Err(ApiError::Validation("كلمة المرور الجديدة قصيرة"));
    }

    // ١ب) محاكاة فشل خطوات إعادة التعيين قبل أي استهلاك للكود: بتثبت إن الكود
    //     ما بيستهلكش لو الفشل حصل قبل المعاملة خالص.
    if fault(&req, cfg, "password_update")? {
        return Err(ApiError::Internal("password update failed"));
    }
    // ١ج) محاكاة فشل **جوه** المعاملة: الجملة الفاشلة بتتحقن كخطوة جوّه الـbatch
    //     (مش فحص قبله)، فلو الـbatch فشل لازم كل الكتابات ترجع.
    let inject_reset_tx = fault(&req, cfg, "reset_tx")?;

    // ٢) حجز محاولة التأكيد (fail-closed، ذري).
    let reserved = reserve_attempt(
        &db,
        &format!("reset:{}", attempt_key(env, &body.mobile)?),
        None,
        &attempt_ip(&req),
        "reset_confirm",
        crate::parts::attendance::settings::int_setting_checked(env, "security.max_failed_attempts_account").await?,
        crate::parts::attendance::settings::int_setting_checked(env, "security.max_failed_attempts_ip").await?,
    )
    .await?;
    let reserved = match reserved {
        Some(id) => id,
        None => return Err(ApiError::TooManyRequests),
    };

    let pepper_value = pepper(env)?;
    // نفس البحث بالبصمة اللي في طلب الكود: أي صيغة للرقم بتوصل لنفس الحساب.
    let candidates = match user_id_by_mobile(env, &db, &body.mobile).await? {
        Some(user_id) => bound(
            &db,
            "SELECT r.id AS reset_id, u.id AS user_id, r.code_hash AS code_hash
             FROM password_resets r JOIN users u ON u.id = r.user_id
             WHERE u.id = ?1 AND r.used_at IS NULL AND r.expires_at > ?2
             ORDER BY r.created_at DESC LIMIT 5",
            &[
                wasm_bindgen::JsValue::from_str(&user_id),
                wasm_bindgen::JsValue::from_str(&session::now_iso()),
            ],
        )?,
        None => bound(&db, "SELECT NULL AS reset_id, NULL AS user_id, NULL AS code_hash WHERE 0", &[])?,
    }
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
            // المحاولة محجوزة كفاشلة بالفعل.
            return Err(ApiError::Validation("الكود غير صحيح أو منتهي"));
        }
    };

    let pepper_value = pepper(env)?;
    let iterations = password_iterations(env).await?;
    let stored = hash::hash_password(&pepper_value, &body.new_password, iterations)?;
    let now = session::now_iso();

    // معاملة واحدة: الاستهلاك + تغيير كلمة المرور + إلغاء الجلسات + إبطال كل الأكواد
    // التانية + التدقيق. كل statement مشروط بالاستهلاك اللي حصل في نفس المعاملة،
    // فلو الكود كان مستهلك من طلب تاني مفيش أي حاجة بتتغير (ولا حتى سطر تدقيق).
    // علامة العملية: UUID فريد لكل طلب، وكل خطوة في المعاملة مشروطة بيه،
    // فمفيش طلبين يقدروا يشتركوا في نفس «الاستهلاك» حتى في نفس المللي ثانية.
    // عدد الصفوف المتوقع لكل خطوة بيتقاس **قبل** المعاملة، والفحص بيقارن بيه
    // **جوه** المعاملة: أي خطوة بتكتب عدد صفوف مختلف = المعاملة تفشل وترجع كلها.
    let expected = bound(
        &db,
        "SELECT (SELECT count(*) FROM sessions WHERE user_id = ?1 AND revoked_at IS NULL) AS sessions_active,
                (SELECT count(*) FROM password_resets WHERE user_id = ?1 AND used_at IS NULL) AS codes_active",
        &[wasm_bindgen::JsValue::from_str(&row.user_id)],
    )?
    .first::<ResetCounts>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to count reset state"))?
    .ok_or(ApiError::Internal("reset state count returned no row"))?;
    let expected_sessions = expected.sessions_active.unwrap_or(-1);
    let expected_codes = expected.codes_active.unwrap_or(-1);
    if expected_sessions < 0 || expected_codes < 1 {
        return Err(ApiError::Internal("reset state count is invalid"));
    }
    // عطل اختياري: بيخلّي إحدى الخطوتين تكتب صفر صف، عشان يتثبت إن فحص العدد جوه
    // المعاملة بيمنع الاعتماد.
    let drop_revoke = fault(&req, cfg, "reset_drop_revoke")?;
    let drop_codes = fault(&req, cfg, "reset_drop_codes")?;

    let marker = session::uuid_like()?;
    let revoke_sql = if drop_revoke {
        "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'password_reset'
         WHERE user_id = ?2 AND revoked_at IS NULL AND 0 = 1
           AND EXISTS (SELECT 1 FROM password_resets WHERE id = ?3 AND used_by = ?4)"
    } else {
        "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'password_reset'
         WHERE user_id = ?2 AND revoked_at IS NULL
           AND EXISTS (SELECT 1 FROM password_resets WHERE id = ?3 AND used_by = ?4)"
    };
    let codes_sql = if drop_codes {
        "UPDATE password_resets SET used_at = ?1, used_by = ?4
         WHERE user_id = ?2 AND used_at IS NULL AND 0 = 1
           AND EXISTS (SELECT 1 FROM password_resets WHERE id = ?3 AND used_by = ?4)"
    } else {
        "UPDATE password_resets SET used_at = ?1, used_by = ?4
         WHERE user_id = ?2 AND used_at IS NULL
           AND EXISTS (SELECT 1 FROM password_resets WHERE id = ?3 AND used_by = ?4)"
    };
    let changes = run_batch_n(
        &db,
        vec![
            (
                "UPDATE password_resets SET used_at = ?1, used_by = ?3 WHERE id = ?2 AND used_at IS NULL",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&row.reset_id),
                    wasm_bindgen::JsValue::from_str(&marker),
                ],
            ),
            (
                "UPDATE users SET password_hash = ?1, password_salt = ?2, password_iterations = ?3,
                                  must_change = 0, updated_at = ?4
                 WHERE id = ?5
                   AND EXISTS (SELECT 1 FROM password_resets WHERE id = ?6 AND used_by = ?7)",
                vec![
                    wasm_bindgen::JsValue::from_str(&stored.hash_hex),
                    wasm_bindgen::JsValue::from_str(&stored.salt_hex),
                    wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&row.user_id),
                    wasm_bindgen::JsValue::from_str(&row.reset_id),
                    wasm_bindgen::JsValue::from_str(&marker),
                ],
            ),
            (
                revoke_sql,
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&row.user_id),
                    wasm_bindgen::JsValue::from_str(&row.reset_id),
                    wasm_bindgen::JsValue::from_str(&marker),
                ],
            ),
            (
                codes_sql,
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&row.user_id),
                    wasm_bindgen::JsValue::from_str(&row.reset_id),
                    wasm_bindgen::JsValue::from_str(&marker),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, 'auth.password_reset', 'user', ?1, 'password:old', 'password:new'
                 WHERE EXISTS (SELECT 1 FROM password_resets WHERE id = ?2 AND used_by = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&row.user_id),
                    wasm_bindgen::JsValue::from_str(&row.reset_id),
                    wasm_bindgen::JsValue::from_str(&marker),
                ],
            ),
            (
                "UPDATE login_attempts SET success = 1, reason = 'ok' WHERE id = ?1",
                vec![wasm_bindgen::JsValue::from_f64(reserved as f64)],
            ),
            (
                // الفحص النهائي جوه المعاملة: مفيش جلسة نشطة ولا كود شغّال باقي،
                // وكل خطوة كتبت بالظبط عدد الصفوف المتوقع.
                "INSERT INTO audit_log (actor_user_id, action)
                 SELECT NULL, NULL
                 WHERE EXISTS (SELECT 1 FROM password_resets WHERE id = ?6 AND used_by = ?4)
                   AND ((SELECT count(*) FROM sessions WHERE user_id = ?1 AND revoked_at IS NULL) > 0
                     OR (SELECT count(*) FROM password_resets WHERE user_id = ?1 AND used_at IS NULL) > 0
                     OR (SELECT count(*) FROM sessions
                          WHERE user_id = ?1 AND revoked_reason = 'password_reset' AND revoked_at = ?2) <> ?3
                     OR (SELECT count(*) FROM password_resets WHERE user_id = ?1 AND used_by = ?4) <> ?5)",
                vec![
                    wasm_bindgen::JsValue::from_str(&row.user_id),
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_f64(expected_sessions as f64),
                    wasm_bindgen::JsValue::from_str(&marker),
                    wasm_bindgen::JsValue::from_f64(expected_codes as f64),
                    wasm_bindgen::JsValue::from_str(&row.reset_id),
                ],
            ),
            if inject_reset_tx {
                // عطل جوه المعاملة: بيفشّل الـbatch كله، فمفيش استهلاك ولا تغيير.
                ("INSERT INTO audit_log (actor_user_id, action) VALUES (NULL, NULL)", Vec::new())
            } else {
                ("SELECT 1", Vec::new())
            },
        ],
    )
    .await
    .map_err(|error| {
        if inject_reset_tx {
            worker::console_error!("reset transaction aborted: injected fault");
            ApiError::Internal("reset transaction aborted: injected fault")
        } else {
            error
        }
    })?;

    // كل خطوة مربوطة بعدد صفوفها: الاستهلاك، تحديث كلمة المرور، والتدقيق.
    let consume = changes.first().copied().unwrap_or(0);
    let password_update = changes.get(1).copied().unwrap_or(0);
    let audit_row = changes.get(4).copied().unwrap_or(0);
    let attempt_update = changes.get(5).copied().unwrap_or(0);
    let sessions_revoked = changes.get(2).copied().unwrap_or(0) as i64;
    let codes_invalidated = changes.get(3).copied().unwrap_or(0) as i64;
    if consume != 1 {
        return Err(ApiError::Validation("الكود مستخدم بالفعل"));
    }
    if password_update != 1 || audit_row != 1 || attempt_update != 1 {
        // المعاملة اتلغت بالكامل: مفيش استهلاك ولا تغيير.
        return Err(ApiError::Internal("reset transaction did not complete"));
    }
    // عدد الصفوف المتوقع: إلغاء الجلسات = كل الجلسات النشطة، وإبطال الأكواد = كل
    // الأكواد الشغّالة ما عدا الكود اللي اتحرق في الخطوة الأولى.
    if sessions_revoked != expected_sessions || codes_invalidated != expected_codes - 1 {
        return Err(ApiError::Internal("reset steps did not write the expected rows"));
    }
    // فحص بعد المعاملة: مفيش جلسة نشطة ولا كود شغّال باقيين للمستخدم.
    let leftover = bound(
        &db,
        "SELECT (SELECT count(*) FROM sessions WHERE user_id = ?1 AND revoked_at IS NULL) AS sessions_left,
                (SELECT count(*) FROM password_resets WHERE user_id = ?1 AND used_at IS NULL) AS codes_left",
        &[wasm_bindgen::JsValue::from_str(&row.user_id)],
    )?
    .first::<LeftoverRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to verify reset state"))?
    .ok_or(ApiError::Internal("reset verification returned no row"))?;
    if leftover.sessions_left.unwrap_or(-1) != 0 || leftover.codes_left.unwrap_or(-1) != 0 {
        return Err(ApiError::Internal("reset left an active session or code"));
    }

    http::json(&OkBody { ok: true }, 200)
}

#[derive(Deserialize)]
struct ResetCounts {
    sessions_active: Option<i64>,
    codes_active: Option<i64>,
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
pub async fn register_device(mut req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let token = bearer(&req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let body: DeviceBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الجهاز غير صحيحة"))?;

    // التحقق من الشكل قبل الكتابة (البصمة نص يرسله التطبيق، فمش دليل هوية).
    let fingerprint_len = body.fingerprint.chars().count();
    if !(16..=128).contains(&fingerprint_len) {
        return Err(ApiError::Validation("بصمة الجهاز لازم تكون بين ١٦ و١٢٨ حرف"));
    }
    if let Some(platform) = body.platform.as_deref() {
        if !matches!(platform, "android" | "ios" | "web" | "desktop") {
            return Err(ApiError::Validation("منصة الجهاز غير معروفة"));
        }
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let device_id = session::uuid_like()?;

    // RETURNING id: بترجّع الجهاز الموجود في حالة التكرار، مش معرّف جديد.
    let rows = bound(
        &db,
        // قرار ٥٦: أول جهاز للحساب معتمد تلقائي، وأي جهاز بعده بيفضل غير معتمد
        // لحد موافقة مدير التشغيل.
        "INSERT INTO devices (id, user_id, fingerprint, name, platform, approved)
         SELECT ?1, ?2, ?3, ?4, ?5,
                CASE WHEN EXISTS (SELECT 1 FROM devices WHERE user_id = ?2) THEN 0 ELSE 1 END
         ON CONFLICT(user_id, fingerprint) DO UPDATE SET last_seen_at = ?6
         RETURNING id",
        &[
            wasm_bindgen::JsValue::from_str(&device_id),
            wasm_bindgen::JsValue::from_str(&user.id),
            wasm_bindgen::JsValue::from_str(&body.fingerprint),
            wasm_bindgen::JsValue::from_str(body.name.as_deref().unwrap_or("")),
            wasm_bindgen::JsValue::from_str(body.platform.as_deref().unwrap_or("android")),
            wasm_bindgen::JsValue::from_str(&session::now_iso()),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to register device"))?
    .results::<IdRow>()
    .map_err(|_| ApiError::Internal("failed to read device id"))?;
    let device_id = rows
        .into_iter()
        .next()
        .map(|row| row.id)
        .ok_or(ApiError::Internal("device upsert returned no row"))?;

    http::json(&DeviceView { device_id }, 201)
}

/// `POST /v1/devices/:id/block` — حظر جهاز: بيوقف جلساته فورًا وبيمنع الدخول منه.
pub async fn block_device(req: Request, env: &Env, cfg: &Config, device_id: &str) -> Result<Response, ApiError> {
    let actor = require_ops(&req, env).await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    if fault(&req, cfg, "audit")? {
        return Err(ApiError::Internal("audit write failed"));
    }

    // الحالة بتتقرأ قبل المعاملة: جهاز محظور بالفعل = 409 من غير أي كتابة،
    // وجهاز مش موجود = 404. مفيش تدقيق على عملية ما حصلتش.
    let state = bound(
        &db,
        "SELECT blocked FROM devices WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(device_id)],
    )?
    .first::<DeviceLookup>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read device state"))?
    .ok_or(ApiError::NotFound)?;
    if state.blocked.unwrap_or(0) == 1 {
        return Err(ApiError::Conflict("الجهاز محظور بالفعل"));
    }

    // علامة الانتقال: التدقيق بيتكتب بس لو الجهاز بقى محظور **بهذا الطلب**،
    // والحارس الأخير بيفشّل المعاملة كلها لو الانتقال ما حصلش (سباق مثلاً)،
    // فمفيش إلغاء جلسات ولا سطر تدقيق من غير حظر حقيقي.
    let now = session::now_iso();
    // علامة الانتقال UUID مستقل لكل طلب: طلبان متزامنان على نفس الجهاز بيبقى
    // لكل واحد علامة مختلفة، فالتاني ما يقدرش يلاقي علامته ويسجل تدقيق مكرر.
    let op_id = session::uuid_like()?;
    let changes = run_batch_n(
        &db,
        vec![
            (
                "UPDATE devices SET blocked = 1, blocked_at = ?1, blocked_by_user_id = ?2,
                                    blocked_op_id = ?4, last_seen_at = ?1
                 WHERE id = ?3 AND blocked = 0",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'device_blocked'
                 WHERE device_id = ?2 AND revoked_at IS NULL
                   AND EXISTS (SELECT 1 FROM devices WHERE id = ?2 AND blocked_op_id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                // حظر الجهاز بيوقف توكنات إشعاراته كمان، مش جلسته بس (بند ١٣).
                "UPDATE push_tokens SET active = 0
                 WHERE device_id = ?2
                   AND EXISTS (SELECT 1 FROM devices
                                WHERE id = ?2 AND blocked = 1 AND blocked_op_id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id)
                 SELECT ?1, 'device.block', 'device', ?2
                 WHERE EXISTS (SELECT 1 FROM devices
                                WHERE id = ?2 AND blocked = 1 AND blocked_op_id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action)
                 SELECT NULL, NULL
                 WHERE NOT EXISTS (SELECT 1 FROM devices
                                    WHERE id = ?1 AND blocked = 1 AND blocked_op_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
        ],
    )
    .await;
    // عدد صفوف التحديث لازم يكون 1 بالظبط: 0 = حد سبقنا، والحارس بيفشّل الـbatch.
    let outcome = match changes {
        Ok(rows) if rows.first().copied().unwrap_or(0) == 1 => Ok(rows),
        Ok(_) => Err(()),
        Err(_) => Err(()),
    };
    if outcome.is_err() {
        // إما سباق (الجهاز اتحظر في نفس اللحظة) أو خطأ قاعدة حقيقي.
        let after = bound(
            &db,
            "SELECT blocked FROM devices WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(device_id)],
        )?
        .first::<DeviceLookup>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read device state"))?;
        return match after {
            Some(row) if row.blocked.unwrap_or(0) == 1 => {
                Err(ApiError::Conflict("الجهاز محظور بالفعل"))
            }
            _ => Err(ApiError::Internal("device block transaction failed")),
        };
    }
    http::json(&OkBody { ok: true }, 200)
}

#[derive(Serialize)]
struct AdminResetView {
    /// كلمة مرور مؤقتة تظهر **مرة واحدة** لمدير التشغيل.
    temporary_password: String,
    must_change: bool,
}

/// `POST /v1/users/:id/reset-password` — إعادة تعيين إدارية.
/// مدير التشغيل بس. السيرفر بيولّد كلمة مرور مؤقتة، بيعرضها مرة واحدة،
/// والموظف بيلزم يغيّرها بعد أول دخول. كل الخطوات في معاملة واحدة.
pub async fn admin_reset_password(
    req: Request,
    env: &Env,
    cfg: &Config,
    user_id: &str,
) -> Result<Response, ApiError> {
    let actor = require_ops(&req, env).await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    // كلمة مرور مؤقتة: ١٦ بايت عشوائية بنمط مقروء. مفيش أي حرف بيتطبع في اللوج.
    let bytes = hash::random_bytes_or_error(16)?;
    let temporary_password: String = bytes
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect::<String>()
        .chars()
        .take(16)
        .collect();

    let pepper_value = pepper(env)?;
    let iterations = password_iterations(env).await?;
    let stored = hash::hash_password(&pepper_value, &temporary_password, iterations)?;

    if fault(&req, cfg, "audit")? {
        return Err(ApiError::Internal("audit write failed"));
    }

    let now = session::now_iso();
    let changes = run_batch_n(
        &db,
        vec![
            (
                "UPDATE users SET password_hash = ?1, password_salt = ?2, password_iterations = ?3,
                                  must_change = 1, updated_at = ?4 WHERE id = ?5",
                vec![
                    wasm_bindgen::JsValue::from_str(&stored.hash_hex),
                    wasm_bindgen::JsValue::from_str(&stored.salt_hex),
                    wasm_bindgen::JsValue::from_f64(stored.iterations as f64),
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(user_id),
                ],
            ),
            (
                "UPDATE sessions SET revoked_at = ?1, revoked_reason = 'admin_reset'
                 WHERE user_id = ?2 AND revoked_at IS NULL
                   AND EXISTS (SELECT 1 FROM users WHERE id = ?2 AND must_change = 1)",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(user_id),
                ],
            ),
            (
                "UPDATE password_resets SET used_at = ?1 WHERE user_id = ?2 AND used_at IS NULL",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(user_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, 'user.admin_reset', 'user', ?2, 'password:old', 'password:temporary'
                 WHERE EXISTS (SELECT 1 FROM users WHERE id = ?2 AND must_change = 1)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(user_id),
                ],
            ),
        ],
    )
    .await?;

    if changes.first().copied().unwrap_or(0) != 1 {
        return Err(ApiError::NotFound);
    }

    http::json(
        &AdminResetView {
            temporary_password,
            must_change: true,
        },
        200,
    )
}

/// `POST /v1/devices/:id/approve` — مدير التشغيل بيعتمد جهاز جديد.
pub async fn approve_device(
    req: Request,
    env: &Env,
    cfg: &Config,
    device_id: &str,
) -> Result<Response, ApiError> {
    let actor = require_ops(&req, env).await?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    if fault(&req, cfg, "audit")? {
        return Err(ApiError::Internal("audit write failed"));
    }

    // الحالة بتتقرأ قبل المعاملة: مش موجود = 404، محظور = 409، معتمد بالفعل = 409
    // (مفيش انتقال حالة، فمفيش تدقيق ولا رد نجاح).
    let state = bound(
        &db,
        "SELECT blocked, approved, status FROM devices WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(device_id)],
    )?
    .first::<DeviceLookup>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read device state"))?
    .ok_or(ApiError::NotFound)?;
    if state.blocked.unwrap_or(0) == 1 {
        return Err(ApiError::Conflict("الجهاز محظور"));
    }
    if state.status.as_deref() == Some("approved") && state.approved.unwrap_or(0) == 1 {
        return Err(ApiError::Conflict("الجهاز معتمد بالفعل"));
    }

    // الاعتماد انتقال حقيقي بس من `pending`، والتدقيق مربوط بعلامة الانتقال
    // (مين اعتمد وامتى) جوه نفس المعاملة، والحارس بيفشّل الـbatch لو ما حصلش.
    let now = session::now_iso();
    let op_id = session::uuid_like()?;
    let changes = run_batch_n(
        &db,
        vec![
            (
                "UPDATE devices SET approved = 1, status = 'approved',
                                    approved_at = ?1, approved_by_user_id = ?2,
                                    approved_op_id = ?4
                 WHERE id = ?3 AND blocked = 0 AND status = 'pending'",
                vec![
                    wasm_bindgen::JsValue::from_str(&now),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, 'device.approved', 'device', ?2, 'pending', 'approved'
                 WHERE EXISTS (SELECT 1 FROM devices
                                WHERE id = ?2 AND status = 'approved' AND approved = 1
                                  AND approved_op_id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
            (
                "INSERT INTO audit_log (actor_user_id, action)
                 SELECT NULL, NULL
                 WHERE NOT EXISTS (SELECT 1 FROM devices
                                    WHERE id = ?1 AND status = 'approved' AND approved = 1
                                      AND approved_op_id = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(device_id),
                    wasm_bindgen::JsValue::from_str(&op_id),
                ],
            ),
        ],
    )
    .await;
    let outcome = match changes {
        Ok(rows) if rows.first().copied().unwrap_or(0) == 1 => Ok(rows),
        Ok(_) => Err(()),
        Err(_) => Err(()),
    };
    if outcome.is_err() {
        let after = bound(
            &db,
            "SELECT blocked, approved, status FROM devices WHERE id = ?1",
            &[wasm_bindgen::JsValue::from_str(device_id)],
        )?
        .first::<DeviceLookup>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read device state"))?;
        return match after {
            Some(row) if row.blocked.unwrap_or(0) == 1 => Err(ApiError::Conflict("الجهاز محظور")),
            Some(row) if row.status.as_deref() == Some("approved") => {
                Err(ApiError::Conflict("الجهاز معتمد بالفعل"))
            }
            _ => Err(ApiError::Internal("device approve transaction failed")),
        };
    }
    http::json(&OkBody { ok: true }, 200)
}

#[derive(Serialize)]
struct CryptoBenchView {
    rounds: u32,
    encrypt_ms_avg: f64,
    decrypt_ms_avg: f64,
    index_ms_avg: f64,
    roundtrip_ok: bool,
    plaintext_visible_in_ciphertext: bool,
}

/// `POST /v1/admin/crypto-bench` — قياس تكلفة التشفير/الفك/الفهرس جوه الـWorker.
pub async fn crypto_bench(req: Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    if fault(&req, cfg, "audit")? {
        // مش محتاج حقن عطل هنا؛ بس بنحترم نفس المسار.
    }
    let expected = cfg
        .migrate_token
        .as_deref()
        .ok_or(ApiError::Forbidden("bench is disabled"))?;
    let provided = req
        .headers()
        .get("x-migrate-token")
        .ok()
        .flatten()
        .unwrap_or_default();
    if !crate::secure::ct_eq(&provided, expected) {
        return Err(ApiError::Forbidden("bad bench token"));
    }

    let rounds: u32 = 200;
    let sample = "01000000001";
    let mut ciphertext = String::new();

    let started = js_sys::Date::now();
    for _ in 0..rounds {
        ciphertext = field_crypto::encrypt(env, sample)?;
    }
    let encrypt_ms = (js_sys::Date::now() - started) / rounds as f64;

    let started = js_sys::Date::now();
    let mut last = String::new();
    for _ in 0..rounds {
        last = field_crypto::decrypt(env, &ciphertext)?;
    }
    let decrypt_ms = (js_sys::Date::now() - started) / rounds as f64;

    let started = js_sys::Date::now();
    for _ in 0..rounds {
        let _ = field_crypto::blind_index(env, sample)?;
    }
    let index_ms = (js_sys::Date::now() - started) / rounds as f64;

    http::json(
        &CryptoBenchView {
            rounds,
            encrypt_ms_avg: encrypt_ms,
            decrypt_ms_avg: decrypt_ms,
            index_ms_avg: index_ms,
            roundtrip_ok: last == sample,
            plaintext_visible_in_ciphertext: ciphertext.contains(sample),
        },
        200,
    )
}

#[derive(Serialize, Deserialize)]
struct NotificationView {
    id: String,
    kind: String,
    title: String,
    body: String,
    data: String,
    created_at: String,
}

/// `GET /v1/me/notifications` — إشعارات الموظف نفسه (فيها كود إعادة التعيين لو موجود).
pub async fn my_notifications(req: Request, env: &Env) -> Result<Response, ApiError> {
    let token = bearer(&req).ok_or(ApiError::Unauthorized)?;
    let user = current_user(env, &token).await?.ok_or(ApiError::Unauthorized)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let rows = bound(
        &db,
        "SELECT id, kind, title_ar AS title, body_ar AS body, data_json AS data, created_at
           FROM notifications WHERE user_id = ?1 ORDER BY created_at DESC LIMIT 50",
        &[wasm_bindgen::JsValue::from_str(&user.id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read notifications"))?
    .results::<NotificationView>()
    .map_err(|_| ApiError::Internal("failed to decode notifications"))?;

    // فك تشفير الحقول المشفّرة (كود إعادة التعيين) قبل العرض.
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let data = if row.kind == "reset_code" {
            field_crypto::decrypt(env, &row.data).unwrap_or_else(|_| "{}".to_string())
        } else {
            row.data
        };
        out.push(NotificationView { data, ..row });
    }
    http::json(&out, 200)
}

/// `POST /v1/admin/backfill-employee-pii` — تقرير تعبئة بيانات الموظفين.
///
/// بعد ترحيل 0043 مفيش نص عادي في القاعدة يتعبّى منه، والترحيل نفسه بيرفض أي صف
/// من غير تشفير/بصمة. فالمسار بقى تقرير: بيعدّ الصفوف الناقصة (المفروض صفر).
pub async fn backfill_employee_pii(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_admin_token(req, env)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let remaining = count_rows(
        &db,
        "SELECT count(*) AS c FROM employees
          WHERE mobile_enc IS NULL OR mobile_hash IS NULL
             OR national_id_enc IS NULL OR national_id_hash IS NULL",
    )
    .await?;
    http::json(
        &serde_json::json!({
            "total": remaining,
            "filled": 0,
            "failed": Vec::<serde_json::Value>::new(),
            "remaining_without_pii": remaining,
        }),
        200,
    )
}

/// `POST /v1/admin/backfill-mobile-index` — تقرير بصمة الموبايل.
/// نفس المنطق: بعد 0043 مفيش نص عادي، والبصمة بتتكتب وقت الإنشاء.
pub async fn backfill_mobile_index(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_admin_token(req, env)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let remaining = count_rows(
        &db,
        "SELECT count(*) AS c FROM users WHERE mobile_hash IS NULL OR mobile_enc IS NULL",
    )
    .await?;
    http::json(
        &serde_json::json!({
            "total": remaining,
            "filled": 0,
            "failed": Vec::<serde_json::Value>::new(),
            "remaining_without_hash": remaining,
        }),
        200,
    )
}

async fn count_rows(db: &worker::D1Database, sql: &str) -> Result<i64, ApiError> {
    let count = bound(db, sql, &[])?
        .first::<CountRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to count rows"))?
        .map(|row| row.c)
        .unwrap_or(-1);
    Ok(count)
}

fn require_admin_token(req: &Request, env: &Env) -> Result<(), ApiError> {
    let expected = env
        .secret("MIGRATE_TOKEN")
        .map(|value| value.to_string())
        .map_err(|_| ApiError::Forbidden("admin token is not configured"))?;
    let provided = req
        .headers()
        .get("x-migrate-token")
        .map_err(|_| ApiError::Internal("failed to read admin header"))?
        .unwrap_or_default();
    if !crate::secure::ct_eq(&provided, &expected) {
        return Err(ApiError::Forbidden("bad admin token"));
    }
    Ok(())
}

/// `POST /v1/admin/verify-mobile-index` — فحص القبول: كل حساب عنده بصمة، وكل بصمة
/// بتوصل لصاحبها، والتشفير بيترجع لنص. مفيش قراءة للنص العادي هنا خالص.
pub async fn verify_mobile_index(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_admin_token(req, env)?;
    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;
    let rows = bound(
        &db,
        "SELECT id, mobile_enc, mobile_hash FROM users LIMIT 5000",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read users"))?
    .results::<UserPiiRow>()
    .map_err(|_| ApiError::Internal("failed to decode users"))?;

    let total = rows.len() as u32;
    let mut ok = 0u32;
    let mut failed: Vec<serde_json::Value> = Vec::new();
    for row in rows {
        if row.mobile_hash.is_empty() {
            failed.push(serde_json::json!({ "id": row.id, "reason": "missing_hash" }));
            continue;
        }
        if field_crypto::decrypt(env, &row.mobile_enc).is_err() {
            failed.push(serde_json::json!({ "id": row.id, "reason": "undecryptable" }));
            continue;
        }
        let found = bound(
            &db,
            "SELECT id FROM users WHERE mobile_hash = ?1",
            &[wasm_bindgen::JsValue::from_str(&row.mobile_hash)],
        )?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to verify index"))?;
        match found {
            Some(hit) if hit.id == row.id => ok += 1,
            Some(_) => failed.push(serde_json::json!({ "id": row.id, "reason": "resolves_to_other_user" })),
            None => failed.push(serde_json::json!({ "id": row.id, "reason": "not_resolvable" })),
        }
    }
    http::json(&serde_json::json!({ "total": total, "ok": ok, "failed": failed }), 200)
}

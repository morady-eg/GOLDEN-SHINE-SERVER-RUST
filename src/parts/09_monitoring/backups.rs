//! التصدير اليومي لـTigris (متوافق S3) وسجل التشغيلات — الجزء ١٠.
//!
//! **الحجز:** قبل أي تصدير بيتكتب صف `pending` بحجز ذري (فهرس فريد على `env + اليوم` للصفوف
//! غير المفروضة) وقفل بوقت انتهاء `locked_until` — فدورتان متزامنتان ما بيعملوش نسختين،
//! والحجز المنتهي بيتستعاد. التشغيل المفروض بيكتب تحت مسار مستقل `run-<id>` فما بيدوسش على
//! نسخة اليوم.
//!
//! **التصدير:** كل جدول JSONL مقسّم chunks (٥٠٠٠ صف أو ~١ ميجا)، وكل chunk بيتسجل في الـmanifest
//! بمفتاحه وحجمه وعدد صفوفه و**بصمة sha256**. المفاتيح: `backup/<day>[/run-<id>]/<table>/<NNN>.jsonl`
//! و`manifest.json`.
//!
//! **التحقق:** الـmanifest بيتقرا تاني، وكل chunk بيتقرا ويطابق **الحجم والبصمة وعدد الصفوف**،
//! وكل جداول القاعدة لازم تكون موجودة فيه، والأعداد الكلية بتتطابق. أي اختلاف = `done` مش
//! `verified`. صفر ملفات = فشل.
//!
//! **كل مسار فشل** (رفع، manifest، قراءة، عدّ) بيسجل صف `failed` بسببه قبل ما يرجّع الخطأ.
//!
//! **الإعداد:** `TIGRIS_BUCKET`/`TIGRIS_ENDPOINT`/`TIGRIS_REGION` vars، والمفاتيح أسرار
//! (`TIGRIS_ACCESS_KEY_ID`/`TIGRIS_SECRET_ACCESS_KEY`). **مفيش مفتاح في الريبو.**
//! **وضع الاختبار:** `TIGRIS_TEST = "ok"` بيحوّل الرفع/القراءة لجدول محلي `_test_backup_objects`.

use serde::Deserialize;
use worker::*;

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::{bound, require, UserRow};
use crate::parts::security::session::{now_iso, uuid_like};

use super::sigv4::{self, Credentials};

/// الساعة (UTC) اللي بعدها التشغيل اليومي مسموح.
const RUN_AFTER_HOUR_UTC: f64 = 2.0;
const MAX_ROWS_PER_CHUNK: usize = 5_000;
/// حجم الـchunk من البيئة (اختبارات): `BACKUP_CHUNK_ROWS`. غيابه = الافتراضي ٥٠٠٠.
fn chunk_rows(env: &Env) -> usize {
    env.var("BACKUP_CHUNK_ROWS")
        .ok()
        .and_then(|value| value.to_string().parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(MAX_ROWS_PER_CHUNK)
}
const MAX_BYTES_PER_CHUNK: usize = 1_000_000;
const TEST_TABLE: &str = "_test_backup_objects";
/// مدة قفل الحجز: تشغيل بيتعدّى ده بيتعتبر منتهي وبيتستعاد.
const LEASE_MINUTES: i64 = 30;
/// أقل مدة بين محاولتين بعد فشل (بالدقايق). الـcron بيضرب كل ٥ دقايق، ومن غير الحد ده
/// كان كل فشل بيسجّل صف جديد كل ٥ دقايق — ٢٨٨ صف في اليوم على الفاضي.
const RETRY_AFTER_MINUTES: i64 = 60;
/// أقصى عدد محاولات (غير مفروضة) في اليوم الواحد. بعد كده بنستنى بكرة.
const MAX_DAILY_ATTEMPTS: i64 = 6;

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

fn var(env: &Env, name: &str) -> Result<String, ApiError> {
    env.var(name)
        .map(|value| value.to_string())
        .map_err(|_| ApiError::Internal("backup configuration variable is missing"))
}

/// وضع التخزين الاختباري مسموح؟ **مش** في الإنتاج، مهما كان المتغير مضبوط.
fn test_storage_allowed(environment: &str, requested: bool) -> bool {
    !(requested && environment == "production")
}

struct Storage {
    endpoint: String,
    bucket: String,
    region: String,
    access_key: String,
    secret_key: String,
    test_mode: bool,
}

impl Storage {
    fn from_env(env: &Env, cfg: &Config) -> Result<Self, ApiError> {
        let requested_test_mode = env
            .var("TIGRIS_TEST")
            .map(|value| value.to_string() == "ok")
            .unwrap_or(false);
        // وضع التخزين الاختباري بيكتب في D1 بدل Tigris. في الإنتاج ده ممنوع تمامًا:
        // متغير غلط في البيئة كان ممكن يخلي النسخة "verified" وهي مش مرفوعة.
        if !test_storage_allowed(&cfg.environment, requested_test_mode) {
            return Err(ApiError::Internal("TIGRIS_TEST is not allowed in production"));
        }
        let test_mode = requested_test_mode;
        let endpoint = var(env, "TIGRIS_ENDPOINT")?;
        let bucket = var(env, "TIGRIS_BUCKET")?;
        let region = env
            .var("TIGRIS_REGION")
            .map(|value| value.to_string())
            .unwrap_or_else(|_| "auto".to_string());
        let secret = |name: &str| -> String {
            env.secret(name)
                .map(|value| value.to_string())
                .unwrap_or_default()
        };
        let storage = Storage {
            endpoint: endpoint.trim_end_matches('/').to_string(),
            bucket,
            region,
            access_key: secret("TIGRIS_ACCESS_KEY_ID"),
            secret_key: secret("TIGRIS_SECRET_ACCESS_KEY"),
            test_mode,
        };
        if !storage.test_mode && (storage.access_key.is_empty() || storage.secret_key.is_empty()) {
            return Err(ApiError::Internal("Tigris credentials are not configured"));
        }
        Ok(storage)
    }

    fn host(&self) -> Result<String, ApiError> {
        self.endpoint
            .strip_prefix("https://")
            .or_else(|| self.endpoint.strip_prefix("http://"))
            .map(|rest| rest.split('/').next().unwrap_or_default().to_string())
            .ok_or(ApiError::Internal("TIGRIS_ENDPOINT is not a full URL"))
    }

    fn path(&self, key: &str) -> String {
        format!("/{}/{}", self.bucket, key)
    }

    async fn put(&self, env: &Env, key: &str, body: Vec<u8>) -> Result<(), ApiError> {
        if self.test_mode {
            let database = db(env)?;
            bound(
                &database,
                &format!(
                    "CREATE TABLE IF NOT EXISTS {TEST_TABLE}
                       (key TEXT PRIMARY KEY, bytes INTEGER NOT NULL, body BLOB)"
                ),
                &[],
            )?
            .run()
            .await
            .map_err(|_| ApiError::Internal("failed to create test storage"))?;
            bound(
                &database,
                &format!("INSERT OR REPLACE INTO {TEST_TABLE} (key, bytes, body) VALUES (?1, ?2, ?3)"),
                &[
                    wasm_bindgen::JsValue::from_str(key),
                    wasm_bindgen::JsValue::from_f64(body.len() as f64),
                    wasm_bindgen::JsValue::from_str(&String::from_utf8_lossy(&body)),
                ],
            )?
            .run()
            .await
            .map_err(|_| ApiError::Internal("failed to write test storage"))?;
            return Ok(());
        }

        let host = self.host()?;
        let path = self.path(key);
        let iso = now_iso();
        let (authorization, amz_date, payload_hash) = sigv4::sign(
            "PUT",
            &host,
            &path,
            &body,
            &iso,
            &Credentials {
                access_key: &self.access_key,
                secret_key: &self.secret_key,
                region: &self.region,
            },
        )?;
        let mut init = RequestInit::new();
        init.with_method(Method::Put)
            .with_body(Some(wasm_bindgen::JsValue::from_str(
                &String::from_utf8_lossy(&body),
            )));
        let headers = Headers::new();
        headers
            .set("authorization", &authorization)
            .map_err(|_| ApiError::Internal("failed to set authorization header"))?;
        headers
            .set("x-amz-content-sha256", &payload_hash)
            .map_err(|_| ApiError::Internal("failed to set payload header"))?;
        headers
            .set("x-amz-date", &amz_date)
            .map_err(|_| ApiError::Internal("failed to set date header"))?;
        headers
            .set("content-type", "application/x-ndjson")
            .map_err(|_| ApiError::Internal("failed to set content type"))?;
        init.with_headers(headers);
        let url = format!("{}{}", self.endpoint, path);
        let request = Request::new_with_init(&url, &init)
            .map_err(|_| ApiError::Internal("failed to build storage request"))?;
        let mut response = Fetch::Request(request)
            .send()
            .await
            .map_err(|_| ApiError::Internal("failed to reach storage"))?;
        if !(200..300).contains(&response.status_code()) {
            return Err(ApiError::Internal("storage rejected the upload"));
        }
        Ok(())
    }

    async fn get(&self, env: &Env, key: &str) -> Result<Option<String>, ApiError> {
        if self.test_mode {
            #[derive(Deserialize)]
            struct Row {
                body: Option<String>,
            }
            let database = db(env)?;
            let existing = bound(
                &database,
                &format!("SELECT body FROM {TEST_TABLE} WHERE key = ?1"),
                &[wasm_bindgen::JsValue::from_str(key)],
            )?
            .first::<Row>(None)
            .await;
            return Ok(match existing {
                Ok(row) => row.and_then(|value| value.body),
                Err(_) => None,
            });
        }

        let host = self.host()?;
        let path = self.path(key);
        let iso = now_iso();
        let (authorization, amz_date, payload_hash) = sigv4::sign(
            "GET",
            &host,
            &path,
            b"",
            &iso,
            &Credentials {
                access_key: &self.access_key,
                secret_key: &self.secret_key,
                region: &self.region,
            },
        )?;
        let headers = Headers::new();
        headers
            .set("authorization", &authorization)
            .map_err(|_| ApiError::Internal("failed to set authorization header"))?;
        headers
            .set("x-amz-content-sha256", &payload_hash)
            .map_err(|_| ApiError::Internal("failed to set payload header"))?;
        headers
            .set("x-amz-date", &amz_date)
            .map_err(|_| ApiError::Internal("failed to set date header"))?;
        let mut init = RequestInit::new();
        init.with_method(Method::Get).with_headers(headers);
        let url = format!("{}{}", self.endpoint, path);
        let request = Request::new_with_init(&url, &init)
            .map_err(|_| ApiError::Internal("failed to build storage request"))?;
        let mut response = Fetch::Request(request)
            .send()
            .await
            .map_err(|_| ApiError::Internal("failed to reach storage"))?;
        if response.status_code() == 404 {
            return Ok(None);
        }
        if !(200..300).contains(&response.status_code()) {
            return Err(ApiError::Internal("storage rejected the download"));
        }
        Ok(response.text().await.ok())
    }

    /// قراءة **بايتات** الكائن زي ما هي (مسار الاسترجاع التشخيصي).
    /// مفيش أي كتابة هنا: GET بس.
    async fn get_raw(&self, env: &Env, key: &str) -> Result<Option<Vec<u8>>, ApiError> {
        if self.test_mode {
            #[derive(Deserialize)]
            struct Row {
                body: Option<String>,
            }
            let database = db(env)?;
            let existing = bound(
                &database,
                &format!("SELECT body FROM {TEST_TABLE} WHERE key = ?1"),
                &[wasm_bindgen::JsValue::from_str(key)],
            )?
            .first::<Row>(None)
            .await;
            return Ok(match existing {
                Ok(row) => row.and_then(|value| value.body).map(|text| text.into_bytes()),
                Err(_) => None,
            });
        }

        let host = self.host()?;
        let path = self.path(key);
        let iso = now_iso();
        let (authorization, amz_date, payload_hash) = sigv4::sign(
            "GET",
            &host,
            &path,
            b"",
            &iso,
            &Credentials {
                access_key: &self.access_key,
                secret_key: &self.secret_key,
                region: &self.region,
            },
        )?;
        let headers = Headers::new();
        headers
            .set("authorization", &authorization)
            .map_err(|_| ApiError::Internal("failed to set authorization header"))?;
        headers
            .set("x-amz-content-sha256", &payload_hash)
            .map_err(|_| ApiError::Internal("failed to set payload header"))?;
        headers
            .set("x-amz-date", &amz_date)
            .map_err(|_| ApiError::Internal("failed to set date header"))?;
        let mut init = RequestInit::new();
        init.with_method(Method::Get).with_headers(headers);
        let url = format!("{}{}", self.endpoint, path);
        let request = Request::new_with_init(&url, &init)
            .map_err(|_| ApiError::Internal("failed to build storage request"))?;
        let mut response = Fetch::Request(request)
            .send()
            .await
            .map_err(|_| ApiError::Internal("failed to reach storage"))?;
        if response.status_code() == 404 {
            return Ok(None);
        }
        if !(200..300).contains(&response.status_code()) {
            return Err(ApiError::Internal("storage rejected the download"));
        }
        response
            .bytes()
            .await
            .map(Some)
            .map_err(|_| ApiError::Internal("failed to read the object body"))
    }
}

/// تقرير التشغيلات لمدير التشغيل بس: `settings.edit` **و**دور `ops`.
async fn require_ops(req: &Request, env: &Env) -> Result<UserRow, ApiError> {
    let actor = require(req, env, "settings.edit").await?;
    if actor.role_code != "ops" {
        return Err(ApiError::Forbidden("سجل النسخ الاحتياطي لمدير التشغيل بس"));
    }
    Ok(actor)
}

#[derive(Deserialize)]
struct TableRow {
    name: String,
}

#[derive(Deserialize)]
struct CountRow {
    c: i64,
}

#[derive(Deserialize)]
struct IdRow {
    id: String,
}

/// اسم جدول بيانات عمل؟
///
/// D1 بيحط جدول داخلي `_cf_KV` (`WITHOUT ROWID`) في كل قاعدة إنتاج، و`db-check` بيسيب
/// `d1_check_scratch`، والاختبارات بتستخدم `_test…`. أي اسم بيبدأ بـ`_` أو `d1_` مش
/// بيانات عمل، وكمان `sqlite_*` و`schema_migrations`. القاعدة دي **أوسع** من استثناء
/// `_test%` القديم، لأن `_cf_KV` عدّى منه وفشّل النسخة على الإنتاج (٣١ ديسمبر ٢٠٢٦).
/// جداول metadata تشغيل مستبعدة من النسخة بقايمة صريحة (اسم + سبب في `docs/review/item-66-verified-meaning.md`).
const NON_DATA_TABLES: &[&str] = &["write_counter", "backup_runs"];

fn is_data_table(name: &str) -> bool {
    !(name.starts_with('_')
        || name.starts_with("d1_")
        || name.starts_with("sqlite_")
        || name == "schema_migrations"
        // جداول metadata تشغيل مش بيانات عمل — استثناء صريح موثّق (بند ٦٦):
        // - write_counter: عدّاد الكتابة، بيتغيّر مع أي طلب فلو اتصدّر كل نسخة تبقى غير متسقة.
        // - backup_runs: سجل تشغيلات النسخ نفسه، بيتكتب أثناء النسخة (حجز/حالة)، ونفس السبب.
        || NON_DATA_TABLES.contains(&name))
}

async fn tables(database: &worker::D1Database) -> Result<Vec<String>, ApiError> {
    let rows = bound(
        database,
        "SELECT name FROM sqlite_master
          WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
          ORDER BY name",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to list tables"))?
    .results::<TableRow>()
    .map_err(|_| ApiError::Internal("failed to list tables"))?;
    Ok(rows
        .into_iter()
        .map(|row| row.name)
        .filter(|name| is_data_table(name))
        .collect())
}

async fn count_rows(database: &worker::D1Database, table: &str) -> Result<i64, ApiError> {
    let sql = format!("SELECT count(*) AS c FROM \"{}\"", table.replace('"', ""));
    Ok(bound(database, &sql, &[])?
        .first::<CountRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to count rows"))?
        .map(|row| row.c)
        .unwrap_or(0))
}

#[derive(Default, Clone, PartialEq)]
struct ChunkInfo {
    key: String,
    rows: i64,
    bytes: i64,
    sha256: String,
}

#[derive(Default)]
struct TableStats {
    name: String,
    rows: i64,
    chunks: Vec<ChunkInfo>,
}

/// شكل الجدول من ناحية التصدير: عنده `rowid` ولا `WITHOUT ROWID`، وإيه أعمدة مفتاحه.
#[derive(Default)]
struct TableShape {
    without_rowid: bool,
    primary_key: Vec<String>,
    /// كل أعمدة المفتاح `NOT NULL`؟ (في `WITHOUT ROWID` دايمًا آه).
    primary_key_not_null: bool,
    columns: Vec<String>,
}

#[derive(Deserialize)]
struct SqlRow {
    sql: Option<String>,
}

#[derive(Deserialize)]
struct PragmaColumn {
    name: String,
    pk: i64,
    #[serde(default)]
    notnull: i64,
}

async fn table_shape(database: &worker::D1Database, table: &str) -> Result<TableShape, ApiError> {
    let definition = bound(
        database,
        "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
        &[wasm_bindgen::JsValue::from_str(table)],
    )?
    .first::<SqlRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the table definition"))?
    .and_then(|row| row.sql)
    .unwrap_or_default();
    // `WITHOUT ROWID` معناه مفيش عمود `rowid` خالص: `SELECT rowid …` عليه بيرجع
    // `SQLITE_ERROR: no such column: rowid`، فمسار التصدير لازم يكون بالمفتاح الأساسي.
    let without_rowid = definition.to_uppercase().contains("WITHOUT ROWID");
    let columns = bound(
        database,
        &format!(
            "SELECT name, pk, \"notnull\" FROM pragma_table_info('{}') ORDER BY pk, cid",
            table.replace('\'', "")
        ),
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read the table columns"))?
    .results::<PragmaColumn>()
    .map_err(|_| ApiError::Internal("failed to read the table columns"))?;
    // جدول عادي بمفتاح `TEXT PRIMARY KEY` بيسمح بـNULL في المفتاح (خصوصية SQLite)،
    // والـkeyset بمقارنة tuple مع NULL بيرجع NULL ⇒ التصفح يقف. عشان كده بنشترط
    // `NOT NULL` على كل أعمدة المفتاح قبل ما نستخدمه.
    let primary_key_not_null = columns
        .iter()
        .filter(|column| column.pk > 0)
        .all(|column| column.notnull == 1)
        && columns.iter().any(|column| column.pk > 0);
    let mut primary_key: Vec<(i64, String)> = columns
        .iter()
        .filter(|column| column.pk > 0)
        .map(|column| (column.pk, column.name.clone()))
        .collect();
    primary_key.sort_by_key(|(order, _)| *order);
    Ok(TableShape {
        without_rowid,
        primary_key: primary_key.into_iter().map(|(_, name)| name).collect(),
        primary_key_not_null: without_rowid || primary_key_not_null,
        columns: columns.into_iter().map(|column| column.name).collect(),
    })
}

async fn push_chunk(
    env: &Env,
    storage: &Storage,
    prefix: &str,
    table: &str,
    chunk_index: usize,
    body: String,
    rows: i64,
    dry_run: bool,
    stats: &mut TableStats,
) -> Result<(), ApiError> {
    let bytes = body.into_bytes();
    let key = format!("{prefix}/{table}/{chunk_index:03}.jsonl");
    if !dry_run {
        storage.put(env, &key, bytes.clone()).await?;
    }
    stats.rows += rows;
    stats.chunks.push(ChunkInfo {
        key,
        rows,
        bytes: bytes.len() as i64,
        sha256: sigv4::sha256_hex(&bytes),
    });
    Ok(())
}

/// تصدير جدول: مسار `rowid` للجداول العادية، ومسار المفتاح الأساسي لـ`WITHOUT ROWID`.
/// مرور اتساق كامل: بيعيد تصدير كل جدول (dry run) ويقارن بصمات الـchunks والأعداد
/// باللي اتسجل في اللقطة. بيرجّع اسم أول جدول اتغيّر، أو `None` لو كل حاجة زي ما هي.
/// بيتنادى مرتين متتاليتين قبل `verified` (بند ٦٦): المرور التاني بيكشف جدول اتغير
/// بعد ما مروره في المرور الأول خلص، فالضمان مش على مستوى الجدول لوحده.
/// بصمة محتوى لكل جدول (عدد صفوف + بصمة كل chunk) من غير رفع أي حاجة.
/// بتتحسب في **بداية** التشغيل، وبتتقارن بيها حالة الجداول في **آخر** التشغيل (بند ٦٦).
async fn fingerprint_all(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    prefix: &str,
    names: &[String],
) -> Result<Vec<TableStats>, ApiError> {
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        out.push(export_table(env, storage, database, prefix, name, true).await?);
    }
    Ok(out)
}

async fn consistency_mismatch(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    prefix: &str,
    stats: &[TableStats],
) -> Result<Option<String>, ApiError> {
    for table in stats {
        let again = export_table(env, storage, database, prefix, &table.name, true).await?;
        if again.chunks != table.chunks || again.rows != table.rows {
            return Ok(Some(table.name.clone()));
        }
    }
    Ok(None)
}

async fn export_table(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    prefix: &str,
    table: &str,
    dry_run: bool,
) -> Result<TableStats, ApiError> {
    let shape = table_shape(database, table).await?;
    if shape.without_rowid {
        return export_by_key(env, storage, database, prefix, table, &shape.primary_key, &shape.columns, dry_run)
            .await;
    }
    match rowid_name(&shape.columns) {
        Some(rid) => export_by_rowid(env, storage, database, prefix, table, &shape, rid, dry_run).await,
        // كل أسماء الـrowid محجوبة بأعمدة حقيقية: مفيش وصول للـrowid الداخلي بالاسم.
        // الـkeyset آمن بس لو المفتاح الأساسي كله `NOT NULL`، وإلا (مفتاح بيقبل NULL)
        // التصفح ممكن يقف عند NULL — فبنستخدم LIMIT/OFFSET.
        None if shape.primary_key_not_null && !shape.primary_key.is_empty() => {
            export_by_key(env, storage, database, prefix, table, &shape.primary_key, &shape.columns, dry_run)
            .await
        }
        None => {
            export_by_offset(
                env, storage, database, prefix, table, &shape.columns, chunk_rows(env), dry_run,
            )
            .await
        }
    }
}

/// اسم الوصول للـ`rowid` الداخلي: أي عمود حقيقي اسمه `rowid` أو `_rowid_` أو `oid`
/// بيحجب الاسم المقابل، فبناخد أول اسم **مش محجوب**. لو التلاتة محجوبين مفيش وصول
/// للـ`rowid` بالاسم، وبنرجع `None` عشان نروح لمسار المفتاح الأساسي.
fn rowid_name(columns: &[String]) -> Option<&'static str> {
    ["rowid", "_rowid_", "oid"]
        .into_iter()
        .find(|name| !columns.iter().any(|column| column.eq_ignore_ascii_case(name)))
}

/// اسم مؤشر `rowid` مش متعارض مع أي عمود حقيقي في الجدول.
fn cursor_alias(columns: &[String]) -> String {
    let mut alias = "__cursor".to_string();
    while columns.iter().any(|column| column == &alias) {
        alias = format!("_{alias}");
    }
    alias
}

async fn export_by_rowid(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    prefix: &str,
    table: &str,
    shape: &TableShape,
    rid: &str,
    dry_run: bool,
) -> Result<TableStats, ApiError> {
    let mut stats = TableStats { name: table.to_string(), ..Default::default() };
    let per_chunk = chunk_rows(env);
    let safe_table = table.replace('"', "");
    // اسم المؤشر في النتيجة: مش متعارض مع أي عمود حقيقي، وبيتشال من الصف قبل الكتابة.
    let alias = cursor_alias(&shape.columns);
    // المؤشر **عدد صحيح 64-bit** مش f64: الـrowid في SQLite عدد صحيح، وf64 بيفقد الدقة
    // فوق 2^53 (وبيسقط صفوف). بنقراه كنص (`CAST … AS TEXT`) ونرجّعه عدد في الـSQL.
    let mut cursor: Option<i64> = None;
    let mut chunk_index = 0;
    loop {
        let sql = match cursor {
            // الصفحة الأولى **بلا شرط**: `rowid > 0` كان بيتخطى الصفوف السالبة والصفر.
            None => format!(
                "SELECT CAST({rid} AS TEXT) AS \"{alias}\", * FROM \"{safe_table}\" ORDER BY {rid} LIMIT {per_chunk}"
            ),
            Some(value) => format!(
                "SELECT CAST({rid} AS TEXT) AS \"{alias}\", * FROM \"{safe_table}\" WHERE {rid} > {value} ORDER BY {rid} LIMIT {per_chunk}"
            ),
        };
        let rows = bound(database, &sql, &[])?
            .all()
            .await
            .map_err(|_| ApiError::Internal("failed to read table rows"))?
            .results::<serde_json::Value>()
            .map_err(|_| ApiError::Internal("failed to read table rows"))?;

        if rows.is_empty() {
            break;
        }

        let mut body = String::new();
        let mut count = 0i64;
        // الفرق مهم: وقفنا بسبب حجم الـchunk ولا لأن الصفحة خلصت؟
        let mut byte_limited = false;
        let mut page_cursor: Option<i64> = None;
        for row in &rows {
            let mut row = row.clone();
            if let Some(value) = row
                .get(&alias)
                .and_then(serde_json::Value::as_str)
                .and_then(|text| text.parse::<i64>().ok())
            {
                page_cursor = Some(value);
            }
            if let Some(object) = row.as_object_mut() {
                object.remove(&alias);
            }
            let text = serde_json::to_string(&row)
                .map_err(|_| ApiError::Internal("failed to serialize row"))?;
            body.push_str(&text);
            body.push('\n');
            count += 1;
            if body.len() >= MAX_BYTES_PER_CHUNK {
                byte_limited = true;
                break;
            }
        }
        if count == 0 {
            break;
        }

        push_chunk(env, storage, prefix, table, chunk_index, body, count, dry_run, &mut stats).await?;
        chunk_index += 1;

        if !byte_limited && (count as usize) < per_chunk {
            break;
        }
        // حارس: المؤشر لازم يتقدّم كل صفحة، وإلا الصفحة دي بترجع نفسها للأبد.
        if page_cursor.is_none() || page_cursor == cursor {
            return Err(ApiError::Internal("rowid cursor did not advance"));
        }
        cursor = page_cursor;
    }
    Ok(stats)
}

/// قيمة SQL حرفية دقيقة لمؤشر التصفح.
///
/// بنكتب القيمة في الـSQL بدل ما نربطها بـ`bind` لأن الربط في D1 بيمرّر الأرقام
/// كـf64 (الأعداد الكبيرة بتفقد دقتها) ومابيعرفش يربط BLOB من JSON. القيم دي جاية
/// **من القاعدة نفسها** مش من طلب، والنص بيتقفل بـ`'` مع مضاعفة أي `'` جوّاه،
/// فالبناء آمن، والأعداد بتتكتب بقيمتها الكاملة.
fn sql_literal(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::Bool(flag) => {
            if *flag {
                "1".to_string()
            } else {
                "0".to_string()
            }
        }
        serde_json::Value::Number(number) => match number.as_i64() {
            Some(integer) => integer.to_string(),
            None => format!("{}", number.as_f64().unwrap_or(0.0)),
        },
        serde_json::Value::String(text) => format!("'{}'", text.replace('\'', "''")),
        // BLOB بيرجع من D1 كـمصفوفة بايتات؛ بنكتبه كـ`x'…'` بدل ما يضيع.
        serde_json::Value::Array(items) => {
            let bytes: Vec<u8> = items
                .iter()
                .map(|item| item.as_u64().unwrap_or(0).min(255) as u8)
                .collect();
            let mut hex = String::with_capacity(bytes.len() * 2);
            for byte in bytes {
                hex.push_str(&format!("{byte:02x}"));
            }
            format!("x'{hex}'")
        }
        serde_json::Value::Object(_) => "NULL".to_string(),
    }
}

/// تصدير جدول `WITHOUT ROWID` بمفاتيح أساسية (keyset) — مفيش `rowid` نستند عليه.
async fn export_by_key(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    prefix: &str,
    table: &str,
    primary_key: &[String],
    columns: &[String],
    dry_run: bool,
) -> Result<TableStats, ApiError> {
    let mut stats = TableStats { name: table.to_string(), ..Default::default() };
    let per_chunk = chunk_rows(env);
    let safe_table = table.replace('"', "");

    if primary_key.is_empty() {
        // مش ممكن نظريًا (`WITHOUT ROWID` لازم يكون له PRIMARY KEY)، بس بنسقط على
        // LIMIT/OFFSET بدل ما نرجّع فشل — عشان جدول غريب ما يقفلش النسخة كلها.
        return export_by_offset(env, storage, database, prefix, table, columns, per_chunk, dry_run)
            .await;
    }

    let quoted: Vec<String> = primary_key
        .iter()
        .map(|name| format!("\"{}\"", name.replace('"', "")))
        .collect();
    let tuple = quoted.join(", ");
    let first_page_sql = format!(
        "SELECT * FROM \"{}\" ORDER BY {} LIMIT {}",
        safe_table, tuple, per_chunk
    );

    let mut cursor: Vec<serde_json::Value> =
        primary_key.iter().map(|_| serde_json::Value::Null).collect();
    let mut first_page = true;
    let mut chunk_index = 0;
    let mut previous_cursor: Vec<serde_json::Value> = Vec::new();
    loop {
        let sql = if first_page {
            first_page_sql.clone()
        } else {
            let literals: Vec<String> = cursor.iter().map(sql_literal).collect();
            format!(
                "SELECT * FROM \"{}\" WHERE ({}) > ({}) ORDER BY {} LIMIT {}",
                safe_table,
                tuple,
                literals.join(", "),
                tuple,
                per_chunk
            )
        };
        let rows = bound(database, &sql, &[])?
            .all()
            .await
            .map_err(|_| ApiError::Internal("failed to read table rows"))?
            .results::<serde_json::Value>()
            .map_err(|_| ApiError::Internal("failed to read table rows"))?;

        if rows.is_empty() {
            break;
        }
        first_page = false;

        let mut body = String::new();
        let mut count = 0i64;
        let mut byte_limited = false;
        for row in &rows {
            // المؤشر بيتقرا من الصف **قبل** أي معالجة، والصف بيتكتب زي ما هو —
            // مفيش أي عمود مضاف، فعمود حقيقي اسمه `__rid` أو `__cursor` بيتحفظ بقيمته.
            for (index, column) in primary_key.iter().enumerate() {
                cursor[index] = row.get(column).cloned().unwrap_or(serde_json::Value::Null);
            }
            let text = serde_json::to_string(row)
                .map_err(|_| ApiError::Internal("failed to serialize row"))?;
            body.push_str(&text);
            body.push('\n');
            count += 1;
            if body.len() >= MAX_BYTES_PER_CHUNK {
                byte_limited = true;
                break;
            }
        }
        if count == 0 {
            break;
        }

        push_chunk(env, storage, prefix, table, chunk_index, body, count, dry_run, &mut stats).await?;
        chunk_index += 1;

        if !byte_limited && (count as usize) < per_chunk {
            break;
        }
        // حارس: المؤشر لازم يتقدّم، وإلا الصفحة دي بترجع نفسها للأبد (بتحرق CPU).
        if cursor == previous_cursor {
            return Err(ApiError::Internal("primary key cursor did not advance"));
        }
        previous_cursor = cursor.clone();
    }
    Ok(stats)
}

/// آخر مسار احتياطي: جدول `WITHOUT ROWID` بلا مفتاح أساسي (حالة مش ممكنة عمليًا).
async fn export_by_offset(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    prefix: &str,
    table: &str,
    order_columns: &[String],
    per_chunk: usize,
    dry_run: bool,
) -> Result<TableStats, ApiError> {
    let mut stats = TableStats { name: table.to_string(), ..Default::default() };
    // ترتيب **كلي حتمي** على كل أعمدة الجدول — مش على أعمدة المفتاح بس. المفتاح
    // ممكن يكون فيه NULLs متكررة (أو مفيش مفتاح أصلًا)، وساعتها الترتيب على المفتاح
    // مش حتمي: LIMIT/OFFSET ممكن يكرر صف أو يتخطاه، والنسخة تطلع ناقصة وهي "ناجحة".
    let order = format!(
        " ORDER BY {}",
        order_columns
            .iter()
            .map(|name| format!("\"{}\"", name.replace('"', "")))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let sql = format!(
        "SELECT * FROM \"{}\"{} LIMIT ?1 OFFSET ?2",
        table.replace('"', ""),
        order
    );
    let mut offset: i64 = 0;
    let mut chunk_index = 0;
    loop {
        let rows = bound(
            database,
            &sql,
            &[
                wasm_bindgen::JsValue::from_f64(per_chunk as f64),
                wasm_bindgen::JsValue::from_f64(offset as f64),
            ],
        )?
        .all()
        .await
        .map_err(|_| ApiError::Internal("failed to read table rows"))?
        .results::<serde_json::Value>()
        .map_err(|_| ApiError::Internal("failed to read table rows"))?;
        if rows.is_empty() {
            break;
        }
        let mut body = String::new();
        let mut count = 0i64;
        for row in &rows {
            let text = serde_json::to_string(row)
                .map_err(|_| ApiError::Internal("failed to serialize row"))?;
            body.push_str(&text);
            body.push('\n');
            count += 1;
        }
        offset += count;
        push_chunk(env, storage, prefix, table, chunk_index, body, count, dry_run, &mut stats).await?;
        chunk_index += 1;
        if (count as usize) < per_chunk {
            break;
        }
    }
    Ok(stats)
}

pub struct Outcome {
    pub status: &'static str,
    pub day: String,
    pub tables: i64,
    pub rows: i64,
    pub bytes: i64,
    pub verified: bool,
}

/// حجز صف `pending` قبل أي شغل. `Ok(None)` = فيه تشغيل شغال أو خلص النهاردة.
async fn claim(
    database: &worker::D1Database,
    cfg: &Config,
    id: &str,
    at: &str,
    forced: bool,
) -> Result<Option<()>, ApiError> {
    let now = at;
    // حجز منتهي (تعدّى وقته) بيتسجّل فاشل عشان ما يقفلش اليوم للأبد.
    bound(
        database,
        "UPDATE backup_runs
            SET status = 'failed', note = 'انتهت مدة الحجز قبل ما التشغيل يخلص',
                lease = 'stale:' || id, locked_until = NULL
          WHERE status = 'pending' AND locked_until IS NOT NULL AND locked_until < ?1",
        &[wasm_bindgen::JsValue::from_str(now)],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to release stale backup leases"))?;

    // تنضيف: صفوف الفشل القديمة ما تتراكمش للأبد (٧ أيام كفاية للتشخيص).
    let _ = bound(
        database,
        "DELETE FROM backup_runs WHERE status = 'failed' AND at < ?1",
        &[wasm_bindgen::JsValue::from_str(
            &crate::parts::security::session::iso_after_minutes(-7 * 24 * 60),
        )],
    )?
    .run()
    .await;

    // حارس التكرار: بعد فشل، محاولة تانية بعد ساعة على الأقل وبحد أقصى MAX_DAILY_ATTEMPTS في اليوم.
    if !forced {
        #[derive(serde::Deserialize)]
        struct AttemptsRow {
            attempts: i64,
            failures: i64,
            last_at: Option<String>,
        }
        let today = at.chars().take(10).collect::<String>();
        let row = bound(
            database,
            "SELECT count(*) AS attempts,
                    coalesce(sum(CASE WHEN status = 'failed' THEN 1 ELSE 0 END), 0) AS failures,
                    max(at) AS last_at
               FROM backup_runs
              WHERE env = ?1 AND substr(at, 1, 10) = ?2 AND forced = 0",
            &[
                wasm_bindgen::JsValue::from_str(&cfg.environment),
                wasm_bindgen::JsValue::from_str(&today),
            ],
        )?
        .first::<AttemptsRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read today's backup attempts"))?;
        if let Some(row) = row {
            let cutoff = crate::parts::security::session::iso_after_minutes(-RETRY_AFTER_MINUTES);
            let too_soon = row.failures > 0 && row.last_at.as_deref().map(|last| last > cutoff.as_str()).unwrap_or(false);
            if too_soon || row.attempts >= MAX_DAILY_ATTEMPTS {
                return Ok(None);
            }
        }
    }

    let locked_until = crate::parts::security::session::iso_after_minutes(LEASE_MINUTES);
    let statement = bound(
        database,
        "INSERT OR IGNORE INTO backup_runs (id, at, env, status, lease, locked_until, forced)
         VALUES (?1, ?2, ?3, 'pending', ?1, ?4, ?5)",
        &[
            wasm_bindgen::JsValue::from_str(id),
            wasm_bindgen::JsValue::from_str(at),
            wasm_bindgen::JsValue::from_str(&cfg.environment),
            wasm_bindgen::JsValue::from_str(&locked_until),
            wasm_bindgen::JsValue::from_f64(if forced { 1.0 } else { 0.0 }),
        ],
    )?;
    let result = statement
        .run()
        .await
        .map_err(|_| ApiError::Internal("failed to claim a backup run"))?;
    // `changes()` مش متاح بعد `run` في كل الحالات، فبنتأكد بالقراءة: الحجز بتاعنا إحنا؟
    let _ = result;
    let owned = bound(
        database,
        "SELECT id FROM backup_runs WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the backup claim"))?;
    Ok(owned.map(|_| ()))
}

#[derive(serde::Deserialize)]
struct CounterRow {
    value: i64,
}

#[derive(serde::Deserialize)]
struct StatusRow {
    status: String,
}

/// قراءة عدّاد الكتابة عبر الـAPI (بند ٦٦).
async fn read_write_counter(database: &worker::D1Database) -> Result<i64, ApiError> {
    Ok(bound(database, "SELECT value FROM write_counter WHERE id = 1", &[])?
        .first::<CounterRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read write counter"))?
        .map(|row| row.value)
        .unwrap_or(0))
}

/// الاعتماد الذري (بند ٦٦): جملة واحدة بتكتب الحالة وتقارن عدّاد الكتابة في نفس اللحظة.
async fn finish_with_counter(
    database: &worker::D1Database,
    id: &str,
    lease: &str,
    start: i64,
    file_key: Option<&str>,
    bytes: i64,
    row_counts: &str,
) -> Result<String, ApiError> {
    let text = |value: Option<&str>| match value {
        Some(text) => wasm_bindgen::JsValue::from_str(text),
        None => wasm_bindgen::JsValue::NULL,
    };
    bound(
        database,
        "UPDATE backup_runs
            SET status = CASE WHEN (SELECT value FROM write_counter WHERE id = 1) = ?3
                               AND NOT EXISTS (SELECT 1 FROM backup_runs
                                                WHERE rowid > (SELECT rowid FROM backup_runs WHERE id = ?1))
                              THEN 'verified' ELSE 'done' END,
                verified_at = CASE WHEN (SELECT value FROM write_counter WHERE id = 1) = ?3
                                    AND NOT EXISTS (SELECT 1 FROM backup_runs
                                                     WHERE rowid > (SELECT rowid FROM backup_runs WHERE id = ?1))
                                   THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') ELSE NULL END,
                file_key = ?4, bytes = ?5, row_counts_json = ?6, locked_until = NULL
          WHERE id = ?1 AND lease = ?2",
        &[
            wasm_bindgen::JsValue::from_str(id),
            wasm_bindgen::JsValue::from_str(lease),
            wasm_bindgen::JsValue::from_f64(start as f64),
            text(file_key),
            wasm_bindgen::JsValue::from_f64(bytes as f64),
            wasm_bindgen::JsValue::from_str(row_counts),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to finish backup"))?;
    let status = bound(
        database,
        "SELECT status FROM backup_runs WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read backup status"))?
    .map(|row| row.status)
    .unwrap_or_else(|| "done".to_string());
    // الحجز اتسحب في النص (تشغيل تاني خده): مفيش كتابة، والتشغيل ده ما ينفعش ينجح.
    if status == "failed" {
        return Err(ApiError::Conflict(
            "التشغيل فقد حجزه قبل ما يخلص — ما ينفعش يغيّر حالة النسخة",
        ));
    }
    Ok(status)
}

async fn finish(
    database: &worker::D1Database,
    id: &str,
    lease: &str,
    status: &str,
    file_key: Option<&str>,
    bytes: i64,
    row_counts: Option<&str>,
    note: Option<&str>,
) -> Result<(), ApiError> {
    let text = |value: Option<&str>| match value {
        Some(text) => wasm_bindgen::JsValue::from_str(text),
        None => wasm_bindgen::JsValue::NULL,
    };
    let verified_at = if status == "verified" {
        wasm_bindgen::JsValue::from_str(&now_iso())
    } else {
        wasm_bindgen::JsValue::NULL
    };
    bound(
        database,
        "UPDATE backup_runs
            SET status = ?3, file_key = ?4, bytes = ?5, row_counts_json = ?6, note = ?7,
                verified_at = ?8, locked_until = NULL
          WHERE id = ?1 AND lease = ?2",
        &[
            wasm_bindgen::JsValue::from_str(id),
            wasm_bindgen::JsValue::from_str(lease),
            wasm_bindgen::JsValue::from_str(status),
            text(file_key),
            wasm_bindgen::JsValue::from_f64(bytes as f64),
            text(row_counts),
            text(note),
            verified_at,
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to close the backup run"))?;
    // الحجز اتسحب (تشغيل تاني بقى مالك الصف)؟ التحديث ما مسش حاجة، والتشغيل ده
    // مالوش حق يغيّر حالة النسخة.
    let owned = bound(
        database,
        "SELECT id FROM backup_runs WHERE id = ?1 AND lease = ?2",
        &[
            wasm_bindgen::JsValue::from_str(id),
            wasm_bindgen::JsValue::from_str(lease),
        ],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the backup lease"))?;
    if owned.is_none() {
        return Err(ApiError::Internal("backup lease was lost"));
    }
    Ok(())
}

/// تصدير كامل لليوم الحالي. `force = false` بيحترم «تشغيل واحد في اليوم لكل بيئة».
pub async fn run(
    env: &Env,
    cfg: &Config,
    force: bool,
    req: Option<&Request>,
) -> Result<Outcome, ApiError> {
    let database = db(env)?;
    let storage = Storage::from_env(env, cfg)?;
    let at = now_iso();
    let day = at.chars().take(10).collect::<String>();
    let id = uuid_like()?;

    if claim(&database, cfg, &id, &at, force).await?.is_none() {
        // تخطي = مفيش نسخة اتعملت ولا اتحققت (سابقة ناجحة، أو فشل حديث، أو الحد اليومي).
        // `verified` لازم تبقى false: مفيش أي دليل تحقق في الحالة دي.
        return Ok(Outcome { status: "skipped", day, tables: 0, rows: 0, bytes: 0, verified: false });
    }
    // عدّاد الكتابة بعد الحجز مباشرة: أي كتابة عبر الـAPI بعده بتمنع `verified`.
    let counter_start = read_write_counter(&database).await?;

    let prefix = format!("backup/{day}/run-{id}");
    let names = match tables(&database).await {
        Ok(names) => names,
        Err(error) => {
            let note = format!("فشل تعداد الجداول: {}", error.log_message());
            finish(&database, &id, &id, "failed", None, 0, None, Some(&note)).await?;
            return Err(error);
        }
    };
    // بصمة المحتوى لكل جدول **قبل** التصدير: المقارنة النهائية بتبقى بين حالة بداية التشغيل
    // وحالته في الآخر، فأي تغيير في أي وقت جوّه النافذة (حتى قبل دور الجدول) بيمنع `verified`.
    let before = match fingerprint_all(env, &storage, &database, &prefix, &names).await {
        Ok(list) => list,
        Err(error) => {
            let note = format!("فشل أخذ بصمة البداية: {}", error.log_message());
            finish(&database, &id, &id, "failed", None, 0, None, Some(&note)).await?;
            return Err(error);
        }
    };
    // حاجز تزامن للاختبار الحتمي (بناء الاختبار بس): الطلب بيقف بعد الحجز وقبل التصدير.
    #[cfg(feature = "fault-injection")]
    if let Some(request) = req {
        if let Err(error) =
            crate::parts::security::routes::barrier(request, env, &database, "backup_pause").await
        {
            let _ = finish(&database, &id, &id, "failed", None, 0, None, Some("فشل حاجز الاختبار")).await;
            return Err(error);
        }
    }
    #[cfg(not(feature = "fault-injection"))]
    let _ = req;

    // كل تشغيل له مساره المستقل — حتى اليومي. تشغيلان (قديم انتهى حجزه وواحد جديد)
    // ما بيكتبوش في نفس الملفات، والـmanifest بيتحدد من صف التشغيل نفسه.
    let prefix = format!("backup/{day}/run-{id}");

    let mut stats: Vec<TableStats> = Vec::new();
    for name in &names {
        match export_table(env, &storage, &database, &prefix, name, false).await {
            Ok(table_stats) => stats.push(table_stats),
            Err(error) => {
                let note = format!("فشل تصدير {}: {}", name, error.log_message());
                finish(&database, &id, &id, "failed", None, 0, None, Some(&note)).await?;
                return Err(error);
            }
        }
    }

    let total_rows: i64 = stats.iter().map(|table| table.rows).sum();
    let total_bytes: i64 = stats.iter().map(|table| table.chunks.iter().map(|c| c.bytes).sum::<i64>()).sum();
    let manifest = serde_json::json!({
        "version": 2,
        "at": at,
        "run_id": id,
        "env": cfg.environment,
        "bucket": storage.bucket,
        "forced": force,
        "tables": stats
            .iter()
            .map(|table| serde_json::json!({
                "name": table.name,
                "rows": table.rows,
                "chunks": table.chunks
                    .iter()
                    .map(|chunk| serde_json::json!({
                        "key": chunk.key,
                        "rows": chunk.rows,
                        "bytes": chunk.bytes,
                        "sha256": chunk.sha256,
                    }))
                    .collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>(),
        "totals": { "tables": stats.len(), "rows": total_rows, "bytes": total_bytes },
    });
    let manifest_key = format!("{prefix}/manifest.json");
    if let Err(error) = storage.put(env, &manifest_key, manifest.to_string().into_bytes()).await {
        let note = format!("فشل رفع الـmanifest: {}", error.log_message());
        finish(&database, &id, &id, "failed", None, 0, None, Some(&note)).await?;
        return Err(error);
    }

    // حاجز اختبار تاني: بيوقف قبل التحقق عشان الاختبار يقدر يشوّه ملف ويتأكد إن التحقق بيكشفه.
    #[cfg(feature = "fault-injection")]
    if let Some(request) = req {
        let _ = crate::parts::security::routes::barrier(request, env, &database, "backup_verify_pause")
            .await;
    }

    // التحقق الكامل: وجود كل جدول، وقراءة كل chunk بمطابقة الحجم والبصمة وعدد الصفوف.
    let verified = match verify(env, &storage, &database, &manifest_key, &names).await {
        Ok(ok) => ok,
        Err(error) => {
            let note = format!("فشل التحقق: {}", error.log_message());
            finish(&database, &id, &id, "failed", Some(&manifest_key), total_bytes, None, Some(&note)).await?;
            return Err(error);
        }
    };

    let row_counts = serde_json::json!(
        stats
            .iter()
            .map(|table| (table.name.clone(), table.rows))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    // اتساق اللقطة: قراءة تانية لكل جدول بنفس التصفح، ومقارنة بصمات الـchunks.
    // أي صف اتغير (حتى لو العدد زي ما هو) بيغيّر البصمة ⇒ النسخة `done` مش `verified`.
    let changed_table = match consistency_mismatch(env, &storage, &database, &prefix, &before).await {
        Ok(mismatch) => mismatch,
        Err(error) => {
            let note = format!("فشل إعادة قراءة الجداول للتحقق من الاتساق: {}", error.log_message());
            finish(&database, &id, &id, "failed", None, 0, None, Some(&note)).await?;
            return Err(error);
        }
    };
    // حاجز اختبار بين المرورين: بيسمح للاختبار يغيّر صف (من غير تغيير العدد) بعد ما كل
    // الجداول اتمرت مرة، ويتأكد إن المرور النهائي بيمسكه.
    #[cfg(feature = "fault-injection")]
    if let Some(request) = req {
        let _ = crate::parts::security::routes::barrier(
            request,
            env,
            &database,
            "backup_final_pass_pause",
        )
        .await;
    }
    // مرور نهائي على **كل** الجداول بعد ما كلها اتمرت مرة: بيمسك الجدول اللي اتغير بعد
    // ما دوره في المرور الأول خلص (بند ٦٦). أي فرق هنا ⇒ `done` مش `verified`.
    let changed_table = match changed_table {
        Some(name) => Some(name),
        None => match consistency_mismatch(env, &storage, &database, &prefix, &stats).await {
            Ok(mismatch) => mismatch,
            Err(error) => {
                let note = format!("فشل المرور النهائي للاتساق: {}", error.log_message());
                finish(&database, &id, &id, "failed", None, 0, None, Some(&note)).await?;
                return Err(error);
            }
        },
    };
    if let Some(name) = changed_table {
        let note = format!("البيانات اتغيرت أثناء التصدير ({name}) — النسخة مش لقطة متسقة");
        finish(
            &database,
            &id,
            &id,
            "done",
            Some(&manifest_key),
            total_bytes,
            Some(&row_counts.to_string()),
            Some(&note),
        )
        .await?;
        return Ok(Outcome {
            status: "done",
            day,
            tables: stats.len() as i64,
            rows: total_rows,
            bytes: total_bytes,
            verified: false,
        });
    }

    let final_status = if verified {
        finish_with_counter(
            &database,
            &id,
            &id,
            counter_start,
            Some(&manifest_key),
            total_bytes,
            &row_counts.to_string(),
        )
        .await?
    } else {
        finish(
            &database,
            &id,
            &id,
            "done",
            Some(&manifest_key),
            total_bytes,
            Some(&row_counts.to_string()),
            Some("الملفات اترفعت بس التحقق ما تمش"),
        )
        .await?;
        "done".to_string()
    };

    // `verified` في الرد بييجي من **نتيجة القاعدة**: ممكن تتحول لـ`done` لو نسخة تانية
    // بدأت جوه النافذة أو عدّاد الكتابة اتحرك، حتى لو الفحص المحلي عدّى.
    let verified = final_status == "verified";
    Ok(Outcome {
        status: if verified { "verified" } else { "done" },
        day,
        tables: stats.len() as i64,
        rows: total_rows,
        bytes: total_bytes,
        verified,
    })
}

/// التحقق: كل جدول في القاعدة لازم يكون في الـmanifest، وكل chunk بيتقرا ويطابق
/// الحجم والبصمة وعدد الصفوف، والأعداد الكلية بتتطابق. صفر ملفات = فشل.
async fn verify(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    manifest_key: &str,
    names: &[String],
) -> Result<bool, ApiError> {
    let Some(value) = storage.get(env, manifest_key).await? else {
        return Ok(false);
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&value) else {
        return Ok(false);
    };
    let Some(list) = manifest.get("tables").and_then(serde_json::Value::as_array) else {
        return Ok(false);
    };

    // كل جداول القاعدة لازم تكون موجودة في الـmanifest.
    let recorded: Vec<&str> = list
        .iter()
        .filter_map(|table| table.get("name").and_then(serde_json::Value::as_str))
        .collect();
    if recorded.len() != names.len() || names.iter().any(|name| !recorded.contains(&name.as_str())) {
        return Ok(false);
    }

    // تفرد: أسماء الجداول ومفاتيح الـchunks. تكرار مفتاح معناه إن نص البيانات ضاع
    // (القراءة بترجع نفس الملف مرتين والمجموع يفضل صح) — فالتحقق يرفضه قبل أي قراءة.
    let mut seen_tables = std::collections::HashSet::new();
    for name in recorded.iter() {
        if !seen_tables.insert(*name) {
            return Ok(false);
        }
    }
    let mut seen_chunks = std::collections::HashSet::new();
    for table in list {
        if let Some(chunks) = table.get("chunks").and_then(serde_json::Value::as_array) {
            for chunk in chunks {
                let key = chunk.get("key").and_then(serde_json::Value::as_str).unwrap_or_default();
                if key.is_empty() || !seen_chunks.insert(key.to_string()) {
                    return Ok(false);
                }
            }
        }
    }

    let mut all_match = true;
    let mut files_checked = 0i64;
    let mut rows_sum = 0i64;
    let mut bytes_sum = 0i64;
    for table in list {
        let name = table.get("name").and_then(serde_json::Value::as_str).unwrap_or_default();
        let rows = table.get("rows").and_then(serde_json::Value::as_i64).unwrap_or(-1);
        let actual_rows = count_rows(database, name).await?;
        if rows != actual_rows {
            all_match = false;
        }
        rows_sum += rows.max(0);
        let Some(chunks) = table.get("chunks").and_then(serde_json::Value::as_array) else {
            all_match = false;
            continue;
        };
        // مجموع صفوف الـchunks لازم يساوي عدد صفوف الجدول المسجّل.
        let chunk_rows_sum: i64 = chunks
            .iter()
            .map(|chunk| chunk.get("rows").and_then(serde_json::Value::as_i64).unwrap_or(0))
            .sum();
        if chunk_rows_sum != rows {
            all_match = false;
        }
        // جدول فيه صفوف لازم يكون له ملفات.
        if actual_rows > 0 && chunks.is_empty() {
            all_match = false;
        }
        for chunk in chunks {
            let key = chunk.get("key").and_then(serde_json::Value::as_str).unwrap_or_default();
            let expected_bytes = chunk.get("bytes").and_then(serde_json::Value::as_i64).unwrap_or(-1);
            let expected_rows = chunk.get("rows").and_then(serde_json::Value::as_i64).unwrap_or(-1);
            let expected_hash = chunk.get("sha256").and_then(serde_json::Value::as_str).unwrap_or_default();
            files_checked += 1;
            let Some(body) = storage.get(env, key).await? else {
                all_match = false;
                continue;
            };
            let bytes = body.as_bytes();
            bytes_sum += bytes.len() as i64;
            let lines = body.lines().filter(|line| !line.trim().is_empty()).count() as i64;
            if bytes.len() as i64 != expected_bytes
                || sigv4::sha256_hex(bytes) != expected_hash
                || lines != expected_rows
            {
                all_match = false;
            }
        }
    }
    // الـtotals لازم تطابق اللي اتقرا فعلًا من الملفات.
    let totals = manifest.get("totals");
    let total_tables = totals
        .and_then(|value| value.get("tables"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(-1);
    let total_rows = totals
        .and_then(|value| value.get("rows"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(-1);
    let total_bytes = totals
        .and_then(|value| value.get("bytes"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(-1);
    if total_tables != list.len() as i64
        || total_rows != rows_sum
        || total_bytes != bytes_sum
    {
        all_match = false;
    }

    Ok(all_match && files_checked > 0)
}

/// بينادي عليه الـcron كل ٥ دقايق: بينفّذ التصدير اليومي مرة واحدة بعد ٠٢:٠٠ UTC.
pub async fn maybe_run_daily(env: &Env, cfg: &Config) {
    let now = js_sys::Date::new_0();
    let hour = now.get_utc_hours() as f64 + now.get_utc_minutes() as f64 / 60.0;
    if hour < RUN_AFTER_HOUR_UTC {
        return;
    }
    if let Err(error) = run(env, cfg, false, None).await {
        crate::log::record_error(cfg, "/v1/cron/backup", "SCHEDULED", &error);
    }
}

/// أقصى حجم لكائن بيرجع من مسار القراءة: ٨ ميجابايت (الـchunks بتتقطع أصغر من كده بكتير،
/// والحد موجود عشان طلب واحد ما يسحبش كائن ضخم على الخطة المجانية).
const MAX_OBJECT_BYTES: usize = 8 * 1024 * 1024;

/// مفتاح كائن مقبول؟ **قراءة من مساحة النسخ بس**: لازم يبدأ بـ`backup/`، ومن غير
/// `..` ولا `//` ولا `\` ولا بايت صفر — أي محاولة خروج عن المساحة تترفض قبل أي نداء تخزين.
fn valid_object_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && key.starts_with("backup/")
        && !key.contains("..")
        && !key.contains("//")
        && !key.contains('\\')
        && !key.contains('\0')
        && !key.starts_with('/')
}

/// `GET /v1/admin/backup-object?key=backup/...` — قراءة كائن من مساحة النسخ.
/// **قراءة بس**: بيستخدم مفاتيح الـWorker، مفيش أي كتابة على التخزين، والمفتاح محصور في `backup/`.
pub async fn read_object(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    let key = req
        .url()
        .ok()
        .and_then(|url| {
            url.query_pairs()
                .find(|(name, _)| name == "key")
                .map(|(_, value)| value.to_string())
        })
        .unwrap_or_default();
    if !valid_object_key(&key) {
        return Err(ApiError::Validation(
            "مفتاح الكائن لازم يبدأ بـbackup/ ومن غير مسارات نسبية (..) أو // أو شرطة مائلة في الأول",
        ));
    }
    let storage = Storage::from_env(env, cfg)?;
    let body = storage
        .get_raw(env, &key)
        .await?
        .ok_or(ApiError::NotFound)?;
    if body.len() > MAX_OBJECT_BYTES {
        return Err(ApiError::Validation(
            "الكائن أكبر من الحد المسموح (٨ ميجابايت)",
        ));
    }
    let response = Response::from_bytes(body)
        .map_err(|_| ApiError::Internal("failed to build the object response"))?;
    response
        .headers()
        .set("content-type", "application/octet-stream")
        .map_err(|_| ApiError::Internal("failed to set content type"))?;
    Ok(response)
}

/// `POST /v1/admin/backup-run?force=0|1` — تشغيل فوري (بتوكن الترحيل، زي `run-jobs`).
pub async fn run_now(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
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
    // الافتراضي **مش** قسري، والقيمة لازم تكون ٠ أو ١ بالظبط. أي حاجة تانية (abc، 2، فراغ)
    // خطأ ٤٢٢ واضح — مش «قسري» ومش «متخطّى» بالغلط.
    let force_param = req.url().ok().and_then(|url| {
        url.query_pairs()
            .find(|(key, _)| key == "force")
            .map(|(_, value)| value.to_string())
    });
    let force = match force_param.as_deref() {
        None | Some("0") => false,
        Some("1") => true,
        Some(_) => {
            return Err(ApiError::Validation(
                "قيمة force لازم تكون 0 أو 1",
            ))
        }
    };
    let outcome = run(env, cfg, force, Some(req)).await?;
    http::json(
        &serde_json::json!({
            "status": outcome.status,
            "day": outcome.day,
            "tables": outcome.tables,
            "rows": outcome.rows,
            "bytes": outcome.bytes,
            "verified": outcome.verified,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct RunRow {
    id: String,
    at: String,
    env: String,
    file_key: Option<String>,
    bytes: i64,
    row_counts_json: Option<String>,
    verified_at: Option<String>,
    restore_tested_at: Option<String>,
    status: String,
    note: Option<String>,
    forced: i64,
}

/// `GET /v1/admin/backup-runs` — آخر التشغيلات (مدير التشغيل بس).
pub async fn list_runs(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_ops(req, env).await?;
    let database = db(env)?;
    let rows = bound(
        &database,
        "SELECT id, at, env, file_key, bytes, row_counts_json, verified_at, restore_tested_at,
                status, note, forced
           FROM backup_runs ORDER BY at DESC, id DESC LIMIT 30",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read backup runs"))?
    .results::<RunRow>()
    .map_err(|_| ApiError::Internal("failed to read backup runs"))?;

    http::json(
        &serde_json::json!({
            "runs": rows
                .iter()
                .map(|row| serde_json::json!({
                    "id": row.id,
                    "at": row.at,
                    "env": row.env,
                    "file_key": row.file_key,
                    "bytes": row.bytes,
                    "row_counts": row
                        .row_counts_json
                        .as_deref()
                        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()),
                    "verified_at": row.verified_at,
                    "restore_tested_at": row.restore_tested_at,
                    "status": row.status,
                    "note": row.note,
                    "forced": row.forced == 1,
                }))
                .collect::<Vec<_>>(),
        }),
        200,
    )
}

#[cfg(test)]
mod tests {
    use super::{is_data_table, test_storage_allowed};

    #[test]
    fn internal_tables_are_not_data_tables() {
        // `_cf_KV` هو جدول D1 الداخلي اللي فشّل النسخة على الإنتاج (٣١ ديسمبر ٢٠٢٦)،
        // ومينفعش يتعمل في قاعدة محلية، فالحالة بتتثبت هنا.
        for name in [
            "_cf_KV",
            "_internal_fake",
            "_test_users",
            "d1_check_scratch",
            "d1_anything",
            "sqlite_sequence",
            "schema_migrations",
        ] {
            assert!(!is_data_table(name), "{name} لازم يتستثنى من النسخة");
        }
        // `backup_runs` بقى metadata تشغيل (سجل النسخ نفسه) — مستبعد من النسخة.
        for name in ["backup_runs", "write_counter"] {
            assert!(!is_data_table(name), "{name} metadata تشغيل ولازم يتستثنى من النسخة");
        }
        for name in ["users", "settings", "attendance", "employee_photos"] {
            assert!(is_data_table(name), "{name} بيانات عمل ولازم تتصدّر");
        }
    }

    #[test]
    fn test_storage_is_never_allowed_in_production() {
        assert!(!test_storage_allowed("production", true), "الإنتاج ما يقبلش وضع اختباري");
        assert!(test_storage_allowed("local", true), "المحلي بيقبل");
        assert!(test_storage_allowed("production", false), "غياب الوضع الاختباري عادي");
    }
}

//! التصدير اليومي لـTigris (متوافق S3) وسجل التشغيلات — الجزء ١٠.
//!
//! **الفكرة:** مهمة مجدولة مرة في اليوم (٠٢:٠٠ UTC = ٠٤:٠٠ القاهرة) بتصدير **كل جدول** JSONL،
//! مقسّم chunks (٥٠٠٠ صف أو ~١ ميجا، الأقل) عشان أي جدول كبير ما يتعداش حدود الطلب.
//! المفاتيح: `backup/<YYYY-MM-DD>/<table>/<NNN>.jsonl` + `backup/<YYYY-MM-DD>/manifest.json`.
//!
//! **التحقق:** بعد الرفع بيُقرا الـmanifest من التخزين تاني، وعدد صفوف كل جدول بيتطابق مع
//! القاعدة، وبعدها بس بيتسجل `verified_at` و`status = verified`. «نسخة ما اتأكدتش مش نسخة».
//!
//! **الإعداد:** `TIGRIS_BUCKET` و`TIGRIS_ENDPOINT` و`TIGRIS_REGION` vars، والمفاتيح أسرار
//! (`TIGRIS_ACCESS_KEY_ID` / `TIGRIS_SECRET_ACCESS_KEY`). **مفيش مفتاح في الريبو.**
//! **وضع الاختبار:** `TIGRIS_TEST = "ok"` بيحوّل الرفع والقراءة لجدول محلي `_test_backup_objects`
//! بدل الشبكة (نفس نمط `FCM_SERVICE_ACCOUNT` في الجزء ٨) — الاختبارات ما بتلمسش أي حساب.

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
const MAX_BYTES_PER_CHUNK: usize = 1_000_000;
const TEST_TABLE: &str = "_test_backup_objects";

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

fn var(env: &Env, name: &str) -> Result<String, ApiError> {
    env.var(name)
        .map(|value| value.to_string())
        .map_err(|_| ApiError::Internal("backup configuration variable is missing"))
}

/// إعداد التخزين: الـvars من البيئة، والمفاتيح من الأسرار (أو وضع الاختبار).
struct Storage {
    endpoint: String,
    bucket: String,
    region: String,
    access_key: String,
    secret_key: String,
    test_mode: bool,
}

impl Storage {
    fn from_env(env: &Env) -> Result<Self, ApiError> {
        let test_mode = env
            .var("TIGRIS_TEST")
            .map(|value| value.to_string() == "ok")
            .unwrap_or(false);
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

    /// مفتاح الكائن الكامل في التخزين (path-style).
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
        let iso = crate::parts::security::session::now_iso();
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
        let status = response.status_code();
        if !(200..300).contains(&status) {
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
        let iso = crate::parts::security::session::now_iso();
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

async fn tables(database: &worker::D1Database) -> Result<Vec<String>, ApiError> {
    let rows = bound(
        database,
        "SELECT name FROM sqlite_master
          WHERE type = 'table'
            AND name NOT LIKE 'sqlite_%'
            AND name NOT LIKE '\\_test%' ESCAPE '\\'
            AND name <> 'schema_migrations'
          ORDER BY name",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to list tables"))?
    .results::<TableRow>()
    .map_err(|_| ApiError::Internal("failed to list tables"))?;
    Ok(rows.into_iter().map(|row| row.name).collect())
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

#[derive(Default)]
struct TableStats {
    name: String,
    rows: i64,
    chunks: i64,
    bytes: i64,
}

async fn export_table(
    env: &Env,
    storage: &Storage,
    database: &worker::D1Database,
    day: &str,
    table: &str,
) -> Result<TableStats, ApiError> {
    let mut stats = TableStats { name: table.to_string(), ..Default::default() };
    let mut last_rowid: f64 = 0.0;
    let mut chunk_index = 0;
    loop {
        let sql = format!(
            "SELECT rowid AS __rid, * FROM \"{}\" WHERE rowid > ?1 ORDER BY rowid LIMIT ?2",
            table.replace('"', "")
        );
        let rows = bound(
            database,
            &sql,
            &[
                wasm_bindgen::JsValue::from_f64(last_rowid),
                wasm_bindgen::JsValue::from_f64(MAX_ROWS_PER_CHUNK as f64),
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
            if let Some(rid) = row.get("__rid").and_then(serde_json::Value::as_f64) {
                last_rowid = rid;
            }
            if body.len() >= MAX_BYTES_PER_CHUNK {
                break;
            }
        }
        if count == 0 {
            break;
        }

        let key = format!("backup/{day}/{table}/{chunk_index:03}.jsonl");
        storage.put(env, &key, body.clone().into_bytes()).await?;
        stats.rows += count;
        stats.chunks += 1;
        stats.bytes += body.len() as i64;
        chunk_index += 1;

        if (count as usize) < MAX_ROWS_PER_CHUNK {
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

/// تصدير كامل لليوم الحالي. `force = false` بيحترم «تشغيل واحد في اليوم لكل بيئة».
pub async fn run(env: &Env, cfg: &Config, force: bool) -> Result<Outcome, ApiError> {
    let database = db(env)?;
    let storage = Storage::from_env(env)?;
    let at = now_iso();
    let day = at.chars().take(10).collect::<String>();

    if !force {
        let existing = bound(
            &database,
            "SELECT id FROM backup_runs
              WHERE env = ?1 AND substr(at, 1, 10) = ?2 AND status IN ('done','verified')
              LIMIT 1",
            &[
                wasm_bindgen::JsValue::from_str(&cfg.environment),
                wasm_bindgen::JsValue::from_str(&day),
            ],
        )?
        .first::<IdRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read backup runs"))?;
        if existing.is_some() {
            return Ok(Outcome { status: "skipped", day, tables: 0, rows: 0, bytes: 0, verified: true });
        }
    }

    let id = uuid_like()?;
    let names = tables(&database).await?;
    let mut stats: Vec<TableStats> = Vec::new();
    for name in &names {
        match export_table(env, &storage, &database, &day, name).await {
            Ok(table_stats) => stats.push(table_stats),
            Err(error) => {
                let note = format!("فشل تصدير {}: {}", name, error.log_message());
                record_run(&database, &id, &at, cfg, None, 0, None, "failed", Some(&note)).await?;
                return Err(error);
            }
        }
    }

    let total_rows: i64 = stats.iter().map(|table| table.rows).sum();
    let total_bytes: i64 = stats.iter().map(|table| table.bytes).sum();
    let manifest = serde_json::json!({
        "version": 1,
        "at": at,
        "env": cfg.environment,
        "bucket": storage.bucket,
        "tables": stats
            .iter()
            .map(|table| serde_json::json!({
                "name": table.name,
                "rows": table.rows,
                "chunks": table.chunks,
                "bytes": table.bytes,
            }))
            .collect::<Vec<_>>(),
        "totals": { "tables": stats.len(), "rows": total_rows, "bytes": total_bytes },
    });
    let manifest_key = format!("backup/{day}/manifest.json");
    storage
        .put(env, &manifest_key, manifest.to_string().into_bytes())
        .await?;

    // التحقق: الـmanifest بيتقرا من التخزين تاني، والأعداد بتتطابق مع القاعدة.
    let mut verified = false;
    if let Some(value) = storage.get(env, &manifest_key).await? {
        if let Ok(read_back) = serde_json::from_str::<serde_json::Value>(&value) {
            if let Some(list) = read_back.get("tables").and_then(serde_json::Value::as_array) {
                let mut all_match = !list.is_empty();
                for table in list {
                    let name = table.get("name").and_then(serde_json::Value::as_str).unwrap_or_default();
                    let recorded = table.get("rows").and_then(serde_json::Value::as_i64).unwrap_or(-1);
                    let actual = count_rows(&database, name).await?;
                    if recorded != actual {
                        all_match = false;
                        break;
                    }
                }
                verified = all_match;
            }
        }
    }

    let row_counts = serde_json::json!(
        stats
            .iter()
            .map(|table| (table.name.clone(), table.rows))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    record_run(
        &database,
        &id,
        &at,
        cfg,
        Some(&manifest_key),
        total_bytes,
        Some(&row_counts.to_string()),
        if verified { "verified" } else { "done" },
        if verified { None } else { Some("الملف اترفع بس المطابقة ما تمتش") },
    )
    .await?;

    Ok(Outcome {
        status: if verified { "verified" } else { "done" },
        day,
        tables: stats.len() as i64,
        rows: total_rows,
        bytes: total_bytes,
        verified,
    })
}

#[allow(clippy::too_many_arguments)]
async fn record_run(
    database: &worker::D1Database,
    id: &str,
    at: &str,
    cfg: &Config,
    file_key: Option<&str>,
    bytes: i64,
    row_counts: Option<&str>,
    status: &str,
    note: Option<&str>,
) -> Result<(), ApiError> {
    let verified_at = if status == "verified" { Some(at) } else { None };
    let text = |value: Option<&str>| match value {
        Some(text) => wasm_bindgen::JsValue::from_str(text),
        None => wasm_bindgen::JsValue::NULL,
    };
    bound(
        database,
        "INSERT INTO backup_runs
           (id, at, env, file_key, bytes, row_counts_json, verified_at, status, note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        &[
            wasm_bindgen::JsValue::from_str(id),
            wasm_bindgen::JsValue::from_str(at),
            wasm_bindgen::JsValue::from_str(&cfg.environment),
            text(file_key),
            wasm_bindgen::JsValue::from_f64(bytes as f64),
            text(row_counts),
            text(verified_at),
            wasm_bindgen::JsValue::from_str(status),
            text(note),
        ],
    )?
    .run()
    .await
    .map_err(|_| ApiError::Internal("failed to record backup run"))?;
    Ok(())
}

/// بينادي عليه الـcron كل ٥ دقايق: بينفّذ التصدير اليومي مرة واحدة بعد ٠٢:٠٠ UTC.
pub async fn maybe_run_daily(env: &Env, cfg: &Config) {
    let now = js_sys::Date::new_0();
    let hour = now.get_utc_hours() as f64 + now.get_utc_minutes() as f64 / 60.0;
    if hour < RUN_AFTER_HOUR_UTC {
        return;
    }
    if let Err(error) = run(env, cfg, false).await {
        crate::log::record_error(cfg, "/v1/cron/backup", "SCHEDULED", &error);
    }
}

/// `POST /v1/admin/backup-run?force=1` — تشغيل فوري (بتوكن الترحيل، زي `run-jobs`).
/// `force` افتراضيًا ١ (تشغيل فوري مقصود)؛ `force=0` بيمشي بقاعدة «مرة في اليوم».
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
    let force = req
        .url()
        .ok()
        .and_then(|url| {
            url.query_pairs()
                .find(|(key, _)| key == "force")
                .map(|(_, value)| value.to_string())
        })
        .map(|value| value != "0")
        .unwrap_or(true);
    let outcome = run(env, cfg, force).await?;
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
}

/// `GET /v1/admin/backup-runs` — آخر التشغيلات (مدير التشغيل بس).
pub async fn list_runs(req: &Request, env: &Env) -> Result<Response, ApiError> {
    require_ops(req, env).await?;
    let database = db(env)?;
    let rows = bound(
        &database,
        "SELECT id, at, env, file_key, bytes, row_counts_json, verified_at, restore_tested_at,
                status, note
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
                }))
                .collect::<Vec<_>>(),
        }),
        200,
    )
}

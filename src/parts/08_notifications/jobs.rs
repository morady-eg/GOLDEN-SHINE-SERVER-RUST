//! طابور المهام (`jobs`): إدخال بمفتاح فريد، حجز ذري، وإعادة محاولة محدودة.
//!
//! الحالة: `pending` (مستنية) → `running` (محجوزة) → `done`، أو `failed` (فشلت وهتتعاد بعد
//! `run_after`) لحد `max_attempts`، وبعدها `dead` (فشلت نهائيًا ومش هتتعاد).

use serde::{Deserialize, Serialize};
use worker::*;

use crate::error::ApiError;
use crate::parts::security::routes::{bound, run_batch_n};
use crate::parts::security::session;

pub const KIND_CHECKIN_REMINDER: &str = "checkin_reminder";
pub const KIND_RECEIPT_REMINDER: &str = "expense_receipt_reminder";
pub const KIND_MONTH_READY: &str = "month_ready_to_close";

pub fn db(env: &Env) -> Result<D1Database, ApiError> {
    env.d1("DB").map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub payload_json: String,
    pub attempts: i64,
    pub max_attempts: i64,
    /// مفتاح القفل اللي الحجز أدّاه للعامل ده. أي كتابة على المهمة لازم تطابقه.
    #[serde(default)]
    pub lease: String,
}

/// بيدخل مهمة بمفتاح فريد. بيرجّع `true` لو اتسجلت، و`false` لو نفس المفتاح موجود قبل كده.
pub async fn enqueue(
    db: &D1Database,
    kind: &str,
    dedupe_key: &str,
    payload_json: &str,
    run_after: Option<&str>,
) -> Result<bool, ApiError> {
    let run_after = run_after.map(str::to_string).unwrap_or_else(session::now_iso);
    let rows = bound(
        db,
        "INSERT OR IGNORE INTO jobs (id, kind, payload_json, dedupe_key, status, run_after)
         VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, 'pending', ?4)
         RETURNING id",
        &[
            wasm_bindgen::JsValue::from_str(kind),
            wasm_bindgen::JsValue::from_str(payload_json),
            wasm_bindgen::JsValue::from_str(dedupe_key),
            wasm_bindgen::JsValue::from_str(&run_after),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to enqueue job"))?;
    let inserted = rows
        .results::<serde_json::Value>()
        .map_err(|_| ApiError::Internal("failed to decode enqueued job"))?;
    Ok(!inserted.is_empty())
}

/// بيحجز المهام المستحقة بحجز ذري: الصف بيتحول `running` في نفس الجملة اللي بتختاره.
pub async fn claim_due(db: &D1Database, limit: i64) -> Result<Vec<Job>, ApiError> {
    let rows = bound(
        db,
        "UPDATE jobs
            SET status = 'running',
                locked_until = strftime('%Y-%m-%dT%H:%M:%fZ','now','+2 minutes'),
                lease = lower(hex(randomblob(8))),
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
          WHERE id IN (SELECT id FROM jobs
                        WHERE (status IN ('pending','failed')
                                AND run_after <= strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                           -- مهمة فضلت `running` بعد ما قفلها خلص: قفلها اتسحب، فبتترجع للطابور.
                           OR (status = 'running'
                                AND (locked_until IS NULL
                                     OR locked_until <= strftime('%Y-%m-%dT%H:%M:%fZ','now')))
                        ORDER BY run_after LIMIT ?1)
         RETURNING id, kind, payload_json, attempts, max_attempts, lease",
        &[wasm_bindgen::JsValue::from_f64(limit as f64)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to claim jobs"))?;
    rows.results::<Job>()
        .map_err(|_| ApiError::Internal("failed to decode claimed jobs"))
}

/// مهمة نجحت: `done` نهائيًا.
pub async fn finish_ok(db: &D1Database, job: &Job) -> Result<(), ApiError> {
    run_batch_n(
        db,
        vec![(
            // القفل شرط: عامل قديم رجع بعد ما المهمة اتحجزت تاني ما بيغيّرش حاجة.
            "UPDATE jobs
                SET status = 'done', attempts = attempts + 1, locked_until = NULL, last_error = NULL,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE id = ?1 AND status = 'running' AND lease = ?2",
            vec![
                wasm_bindgen::JsValue::from_str(&job.id),
                wasm_bindgen::JsValue::from_str(&job.lease),
            ],
        )],
    )
    .await
    .map(|_| ())
    .map_err(|_| ApiError::Internal("failed to close job"))
}

/// مهمة فشلت: تتسجل `failed` وتتعاد بعد فترة، أو `dead` لو استنفدت محاولاتها.
pub async fn finish_err(db: &D1Database, job: &Job, error: &str) -> Result<(), ApiError> {
    let attempts = job.attempts + 1;
    let exhausted = attempts >= job.max_attempts;
    let next_status = if exhausted { "dead" } else { "failed" };
    let backoff = session::iso_after_minutes(attempts.max(1) * 5);
    run_batch_n(
        db,
        vec![(
            "UPDATE jobs
                SET status = ?2, attempts = ?3, last_error = ?4, locked_until = NULL, run_after = ?5,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE id = ?1 AND status = 'running' AND lease = ?6",
            vec![
                wasm_bindgen::JsValue::from_str(&job.id),
                wasm_bindgen::JsValue::from_str(next_status),
                wasm_bindgen::JsValue::from_f64(attempts as f64),
                wasm_bindgen::JsValue::from_str(error),
                wasm_bindgen::JsValue::from_str(&backoff),
                wasm_bindgen::JsValue::from_str(&job.lease),
            ],
        )],
    )
    .await
    .map(|_| ())
    .map_err(|_| ApiError::Internal("failed to record job failure"))
}

/// قراءة مهمة واحدة (للاختبارات والمراقبة).
pub async fn get(db: &D1Database, id: &str) -> Result<Option<Job>, ApiError> {
    bound(
        db,
        "SELECT id, kind, payload_json, attempts, max_attempts, COALESCE(lease,'') AS lease FROM jobs WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<Job>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read job"))
}

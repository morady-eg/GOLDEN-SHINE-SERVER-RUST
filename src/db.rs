//! طبقة البيانات: الترحيلات وتشغيلها.
//!
//! كل ترحيل بيتطبق مرة واحدة، وبيتسجل في `schema_migrations` بالبصمة ووقت التطبيق.
//! ملف اتطبق ما بيتعدلش؛ التعديل بترحيل جديد.

use worker::D1Database;

use crate::error::ApiError;
use crate::migrations::{Migration, MIGRATIONS};

/// نفس شكل الجدول اللي في `0001_init`، عشان الترحيل الأول ما يلاقيش تعارض.
const CREATE_TRACKING: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
  version    TEXT PRIMARY KEY,
  applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  checksum   TEXT NOT NULL,
  applied_by TEXT
);";

/// بصمة الملف. FNV-1a ٦٤ بت، كافية لكشف إن ملف اتغيّر بعد ما اتطبق.
pub fn checksum(sql: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in sql.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// تقسيم ملف الترحيل إلى statements جاهزة للتنفيذ.
///
/// سببه إن D1 `exec` في بيئة العمل بيتعامل مع السطور مش مع الـSQL كوحدة، فأي
/// statement متعدد السطور بيفشل بـ`incomplete input`. بنقسّم بنفسنا:
/// - بنشيل التعليقات (`--` و`/* */`) لأنها بتتحسب statement فاضي، وبتقفل باقي السطر لو كانت في آخره.
/// - بنحترم النص بين علامات الاقتباس المفردة.
/// - بنحترم جسم الـTRIGGER اللي فيه `;` جوّاه بين `BEGIN` و`END`.
/// - بنشيل `PRAGMA` لأن D1 بيدير المفاتيح الأجنبية بنفسه.
pub fn statements(sql: &str) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    let mut in_trigger = false;
    let mut index = 0;

    while index < chars.len() {
        let character = chars[index];

        if in_string {
            current.push(character);
            if character == '\'' {
                in_string = false;
            }
            index += 1;
            continue;
        }

        // تعليق سطر
        if character == '-' && chars.get(index + 1) == Some(&'-') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            current.push('\n');
            continue;
        }

        // تعليق بلوك
        if character == '/' && chars.get(index + 1) == Some(&'*') {
            index += 2;
            while index < chars.len()
                && !(chars[index] == '*' && chars.get(index + 1) == Some(&'/'))
            {
                index += 1;
            }
            index += 2;
            continue;
        }

        match character {
            '\'' => {
                in_string = true;
                current.push(character);
            }
            ';' => {
                let text = current.trim().to_lowercase();
                if text.starts_with("create trigger") && !text.ends_with("end") {
                    in_trigger = true;
                }
                if in_trigger {
                    current.push(character);
                    if text.ends_with("end") {
                        in_trigger = false;
                        push_statement(&mut out, &mut current);
                    }
                } else {
                    push_statement(&mut out, &mut current);
                }
            }
            _ => current.push(character),
        }
        index += 1;
    }

    push_statement(&mut out, &mut current);
    out
}

fn push_statement(out: &mut Vec<String>, current: &mut String) {
    let statement = current.split_whitespace().collect::<Vec<&str>>().join(" ");
    current.clear();
    if statement.is_empty() {
        return;
    }
    if statement.to_uppercase().starts_with("PRAGMA") {
        return;
    }
    out.push(statement);
}

pub async fn applied_versions(db: &D1Database) -> Result<Vec<String>, ApiError> {
    db.prepare(CREATE_TRACKING)
        .run()
        .await
        .map_err(|error| {
            worker::console_error!("d1 prepare (create tracking) failed: {error}");
            ApiError::Internal("failed to ensure schema_migrations")
        })?;
    let rows = db
        .prepare("SELECT version FROM schema_migrations ORDER BY version")
        .all()
        .await
        .map_err(|error| {
            worker::console_error!("d1 select (applied versions) failed: {error}");
            ApiError::Internal("failed to read schema_migrations")
        })?;
    rows.results::<AppliedRow>()
        .map(|rows| rows.into_iter().map(|row| row.version).collect())
        .map_err(|_| ApiError::Internal("failed to decode schema_migrations rows"))
}

#[derive(serde::Deserialize)]
struct AppliedRow {
    version: String,
}

/// بيطبق الترحيلات اللي لسه ما اتطبقوش بالترتيب، وبيرجّع أسماءها.
pub async fn apply_pending(db: &D1Database) -> Result<Vec<String>, ApiError> {
    let applied = applied_versions(db).await?;
    let mut just_applied = Vec::new();

    for migration in MIGRATIONS {
        if applied.iter().any(|version| version == migration.version) {
            continue;
        }
        apply_one(db, migration).await?;
        just_applied.push(migration.version.to_string());
    }

    Ok(just_applied)
}

async fn apply_one(db: &D1Database, migration: &Migration) -> Result<(), ApiError> {
    for statement in statements(migration.sql) {
        db.prepare(&statement).run().await.map_err(|error| {
            worker::console_error!("d1 run ({}) failed: {error}", migration.version);
            ApiError::Internal("migration failed to execute")
        })?;
    }

    db.prepare("INSERT INTO schema_migrations(version, checksum, applied_by) VALUES (?1, ?2, ?3)")
        .bind(&[
            wasm_bindgen::JsValue::from_str(migration.version),
            wasm_bindgen::JsValue::from_str(&checksum(migration.sql)),
            wasm_bindgen::JsValue::from_str("migrations-runner"),
        ])
        .map_err(|_| ApiError::Internal("failed to bind migration record"))?
        .run()
        .await
        .map_err(|error| {
            worker::console_error!("d1 insert (migration record) failed: {error}");
            ApiError::Internal("failed to record migration")
        })?;

    Ok(())
}

//! فحص اعتمادية D1: هل المعاملة واحدة؟ هل القيود بتشتغل؟
//!
//! ده مسار تشخيص محمي بتوكن الترحيل، وبيشتغل على قاعدة الاختبار بس.
//! الغرض إن قرار الاعتماد على D1 يبقى مبني على نتيجة مقاسة، مش على كلام.

use serde::Serialize;
use worker::{D1Database, Env, Request, Response};

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
use crate::parts::security::routes::bound;
use crate::secure;

#[derive(Serialize)]
struct Check {
    name: &'static str,
    passed: bool,
    detail: String,
}

#[derive(Serialize)]
struct Report {
    checks: Vec<Check>,
    passed: usize,
    failed: usize,
}

const SCRATCH: &str = "CREATE TABLE IF NOT EXISTS d1_check_scratch (id TEXT PRIMARY KEY, n INTEGER NOT NULL CHECK (n >= 0));";

pub async fn run(req: &Request, env: &Env, cfg: &Config) -> Result<Response, ApiError> {
    // وضع القراءة فقط: هو المسار المسموح بعد النشر (تحقق بلا أي كتابة).
    let readonly = wants_readonly(req);
    // أداة التشخيص الكاملة بتكتب في جداول مؤقتة، فممنوعة في `production`؛
    // البديل المسموح هناك هو `?readonly=1` (أو GET) اللي مابيكتبش أي حاجة.
    if cfg.environment == "production" && !readonly {
        return Err(ApiError::Forbidden(
            "db-check في الإنتاج للقراءة فقط: استخدم GET أو ?readonly=1",
        ));
    }
    let expected = cfg
        .migrate_token
        .as_deref()
        .ok_or(ApiError::Forbidden("admin token is not configured"))?;
    let provided = req
        .headers()
        .get("x-migrate-token")
        .map_err(|_| ApiError::Internal("failed to read admin header"))?
        .unwrap_or_default();
    if !secure::ct_eq(&provided, expected) {
        return Err(ApiError::Forbidden("bad admin token"));
    }

    let db = env
        .d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))?;

    if readonly {
        return readonly_report(&db).await;
    }

    let mut checks = Vec::new();
    prepare_scratch(&db, &mut checks).await;
    checks.push(check_atomicity(&db).await);
    checks.push(check_unique(&db).await);
    checks.push(check_check_constraint(&db).await);
    checks.push(check_foreign_key(&db).await);

    let passed = checks.iter().filter(|check| check.passed).count();
    let failed = checks.len() - passed;
    http::json(
        &Report {
            checks,
            passed,
            failed,
        },
        200,
    )
}

/// هل الطلب قراءة فقط؟ `GET` أو `?readonly=1`.
fn wants_readonly(req: &Request) -> bool {
    if req.method() == worker::Method::Get {
        return true;
    }
    req.url()
        .ok()
        .map(|url| {
            url.query_pairs()
                .any(|(key, value)| key == "readonly" && (value == "1" || value == "true"))
        })
        .unwrap_or(false)
}

/// فحص تكامل **بلا أي كتابة**: سلامة الملف، قيود الـFK، ووجود جداول العمل.
/// ده المسار اللي المشغّل بيستخدمه بعد كل نشر: `GET /v1/admin/db-check` (أو `?readonly=1`).
async fn readonly_report(db: &D1Database) -> Result<Response, ApiError> {
    let mut checks: Vec<Check> = Vec::new();

    // ١) سلامة الملف: PRAGMA quick_check (أسرع من integrity_check وبيغطي التلف).
    #[derive(serde::Deserialize)]
    struct TextRow {
        #[serde(rename = "quick_check")]
        value: String,
    }
    match bound(db, "PRAGMA quick_check", &[])?.all().await {
        Ok(rows) => {
            let values = rows.results::<TextRow>().map(|list| list.into_iter().map(|r| r.value).collect::<Vec<_>>());
            match values {
                Ok(list) if list == vec!["ok".to_string()] => checks.push(Check {
                    name: "quick_check",
                    passed: true,
                    detail: "ok".into(),
                }),
                Ok(list) => checks.push(Check {
                    name: "quick_check",
                    passed: false,
                    detail: list.join("؛ "),
                }),
                Err(error) => checks.push(Check {
                    name: "quick_check",
                    passed: false,
                    detail: format!("تعذر قراءة النتيجة: {error}"),
                }),
            }
        }
        Err(error) => checks.push(Check {
            name: "quick_check",
            passed: false,
            detail: format!("فشل الفحص: {error}"),
        }),
    }

    // ٢) قيود الـFK: أي صف مخالف = فشل.
    #[derive(serde::Deserialize)]
    struct AnyRow {
        #[serde(flatten)]
        rest: std::collections::BTreeMap<String, serde_json::Value>,
    }
    match bound(db, "PRAGMA foreign_key_check", &[])?.all().await {
        Ok(rows) => {
            let count = rows.results::<AnyRow>().map(|list| list.len()).unwrap_or(0);
            checks.push(Check {
                name: "foreign_keys",
                passed: count == 0,
                detail: if count == 0 { "مفيش صفوف مخالفة".into() } else { format!("{count} صف مخالف") },
            });
        }
        Err(error) => checks.push(Check {
            name: "foreign_keys",
            passed: false,
            detail: format!("فشل الفحص: {error}"),
        }),
    }

    // ٣) وجود جداول العمل الأساسية والترحيلات المسجلة.
    #[derive(serde::Deserialize)]
    struct CountRow {
        c: i64,
    }
    let tables = bound(
        db,
        "SELECT count(*) AS c FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        &[],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to count tables"))?
    .map(|row| row.c)
    .unwrap_or(0);
    checks.push(Check {
        name: "tables",
        passed: tables > 0,
        detail: format!("{tables} جدول"),
    });

    let migrations = bound(db, "SELECT count(*) AS c FROM schema_migrations", &[])?
        .first::<CountRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to count migrations"))?
        .map(|row| row.c)
        .unwrap_or(0);
    checks.push(Check {
        name: "migrations",
        passed: migrations > 0,
        detail: format!("{migrations} ترحيل مسجّل"),
    });

    let failed = checks.iter().filter(|check| !check.passed).count();
    let passed = checks.len() - failed;
    http::json(
        &serde_json::json!({
            "readonly": true,
            "checks": checks,
            "passed": passed,
            "failed": failed,
        }),
        if failed == 0 { 200 } else { 500 },
    )
}

async fn prepare_scratch(db: &D1Database, checks: &mut Vec<Check>) {
    match db.prepare(SCRATCH).run().await {
        Ok(_) => checks.push(Check {
            name: "scratch_table",
            passed: true,
            detail: "جدول الفحص جاهز".to_string(),
        }),
        Err(error) => checks.push(Check {
            name: "scratch_table",
            passed: false,
            detail: format!("فشل تجهيز جدول الفحص: {error}"),
        }),
    }
}

/// المعاملة: batch فيه statement ناجح وstatement بيفشل — لازم ما يتحفظش أي حاجة.
async fn check_atomicity(db: &D1Database) -> Check {
    let _ = db
        .prepare("DELETE FROM d1_check_scratch")
        .run()
        .await;

    let first = match db
        .prepare("INSERT INTO d1_check_scratch(id, n) VALUES ('atomic-1', 1)")
        .run()
        .await
    {
        Ok(_) => None,
        Err(error) => Some(format!("{error}")),
    };
    if let Some(error) = first {
        return Check {
            name: "batch_atomicity",
            passed: false,
            detail: format!("فشل تحضير البيان الأول: {error}"),
        };
    }
    let _ = db.prepare("DELETE FROM d1_check_scratch").run().await;

    let statements = vec![
        db.prepare("INSERT INTO d1_check_scratch(id, n) VALUES ('atomic-a', 1)"),
        // مفتاح مكرر جوه نفس الـbatch: لازم يفشل الكل
        db.prepare("INSERT INTO d1_check_scratch(id, n) VALUES ('atomic-a', 2)"),
    ];
    let batch_failed = match db.batch(statements).await {
        Ok(_) => false,
        Err(_) => true,
    };

    let survived = db
        .prepare("SELECT count(*) AS c FROM d1_check_scratch WHERE id = 'atomic-a'")
        .first::<CountRow>(None)
        .await
        .ok()
        .flatten()
        .map(|row| row.c)
        .unwrap_or(-1);

    let _ = db.prepare("DELETE FROM d1_check_scratch").run().await;

    Check {
        name: "batch_atomicity",
        passed: batch_failed && survived == 0,
        detail: format!(
            "الـbatch فشل: {batch_failed}، الصفوف اللي فضلت: {survived} (المطلوب 0)"
        ),
    }
}

async fn check_unique(db: &D1Database) -> Check {
    let first = db
        .prepare("INSERT INTO d1_check_scratch(id, n) VALUES ('unique-1', 1)")
        .run()
        .await;
    let second = db
        .prepare("INSERT INTO d1_check_scratch(id, n) VALUES ('unique-1', 2)")
        .run()
        .await;
    let _ = db.prepare("DELETE FROM d1_check_scratch").run().await;

    Check {
        name: "unique_constraint",
        passed: first.is_ok() && second.is_err(),
        detail: format!(
            "الأول: {}، التاني (مكرر): {}",
            first.is_ok(),
            second.is_err()
        ),
    }
}

async fn check_check_constraint(db: &D1Database) -> Check {
    // n NOT NULL + CHECK على المدى
    let bad = db
        .prepare("INSERT INTO d1_check_scratch(id, n) VALUES ('check-1', -5)")
        .run()
        .await;
    let _ = db.prepare("DELETE FROM d1_check_scratch").run().await;
    Check {
        name: "check_constraint",
        passed: bad.is_err(),
        detail: format!("إدخال قيمة سالبة اترفض: {}", bad.is_err()),
    }
}

async fn check_foreign_key(db: &D1Database) -> Check {
    // موظف بمسمى وظيفي مش موجود: لازم يترفض لو المفاتيح الأجنبية شغالة
    let orphan = db
        .prepare("INSERT INTO employees (id, code, name_ar, job_id, department, shift_id, hired_at) VALUES ('fk-check-1', '9999', 'اسم تجريبي', 'no-such-job', 'قسم', 'no-such-shift', '2026-12-01')")
        .run()
        .await;
    let _ = db
        .prepare("DELETE FROM employees WHERE id = 'fk-check-1'")
        .run()
        .await;
    Check {
        name: "foreign_key",
        passed: orphan.is_err(),
        detail: format!("إدخال موظف بمسمى وظيفي مش موجود اترفض: {}", orphan.is_err()),
    }
}

#[derive(serde::Deserialize)]
struct CountRow {
    c: i64,
}

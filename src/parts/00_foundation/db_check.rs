//! فحص اعتمادية D1: هل المعاملة واحدة؟ هل القيود بتشتغل؟
//!
//! ده مسار تشخيص محمي بتوكن الترحيل، وبيشتغل على قاعدة الاختبار بس.
//! الغرض إن قرار الاعتماد على D1 يبقى مبني على نتيجة مقاسة، مش على كلام.

use serde::Serialize;
use worker::{D1Database, Env, Request, Response};

use crate::config::Config;
use crate::error::ApiError;
use crate::http;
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
    // أداة تشخيص مش مسار إنتاج: بيكتب في جداول مؤقتة، وممنوع يشتغل في `production`
    // قبل أي قراءة أو كتابة (نفس مبدأ TIGRIS_TEST في النسخ).
    if cfg.environment == "production" {
        return Err(ApiError::Forbidden(
            "db-check أداة تشخيص — ممنوعة في الإنتاج",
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

//! المعالج المجدول: بينفّذ المهام المستحقة، وبيدوّر على الحالات اللي بتستحق إشعار.
//!
//! كل حاجة هنا **آمنة التكرار**: المفتاح الفريد في `notifications` و`jobs` هو اللي بيمنع
//! التكرار، مش توقيت التشغيل.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::parts::attendance::settings::int_setting_checked;
use crate::parts::security::routes::bound;
use crate::parts::security::session;
use crate::parts::time::cairo;
use super::{events, jobs, push};

/// نقطة الدخول من `#[event(scheduled)]`.
///
/// `force = false`: بيحترم `jobs.run_interval_minutes` — لو لسه مش مستحق، مفيش أي شغل.
/// `force = true`: تشغيل يدوي (مسار الإدارة/الاختبار) بيتخطى الفترة، وبيعيد الدورة كاملة.
pub async fn run(env: &Env, force: bool, req: Option<&Request>) -> Result<(), ApiError> {
    let db = jobs::db(env)?;
    // فترة التشغيل إعداد: القيمة الناقصة = خطأ ظاهر، مش قيمة مخبّية.
    let interval = int_setting_checked(env, "jobs.run_interval_minutes").await?;
    if !force && !claim_slot(&db, interval).await? {
        return Ok(());
    }
    if force {
        // التشغيل اليدوي بيسجل وقته برضه، عشان الدورة المجدولة اللي بعده تحترم الفترة.
        touch_slot(&db).await?;
    }
    let claimed = jobs::claim_due(&db, 50).await?;
    // حاجز الاختبار: بعد الحجز وقبل التنفيذ — بيثبت إن قفل المهمة (lease) هو اللي بيحمي الحالة.
    #[cfg(feature = "fault-injection")]
    if let Some(request) = req {
        if !claimed.is_empty() {
            crate::parts::security::routes::barrier(request, env, &db, "jobs_after_claim").await?;
        }
    }
    for job in claimed {
        let outcome = match job.kind.as_str() {
            jobs::KIND_RECEIPT_REMINDER => receipt_reminder(env, &db, &job).await,
            _ => Err(ApiError::Internal("job kind is not handled")),
        };
        match outcome {
            Ok(()) => jobs::finish_ok(&db, &job).await?,
            Err(error) => jobs::finish_err(&db, &job, &error.to_string()).await?,
        }
    }
    checkin_scan(env, &db, req).await?;
    month_ready_scan(env, &db, req).await?;
    queued_retry(env, &db, req).await?;
    Ok(())
}

/// بيحجز «دور» الـcron: بيرجع `true` لو الدورة مستحقة واتحجزت، و`false` لو لسه بدري.
///
/// الحجز ذري في جملة واحدة: دورتين متزامنتين مش هيشتغلوا الاتنين.
async fn claim_slot(db: &D1Database, interval_minutes: i64) -> Result<bool, ApiError> {
    // الصف بيتزرع هنا كمان (مش بس في الترحيل): قاعدة جديدة أو صف اتمسح ما يوقفش الدورة للأبد.
    crate::parts::security::routes::run_batch_n(
        db,
        vec![(
            "INSERT OR IGNORE INTO cron_state (name, last_run_at)
             VALUES ('jobs', '1970-01-01T00:00:00.000Z')",
            Vec::new(),
        )],
    )
    .await
    .map_err(|_| ApiError::Internal("failed to seed cron state"))?;
    let cutoff = session::iso_after_minutes(-interval_minutes);
    let rows = bound(
        db,
        "UPDATE cron_state
            SET last_run_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
          WHERE name = 'jobs' AND last_run_at <= ?1
         RETURNING last_run_at",
        &[wasm_bindgen::JsValue::from_str(&cutoff)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to claim cron slot"))?;
    let claimed = rows
        .results::<serde_json::Value>()
        .map_err(|_| ApiError::Internal("failed to decode cron slot"))?;
    Ok(!claimed.is_empty())
}

/// بيسجل وقت تشغيل يدوي (عشان الفترة تتحسب من آخر تشغيل فعلي، يدوي أو مجدول).
async fn touch_slot(db: &D1Database) -> Result<(), ApiError> {
    crate::parts::security::routes::run_batch_n(
        db,
        vec![(
            "INSERT INTO cron_state (name, last_run_at)
             VALUES ('jobs', strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(name) DO UPDATE SET last_run_at = excluded.last_run_at",
            Vec::new(),
        )],
    )
    .await
    .map(|_| ())
    .map_err(|_| ApiError::Internal("failed to record cron run"))
}

/// إشعارات فضلت `queued`/`failed`: بيعيد محاولة الدفع. الحجز الذري جوه `push::claim` هو اللي
/// بيمنع الإرسال المزدوج — الدالة دي بس بتختار المرشحين.
async fn queued_retry(env: &Env, db: &D1Database, req: Option<&Request>) -> Result<(), ApiError> {
    #[derive(Deserialize)]
    struct QueuedRow {
        id: String,
        user_id: String,
        title_ar: String,
        body_ar: String,
        data_json: String,
    }
    let rows = bound(
        db,
        "SELECT id, user_id, title_ar, body_ar, data_json FROM notifications
          WHERE status IN ('queued','failed') AND attempts < 5
          ORDER BY created_at LIMIT 50",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read retryable notifications"))?
    .results::<QueuedRow>()
    .map_err(|_| ApiError::Internal("failed to decode retryable notifications"))?;
    for row in rows {
        let item = push::Notification {
            id: row.id,
            user_id: row.user_id,
            title_ar: row.title_ar,
            body_ar: row.body_ar,
            data_json: row.data_json,
        };
        // الفشل هنا مش بيفشل الدورة: الصف بيفضل بحالته وبيتعاد في الدورة اللي بعدها.
        push::barrier_before_claim(env, db, req).await?;
        if let Ok(Some(lease)) = push::claim(db, &item.id).await {
            let _ = push::deliver(env, db, &item, &lease, req).await;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct ReceiptPayload {
    user_id: String,
    employee_id: String,
    expense_id: String,
}

/// مهمة تذكير استلام المصاريف: تذكير بس — **مفيش أي تغيير في حالة الطلب** (قرار ٣٠ ديسمبر).
async fn receipt_reminder(env: &Env, db: &D1Database, job: &jobs::Job) -> Result<(), ApiError> {
    let payload: ReceiptPayload = serde_json::from_str(&job.payload_json)
        .map_err(|_| ApiError::Internal("receipt reminder payload is invalid"))?;
    events::create(
        env,
        db,
        events::Draft {
            user_id: &payload.user_id,
            employee_id: Some(&payload.employee_id),
            kind: jobs::KIND_RECEIPT_REMINDER,
            title: "تذكير باستلام المصاريف",
            body: "المبلغ اللي طلبته اتبعت. لو استلمته، مفيش حاجة مطلوبة منك.",
            data_json: &format!("{{\"expense_id\":\"{}\",\"screen\":\"expenses\"}}", payload.expense_id),
            dedupe_key: &format!("expense_receipt_reminder:{}", payload.expense_id),
        },
        None,
    )
    .await?;
    Ok(())
}

#[derive(Deserialize)]
struct DueRow {
    employee_id: String,
    user_id: String,
    shift_id: String,
    start_time: String,
    shift_name: String,
}

/// تذكير البصم: مرة واحدة لكل (موظف + تاريخ + وردية)، بعد بداية الوردية + فترة السماح،
/// وبس لو ما بصمش ومالوش راحة معتمدة النهاردة.
async fn checkin_scan(env: &Env, db: &D1Database, req: Option<&Request>) -> Result<(), ApiError> {
    let grace = int_setting_checked(env, "jobs.checkin_grace_minutes").await?;
    let now_seconds = (Date::now().as_millis() / 1000) as i64;
    let local = cairo::format_local(cairo::utc_to_local(now_seconds));
    let today = local[..10].to_string();
    let now_minutes = minutes_of(&local[11..16]);
    let rows = bound(
        db,
        "SELECT e.id AS employee_id, u.id AS user_id, s.id AS shift_id, s.start_time, s.name_ar AS shift_name
           FROM employees e
           JOIN users u ON u.employee_id = e.id AND u.status = 'active'
           JOIN shifts s ON s.id = e.shift_id AND s.active = 1
          WHERE e.status = 'active'
            AND e.shift_id IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM attendance a
                             WHERE a.employee_id = e.id AND a.work_date = ?1)
            AND NOT EXISTS (SELECT 1 FROM rest_days r
                             WHERE r.employee_id = e.id AND r.work_date = ?1
                               AND r.status IN ('approved','attended'))",
        &[wasm_bindgen::JsValue::from_str(&today)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read due check-ins"))?
    .results::<DueRow>()
    .map_err(|_| ApiError::Internal("failed to decode due check-ins"))?;
    for row in rows {
        if now_minutes < minutes_of(&row.start_time) + grace {
            continue;
        }
        events::create(
            env,
            db,
            events::Draft {
                user_id: &row.user_id,
                employee_id: Some(&row.employee_id),
                kind: jobs::KIND_CHECKIN_REMINDER,
                title: "ما بصمتش لسه",
                body: &format!("وردية «{}» بدأت من {} دقيقة. سجّل بصمتك.", row.shift_name, grace),
                data_json: &format!(
                    "{{\"shift_id\":\"{}\",\"date\":\"{}\",\"screen\":\"attendance\"}}",
                    row.shift_id, today
                ),
                // مرة واحدة لكل (موظف + تاريخ + وردية).
                dedupe_key: &format!("checkin_reminder:{}:{}:{}", row.employee_id, today, row.shift_id),
            },
            req,
        )
        .await?;
    }
    Ok(())
}

/// «الشهر جاهز للقفل»: لأصحاب `payroll.lock`، من أول يوم في الشهر اللي بعده، مرة كل يوم
/// لحد ما يتقفل (المفتاح فيه الشهر والمستخدم واليوم).
async fn month_ready_scan(env: &Env, db: &D1Database, req: Option<&Request>) -> Result<(), ApiError> {
    let now_seconds = (Date::now().as_millis() / 1000) as i64;
    let local = cairo::format_local(cairo::utc_to_local(now_seconds));
    let today = local[..10].to_string();
    let month = previous_month(&today[..7]);
    #[derive(Deserialize)]
    struct StatusRow {
        status: Option<String>,
    }
    let status = bound(
        db,
        "SELECT status FROM payroll_months WHERE month = ?1",
        &[wasm_bindgen::JsValue::from_str(&month)],
    )?
    .first::<StatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read month status"))?
    .and_then(|row| row.status)
    .unwrap_or_else(|| "open".to_string());
    if status != "open" {
        return Ok(());
    }
    if !crate::parts::payroll::routes::blockers(db, &month).await?.is_empty() {
        return Ok(());
    }
    #[derive(Deserialize)]
    struct HolderRow {
        user_id: String,
    }
    let holders = bound(
        db,
        "SELECT DISTINCT u.id AS user_id
           FROM users u
          WHERE u.status = 'active'
            AND (EXISTS (SELECT 1 FROM role_permissions rp
                          WHERE rp.role_id = u.role_id AND rp.permission_key = 'payroll.lock')
              OR EXISTS (SELECT 1 FROM user_permissions up
                          WHERE up.user_id = u.id AND up.permission_key = 'payroll.lock'))",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read payroll.lock holders"))?
    .results::<HolderRow>()
    .map_err(|_| ApiError::Internal("failed to decode payroll.lock holders"))?;
    for holder in holders {
        events::create(
            env,
            db,
            events::Draft {
                user_id: &holder.user_id,
                employee_id: None,
                kind: jobs::KIND_MONTH_READY,
                title: "الشهر جاهز للقفل",
                body: &format!("شهر {} مفيش فيه معلقات. يقدر يتقفل ويتعمد.", month),
                data_json: &format!("{{\"month\":\"{month}\",\"screen\":\"payroll\"}}"),
                dedupe_key: &format!("month_ready_to_close:{}:{}:{}", month, holder.user_id, today),
            },
            req,
        )
        .await?;
    }
    Ok(())
}

fn minutes_of(hhmm: &str) -> i64 {
    let mut parts = hhmm.split(':');
    let hours = parts.next().and_then(|value| value.parse::<i64>().ok()).unwrap_or(0);
    let minutes = parts.next().and_then(|value| value.parse::<i64>().ok()).unwrap_or(0);
    hours * 60 + minutes
}

/// الشهر اللي قبل `YYYY-MM`.
fn previous_month(month: &str) -> String {
    let year: i64 = month[..4].parse().unwrap_or(2026);
    let month_number: i64 = month[5..7].parse().unwrap_or(1);
    if month_number == 1 {
        format!("{:04}-12", year - 1)
    } else {
        format!("{:04}-{:02}", year, month_number - 1)
    }
}

/// `POST /v1/admin/run-jobs` — تشغيل دورة من المعالج يدويًا (بتوكن الترحيل).
///
/// الـcron في الإنتاج بيشغّلها كل `jobs.run_interval_minutes`، والمسار ده للاختبار والمراقبة:
/// نفس الكود بالظبط، من غير أي سلوك خاص.
pub async fn run_now(req: &Request, env: &Env, cfg: &crate::config::Config) -> Result<Response, ApiError> {
    let expected = cfg
        .migrate_token
        .as_deref()
        .ok_or(ApiError::Forbidden("migrate token is not configured"))?;
    let provided = req
        .headers()
        .get("x-migrate-token")
        .map_err(|_| ApiError::Internal("failed to read migrate header"))?
        .unwrap_or_default();
    if !crate::secure::ct_eq(&provided, expected) {
        return Err(ApiError::Forbidden("bad migrate token"));
    }
    // حاجز الاختبار: بيوقف الدورة قبل ما تحجز أي مهمة، عشان نثبت إن الحجز الذري هو اللي
    // بيمنع التنفيذ المزدوج، مش إن دورة خلصت قبل التانية.
    #[cfg(feature = "fault-injection")]
    {
        let db = jobs::db(env)?;
        crate::parts::security::routes::barrier(req, env, &db, "jobs_pause").await?;
    }
    run(env, true, Some(req)).await?;
    crate::http::json(&serde_json::json!({ "ok": true, "forced": true }), 200)
}

/// `POST /v1/admin/tick` — نفس سلوك الـcron المجدول بالظبط (بيحترم `jobs.run_interval_minutes`).
pub async fn tick_now(req: &Request, env: &Env, cfg: &crate::config::Config) -> Result<Response, ApiError> {
    let expected = cfg
        .migrate_token
        .as_deref()
        .ok_or(ApiError::Forbidden("migrate token is not configured"))?;
    let provided = req
        .headers()
        .get("x-migrate-token")
        .map_err(|_| ApiError::Internal("failed to read migrate header"))?
        .unwrap_or_default();
    if !crate::secure::ct_eq(&provided, expected) {
        return Err(ApiError::Forbidden("bad migrate token"));
    }
    run(env, false, Some(req)).await?;
    #[derive(Deserialize)]
    struct LastRun {
        last_run_at: String,
    }
    let db = jobs::db(env)?;
    let last = bound(
        &db,
        "SELECT last_run_at FROM cron_state WHERE name = 'jobs'",
        &[],
    )?
    .first::<LastRun>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read cron state"))?
    .map(|row| row.last_run_at)
    .unwrap_or_default();
    crate::http::json(&serde_json::json!({ "ok": true, "last_run_at": last }), 200)
}

/// إشعار فوري عند اعتماد أو رفض مصروف.
pub async fn expense_event(
    env: &Env,
    db: &D1Database,
    approved: bool,
    user_id: &str,
    employee_id: &str,
    expense_id: &str,
    amount_piasters: i64,
    req: Option<&Request>,
) -> Result<(), ApiError> {
    if approved {
        events::expense_approved(env, db, user_id, employee_id, expense_id, amount_piasters, req).await?;
    } else {
        events::expense_rejected(env, db, user_id, employee_id, expense_id, req).await?;
    }
    Ok(())
}

/// بعد اعتماد أو رفض مصروف: دفع الإشعار اللي اتسجل في نفس المعاملة، وتجدول تذكير الاستلام
/// (للاعتماد بس — التذكير مش بيغيّر حالة الطلب).
pub async fn after_expense(
    env: &Env,
    db: &D1Database,
    expense_id: &str,
    approved: bool,
    employee_id: &str,
    req: Option<&Request>,
) -> Result<(), ApiError> {
    let key = if approved {
        format!("expense_approved:{expense_id}")
    } else {
        format!("expense_rejected:{expense_id}")
    };
    if let Some(item) = notification_by_key(db, &key).await? {
        // حجز ذري زي أي مسار إرسال تاني: اعتماد مصروف متزامن مع دورة cron ما يبعتش مرتين.
        push::barrier_before_claim(env, db, req).await?;
        if let Ok(Some(lease)) = push::claim(db, &item.id).await {
            let _ = push::deliver(env, db, &item, &lease, req).await;
        }
    }
    Ok(())
}

/// بيقرا إشعار بمفتاحه الفريد (للدفع بعد المعاملة).
async fn notification_by_key(db: &D1Database, key: &str) -> Result<Option<push::Notification>, ApiError> {
    #[derive(Deserialize)]
    struct Row {
        id: String,
        user_id: String,
        title_ar: String,
        body_ar: String,
        data_json: String,
    }
    let row = bound(
        db,
        "SELECT id, user_id, title_ar, body_ar, data_json FROM notifications WHERE dedupe_key = ?1",
        &[wasm_bindgen::JsValue::from_str(key)],
    )?
    .first::<Row>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read notification by key"))?;
    Ok(row.map(|row| push::Notification {
        id: row.id,
        user_id: row.user_id,
        title_ar: row.title_ar,
        body_ar: row.body_ar,
        data_json: row.data_json,
    }))
}


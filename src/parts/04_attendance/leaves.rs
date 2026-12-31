//! الجزء ٤ بند ٢ — طلبات الراحة الأسبوعية.
//!
//! القاعدة (٢٣–٢٤ ديسمبر ٢٠٢٦، ونطاق البند اللي صاحب النظام وافق عليه حرفيًا):
//! - نوع واحد بس: يوم الراحة الأسبوعي، مدفوع (`leave.paid`).
//! - موظف ملفه فيه يوم راحة ثابت: مفيش طلب (`leave.require_request_when_fixed`).
//!   موظف ملفه مفيش فيه يوم: بيطلب لنفسه، والمشرف العام يقدر يغيّر اليوم، وops يعتمد.
//! - الحد أسبوعيًا ١ وشهريًا ٤ (`leave.weekly_limit` / `leave.monthly_limit`) — من القاعدة.
//! - اعتماد المشرف العام مبدئي («جاري المراجعة») لحد اعتماد ops، إلا لو معاه
//!   `final.weekly_leave` فيبقى اعتماده نهائي. وops اعتماده نهائي دايمًا.
//! - اليوم المعتمد بيظهر في التقويم ومدفوع، إلا لو ops لغاه بسبب.
//! - مفيش راحة مدفوعة بعد ترك العمل أو الإيقاف (`leave.block_after_left` / `leave.block_when_suspended`).
//! - لو بصّم في يوم راحة معتمد: اليوم يتحسب حضور مدفوع، ويتحفظ كراحة حضرها، ويستحق يوم بديل
//!   (`leave.substitute_on_attendance`) — الرصيد بيتسجل هنا، واستهلاكه في حساب المرتب (الجزء ٦).

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::money::common::ensure_applied;
use crate::parts::attendance::approvals::{can_bypass, create_request};
use crate::parts::attendance::settings::{bool_setting, int_setting_checked};
use crate::parts::money::common as money_common;
use crate::parts::security::routes::{bound, require, run_batch_n, UserRow};
use crate::parts::time::cairo;
use crate::parts::time::rules::parse_utc;

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// تاريخ اليوم بتوقيت القاهرة (التوقيت المعتمد في كل حسابات السيرفر).
pub fn today_cairo() -> Result<String, ApiError> {
    let now = crate::parts::security::session::iso_after_minutes(0);
    let seconds = parse_utc(&now).ok_or(ApiError::Internal("failed to read the clock"))?;
    Ok(cairo::format_local(cairo::utc_to_local(seconds))[..10].to_string())
}

/// ٠ = الأحد … ٦ = السبت (نفس ترتيب `weekly_off_day`).
fn weekday_of(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// أول يوم في الأسبوع اللي فيه التاريخ ده، حسب `leave.week_start_day`.
fn week_start(days: i64, week_start_day: i64) -> i64 {
    days - (weekday_of(days) - week_start_day).rem_euclid(7)
}

fn month_of(date: &str) -> &str {
    &date[..7]
}

#[derive(Deserialize)]
struct EmployeeRow {
    id: String,
    status: String,
    weekly_off_day: Option<i64>,
    supervisor_id: Option<String>,
}

async fn employee(db: &worker::D1Database, id: &str) -> Result<EmployeeRow, ApiError> {
    bound(
        db,
        "SELECT id, status, weekly_off_day, supervisor_id FROM employees WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<EmployeeRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .ok_or(ApiError::NotFound)
}

/// المشرف العام بيتعامل مع موظفينه بس (`employees.supervisor_id`).
fn gs_owns(actor: &UserRow, employee: &EmployeeRow) -> bool {
    match (actor.role_code.as_str(), actor.employee_id.as_deref()) {
        ("gs", Some(own)) => employee.supervisor_id.as_deref() == Some(own),
        _ => false,
    }
}

#[derive(Deserialize, serde::Serialize)]
struct RequestRow {
    id: String,
    employee_id: String,
    day_of_week: i64,
    effective_from: String,
    status: String,
    requested_by_user_id: Option<String>,
    decided_by_user_id: Option<String>,
    decided_at: Option<String>,
    decision_reason: Option<String>,
    created_at: String,
}

const REQUEST_COLUMNS: &str = "id, employee_id, day_of_week, effective_from, status,
     requested_by_user_id, decided_by_user_id, decided_at, decision_reason, created_at";

fn audit(
    actor: &UserRow,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    old_value: String,
    new_value: String,
) -> (&'static str, Vec<wasm_bindgen::JsValue>) {
    (
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&actor.role_code),
            wasm_bindgen::JsValue::from_str(action),
            wasm_bindgen::JsValue::from_str(entity_type),
            wasm_bindgen::JsValue::from_str(entity_id),
            wasm_bindgen::JsValue::from_str(&old_value),
            wasm_bindgen::JsValue::from_str(&new_value),
        ],
    )
}

/// فحص التاريخ المسموح للطلب: مش في الماضي، وجوه نافذة `leave.request_window_weeks`.
async fn check_window(env: &Env, date: &str) -> Result<(), ApiError> {
    let local = cairo::parse_local(date)
        .ok_or(ApiError::Validation("التاريخ غير صالح"))?;
    let days = local.div_euclid(86_400);
    let week_start_day = int_setting_checked(env, "leave.week_start_day").await?;
    let window_weeks = int_setting_checked(env, "leave.request_window_weeks").await?;

    let today = today_cairo()?;
    let today_days = cairo::parse_local(&today)
        .ok_or(ApiError::Internal("failed to read the clock"))?
        .div_euclid(86_400);
    if days < today_days {
        return Err(ApiError::Validation("مينفعش تطلب يوم راحة في الماضي"));
    }
    let first = week_start(today_days, week_start_day);
    let last = first + (window_weeks + 1) * 7;
    if days >= last {
        return Err(ApiError::Validation("الطلب مسموح للأسبوع الحالي بس"));
    }
    Ok(())
}

/// فحص الحد الأسبوعي والشهري (المعلّق والمعتمد بيتحسبوا).
async fn check_limits(
    env: &Env,
    db: &worker::D1Database,
    employee_id: &str,
    date: &str,
    ignore_request_id: Option<&str>,
) -> Result<(), ApiError> {
    let local = cairo::parse_local(date).ok_or(ApiError::Validation("التاريخ غير صالح"))?;
    let days = local.div_euclid(86_400);
    let week_start_day = int_setting_checked(env, "leave.week_start_day").await?;
    let weekly_limit = int_setting_checked(env, "leave.weekly_limit").await?;
    let monthly_limit = int_setting_checked(env, "leave.monthly_limit").await?;
    let first = week_start(days, week_start_day);
    let last = first + 7;

    #[derive(Deserialize)]
    struct CountRow {
        c: i64,
    }

    let in_week = bound(
        db,
        "SELECT count(*) AS c FROM rest_day_requests
          WHERE employee_id = ?1 AND status IN ('pending','approved')
            AND effective_from >= ?2 AND effective_from < ?3 AND id <> ?4",
        &[
            wasm_bindgen::JsValue::from_str(employee_id),
            wasm_bindgen::JsValue::from_str(&date_from_days(first)),
            wasm_bindgen::JsValue::from_str(&date_from_days(last)),
            wasm_bindgen::JsValue::from_str(ignore_request_id.unwrap_or("")),
        ],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to count weekly leave"))?
    .map(|row| row.c)
    .unwrap_or(0);
    if in_week >= weekly_limit {
        return Err(ApiError::Conflict("الحد الأسبوعي للراحة اتعدى"));
    }

    let month = month_of(date).to_string();
    let in_month = bound(
        db,
        "SELECT count(*) AS c FROM rest_day_requests
          WHERE employee_id = ?1 AND status IN ('pending','approved')
            AND substr(effective_from, 1, 7) = ?2 AND id <> ?3",
        &[
            wasm_bindgen::JsValue::from_str(employee_id),
            wasm_bindgen::JsValue::from_str(&month),
            wasm_bindgen::JsValue::from_str(ignore_request_id.unwrap_or("")),
        ],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to count monthly leave"))?
    .map(|row| row.c)
    .unwrap_or(0);
    if in_month >= monthly_limit {
        return Err(ApiError::Conflict("الحد الشهري للراحة اتعدى"));
    }
    Ok(())
}

fn date_from_days(days: i64) -> String {
    cairo::format_local(days * 86_400)[..10].to_string()
}

/// فحص إن اليوم مش مسجّل راحة أصلاً (معتمد أو محضور).
async fn check_no_rest_day(
    db: &worker::D1Database,
    employee_id: &str,
    date: &str,
) -> Result<(), ApiError> {
    let existing = bound(
        db,
        "SELECT id FROM rest_days WHERE employee_id = ?1 AND work_date = ?2 AND status <> 'cancelled'",
        &[
            wasm_bindgen::JsValue::from_str(employee_id),
            wasm_bindgen::JsValue::from_str(date),
        ],
    )?
    .first::<IdRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read rest days"))?;
    if existing.is_some() {
        return Err(ApiError::Conflict("اليوم ده مسجّل راحة بالفعل"));
    }
    Ok(())
}

#[derive(Deserialize)]
struct IdRow {
    id: String,
}

#[derive(Deserialize)]
struct CreateBody {
    date: String,
}

/// `POST /v1/leaves` — الموظف بيطلب يوم راحة لنفسه.
pub async fn create_leave(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "leaves.request.own").await?;
    let employee_id = actor
        .employee_id
        .clone()
        .ok_or(ApiError::Forbidden("الحساب ده مش مربوط بملف موظف"))?;
    let body: CreateBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الطلب غير صحيحة"))?;
    let date = body.date.trim().to_string();
    let db = db(env)?;
    let employee = employee(&db, &employee_id).await?;

    if employee.status == "left" && bool_setting(env, "leave.block_after_left").await? {
        return Err(ApiError::Forbidden("مفيش راحة مدفوعة بعد ترك العمل"));
    }
    if employee.status == "suspended" && bool_setting(env, "leave.block_when_suspended").await? {
        return Err(ApiError::Forbidden("مفيش راحة مدفوعة أثناء الإيقاف"));
    }
    // يوم ثابت في الملف = مفيش طلب: قاعدة مكتوبة، ومفيش إعداد يقدر يلغيها.
    if employee.weekly_off_day.is_some() {
        return Err(ApiError::Conflict("يوم راحتك ثابت في ملفك — مفيش طلب"));
    }
    // الشهر المقفول ما يتطلبش فيه راحة (الجزء ٧).
    crate::parts::money::common::ensure_month_open(&db, &date).await?;
    check_window(env, &date).await?;
    check_limits(env, &db, &employee_id, &date, None).await?;
    check_no_rest_day(&db, &employee_id, &date).await?;

    let local = cairo::parse_local(&date).ok_or(ApiError::Validation("التاريخ غير صالح"))?;
    let day_of_week = weekday_of(local.div_euclid(86_400));
    let id = crate::parts::security::session::uuid_like()?;

    // الحدود بتتحسب جوه الـINSERT نفسه: الفحص والكتابة في جملة واحدة، فطلبين متزامنين
    // مستحيل يعدّوا الحد (الفحص المنفصل فوق لسه موجود لرسالة واضحة، لكنه مش الحارس).
    let days = local.div_euclid(86_400);
    let week_start_day = int_setting_checked(env, "leave.week_start_day").await?;
    let weekly_limit = int_setting_checked(env, "leave.weekly_limit").await?;
    let monthly_limit = int_setting_checked(env, "leave.monthly_limit").await?;
    let first = week_start(days, week_start_day);
    let week_first = date_from_days(first);
    let week_last = date_from_days(first + 7);
    let month = month_of(&date).to_string();

    run_batch_n(
        &db,
        vec![
            (
                "INSERT INTO rest_day_requests (id, employee_id, day_of_week, effective_from, requested_by_user_id)
                 SELECT ?1, ?2, ?3, ?4, ?5
                  WHERE (SELECT count(*) FROM rest_day_requests
                          WHERE employee_id = ?2 AND status IN ('pending','approved')
                            AND effective_from >= ?6 AND effective_from < ?7) < ?8
                    AND (SELECT count(*) FROM rest_day_requests
                          WHERE employee_id = ?2 AND status IN ('pending','approved')
                            AND substr(effective_from, 1, 7) = ?9) < ?10",
                vec![
                    wasm_bindgen::JsValue::from_str(&id),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_f64(day_of_week as f64),
                    wasm_bindgen::JsValue::from_str(&date),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&week_first),
                    wasm_bindgen::JsValue::from_str(&week_last),
                    wasm_bindgen::JsValue::from_f64(weekly_limit as f64),
                    wasm_bindgen::JsValue::from_str(&month),
                    wasm_bindgen::JsValue::from_f64(monthly_limit as f64),
                ],
            ),
            // التدقيق بس لو الطلب اتحجز فعلًا.
            (
                "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
                 SELECT ?1, ?2, 'leave.requested', 'rest_day_request', ?3, 'none', ?4
                  WHERE EXISTS (SELECT 1 FROM rest_day_requests WHERE id = ?3)",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&actor.role_code),
                    wasm_bindgen::JsValue::from_str(&id),
                    wasm_bindgen::JsValue::from_str(&date),
                ],
            ),
        ],
    )
    .await
    .map_err(|_| ApiError::Conflict("الحد الأسبوعي للراحة اتعدى"))?;

    // الحارس: لو الجملة الشرطية ما حجزتش (حد اتعدى في نفس اللحظة)، الطلب مش موجود.
    #[derive(Deserialize)]
    struct ExistsRow {
        c: i64,
    }
    let stored = bound(
        &db,
        "SELECT count(*) AS c FROM rest_day_requests WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(&id)],
    )?
    .first::<ExistsRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read leave request"))?
    .map(|row| row.c)
    .unwrap_or(0);
    if stored == 0 {
        return Err(ApiError::Conflict("الحد الأسبوعي أو الشهري للراحة اتعدى"));
    }

    http::json(
        &serde_json::json!({
            "id": id,
            "employee_id": employee_id,
            "date": date,
            "day_of_week": day_of_week,
            "status": "pending",
        }),
        201,
    )
}

async fn load_request(db: &worker::D1Database, id: &str) -> Result<RequestRow, ApiError> {
    bound(
        db,
        &format!("SELECT {REQUEST_COLUMNS} FROM rest_day_requests WHERE id = ?1"),
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<RequestRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read leave request"))?
    .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct ChangeBody {
    date: String,
}

/// `PATCH /v1/leaves/:id` — المشرف العام (موظفينه) أو ops بيغيّر اليوم وهو معلّق.
pub async fn change_leave(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "leaves.approve").await?;
    let body: ChangeBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات التغيير غير صحيحة"))?;
    let date = body.date.trim().to_string();
    let db = db(env)?;
    let row = load_request(&db, id).await?;
    if row.status != "pending" {
        return Err(ApiError::Conflict("الطلب اتحسم — مفيش تعديل"));
    }
    let employee = employee(&db, &row.employee_id).await?;
    if actor.role_code != "ops" && !gs_owns(&actor, &employee) {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }
    // الطلب اللي عليه موافقة معلّقة اتقفل: التاريخ اللي المشرف وافق عليه مايتغيّرش.
    #[derive(Deserialize)]
    struct PendingRow {
        c: i64,
    }
    let pending = bound(
        &db,
        "SELECT count(*) AS c FROM approval_requests
          WHERE kind = 'weekly_leave' AND entity_id = ?1 AND status = 'pending'",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<PendingRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read pending approvals"))?
    .map(|row| row.c)
    .unwrap_or(0);
    if pending > 0 {
        return Err(ApiError::Conflict("الطلب عليه موافقة معلّقة — مايتعدلش لحد ما تتحسم"));
    }
    check_window(env, &date).await?;
    check_limits(env, &db, &row.employee_id, &date, Some(id)).await?;

    let local = cairo::parse_local(&date).ok_or(ApiError::Validation("التاريخ غير صالح"))?;
    let day_of_week = weekday_of(local.div_euclid(86_400));
    run_batch_n(
        &db,
        vec![
            (
                "UPDATE rest_day_requests
                    SET day_of_week = ?1, effective_from = ?2,
                        changed_by_user_id = ?3, changed_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                  WHERE id = ?4 AND status = 'pending'",
                vec![
                    wasm_bindgen::JsValue::from_f64(day_of_week as f64),
                    wasm_bindgen::JsValue::from_str(&date),
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(id),
                ],
            ),
            audit(
                &actor,
                "leave.changed",
                "rest_day_request",
                id,
                row.effective_from.clone(),
                date.clone(),
            ),
        ],
    )
    .await?;

    http::json(&serde_json::json!({ "id": id, "date": date, "day_of_week": day_of_week, "status": "pending" }), 200)
}

#[derive(Deserialize)]
struct DecisionBody {
    reason: Option<String>,
}

/// اعتماد الطلب فعليًا: اليوم يبقى معتمد في `rest_days` والطلب يتحسم.
fn apply_approval(
    actor: &UserRow,
    row: &RequestRow,
    reason: Option<&str>,
) -> Vec<(&'static str, Vec<wasm_bindgen::JsValue>)> {
    let rest_day_id = crate::parts::security::session::uuid_like().unwrap_or_default();
    vec![
        (
            "INSERT INTO rest_days (id, employee_id, work_date, status, source, rest_day_request_id,
                                    created_by_user_id, approved_by_user_id, approved_at)
             VALUES (?1, ?2, ?3, 'approved', 'request', ?4, ?5, ?6,
                     strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            vec![
                wasm_bindgen::JsValue::from_str(&rest_day_id),
                wasm_bindgen::JsValue::from_str(&row.employee_id),
                wasm_bindgen::JsValue::from_str(&row.effective_from),
                wasm_bindgen::JsValue::from_str(&row.id),
                wasm_bindgen::JsValue::from_str(&row.requested_by_user_id.clone().unwrap_or_default()),
                wasm_bindgen::JsValue::from_str(&actor.id),
            ],
        ),
        (
            "UPDATE rest_day_requests
                SET status = 'approved', decided_by_user_id = ?1,
                    decided_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), decision_reason = ?2
              WHERE id = ?3 AND status = 'pending'",
            vec![
                wasm_bindgen::JsValue::from_str(&actor.id),
                match reason {
                    Some(text) => wasm_bindgen::JsValue::from_str(text),
                    None => wasm_bindgen::JsValue::NULL,
                },
                wasm_bindgen::JsValue::from_str(&row.id),
            ],
        ),
        audit(
            actor,
            "leave.approved",
            "rest_day_request",
            &row.id,
            "pending".into(),
            row.effective_from.clone(),
        ),
    ]
}

fn apply_rejection(
    actor: &UserRow,
    row: &RequestRow,
    reason: Option<&str>,
) -> Vec<(&'static str, Vec<wasm_bindgen::JsValue>)> {
    vec![
        (
            "UPDATE rest_day_requests
                SET status = 'rejected', decided_by_user_id = ?1,
                    decided_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), decision_reason = ?2
              WHERE id = ?3 AND status = 'pending'",
            vec![
                wasm_bindgen::JsValue::from_str(&actor.id),
                match reason {
                    Some(text) => wasm_bindgen::JsValue::from_str(text),
                    None => wasm_bindgen::JsValue::NULL,
                },
                wasm_bindgen::JsValue::from_str(&row.id),
            ],
        ),
        audit(
            actor,
            "leave.rejected",
            "rest_day_request",
            &row.id,
            "pending".into(),
            row.effective_from.clone(),
        ),
    ]
}

/// `POST /v1/leaves/:id/approve` — ops أو حامل `final.weekly_leave` بينفّذ، وغيرهم بيبعت طلب لـops.
pub async fn approve_leave(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    decide_leave(&mut req, env, id, true).await
}

/// `POST /v1/leaves/:id/reject` — نفس التدفق، والنتيجة مرفوض.
pub async fn reject_leave(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    decide_leave(&mut req, env, id, false).await
}

async fn decide_leave(
    req: &mut Request,
    env: &Env,
    id: &str,
    approve: bool,
) -> Result<Response, ApiError> {
    let actor = require(req, env, "leaves.approve").await?;
    let body: DecisionBody = req.json().await.unwrap_or(DecisionBody { reason: None });
    let db = db(env)?;
    let row = load_request(&db, id).await?;
    // قرار على طلب تاريخه جوّه شهر مقفول = مرفوض (الجزء ٧).
    crate::parts::money::common::ensure_month_open(&db, &row.effective_from).await?;
    if row.status != "pending" {
        return Err(ApiError::Conflict("الطلب اتحسم قبل كده"));
    }
    let employee = employee(&db, &row.employee_id).await?;
    let is_ops = actor.role_code == "ops";
    if !is_ops && !gs_owns(&actor, &employee) {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }
    if row.requested_by_user_id.as_deref() == Some(actor.id.as_str()) {
        return Err(ApiError::Forbidden("ممنوع تعتمد طلبك انت"));
    }

    // المشرف العام من غير مفتاح التجاوز: اعتماده مبدئي — الطلب بيروح لـops («جاري المراجعة»).
    let final_now = is_ops || can_bypass(env, &actor, "weekly_leave").await?;
    if !final_now {
        let payload = serde_json::json!({
            "rest_day_request_id": row.id,
            "work_date": row.effective_from,
            "action": if approve { "approve" } else { "reject" },
            "reason": body.reason,
        });
        let request_id = create_request(env, &actor, "weekly_leave", Some(&row.employee_id), Some(&row.id), &payload).await?;
        return http::json(
            &serde_json::json!({
                "status": "pending_approval",
                "request_ids": [request_id],
                "leave_request_id": row.id,
            }),
            202,
        );
    }

    if approve {
        check_no_rest_day(&db, &row.employee_id, &row.effective_from).await?;
    }
    let statements = if approve {
        apply_approval(&actor, &row, body.reason.as_deref())
    } else {
        apply_rejection(&actor, &row, body.reason.as_deref())
    };
    let changed = run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("الطلب اتحسم في نفس اللحظة — أعد القراءة"))?;
    ensure_applied(&changed, "الطلب اتحسم في نفس اللحظة — أعد القراءة")?;

    http::json(
        &serde_json::json!({
            "id": row.id,
            "status": if approve { "approved" } else { "rejected" },
            "date": row.effective_from,
            "decided_by_role": actor.role_code,
        }),
        200,
    )
}

#[derive(Deserialize)]
struct CancelBody {
    reason: String,
}

/// `POST /v1/rest-days/:id/cancel` — ops بس، بسبب مسجل (المعتمد مدفوع إلا لو الأدمن لغاه).
pub async fn cancel_rest_day(mut req: Request, env: &Env, id: &str) -> Result<Response, ApiError> {
    let actor = require(&req, env, "settings.edit").await?;
    if actor.role_code != "ops" {
        return Err(ApiError::Forbidden("إلغاء راحة معتمدة لمدير التشغيل بس"));
    }
    let body: CancelBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات الإلغاء غير صحيحة"))?;
    let reason = body.reason.trim().to_string();
    if reason.chars().count() < 3 {
        return Err(ApiError::Validation("سبب الإلغاء مطلوب"));
    }
    let db = db(env)?;

    #[derive(Deserialize)]
    struct RestRow {
        id: String,
        employee_id: String,
        work_date: String,
        status: String,
    }
    let row = bound(
        &db,
        "SELECT id, employee_id, work_date, status FROM rest_days WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<RestRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read rest day"))?
    .ok_or(ApiError::NotFound)?;
    if row.status != "approved" {
        return Err(ApiError::Conflict("اليوم مش معتمد — مفيش إلغاء"));
    }
    // بند ١٨: إلغاء راحة معتمدة كان بيمشي على شهر مقفول. القراءة دي للرسالة الواضحة بس؛
    // القرار الحقيقي **جوه** جملة التحديث (شرط عدم وجود شهر مقفول)، فالسباق مع القفل
    // ما يعديش: يا الشهر مقفول قبل التحديث فيرجع ٤٠٩، يا التحديث بيحصل قبل القفل.
    money_common::ensure_month_open(&db, &row.work_date).await?;

    run_batch_n(
        &db,
        vec![
            (
                "UPDATE rest_days
                    SET status = 'cancelled', cancelled_by_user_id = ?1,
                        cancelled_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), cancel_reason = ?2
                  WHERE id = ?3 AND status = 'approved'
                    AND NOT EXISTS (SELECT 1 FROM payroll_months m
                                     WHERE m.month = substr(?4, 1, 7) AND m.status <> 'open')",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    wasm_bindgen::JsValue::from_str(&reason),
                    wasm_bindgen::JsValue::from_str(id),
                    wasm_bindgen::JsValue::from_str(&row.work_date),
                ],
            ),
            // حارس الصفوف: لو مفيش صف اتغيّر (سباق مع القفل)، الجملة دي بتكسر المعاملة.
            (
                "INSERT INTO audit_log (actor_user_id, action, entity_type) SELECT NULL, 'leaves.cancel_rest_day_conflict', 'rest_day' WHERE changes() = 0",
                Vec::new(),
            ),
            audit(&actor, "rest_day.cancelled", "rest_day", id, "approved".into(), reason),
        ],
    )
    .await
    .map_err(|_| ApiError::Conflict("الشهر مقفول أو الراحة اتغيّرت — مفيش إلغاء"))?;

    http::json(
        &serde_json::json!({ "id": row.id, "employee_id": row.employee_id, "date": row.work_date, "status": "cancelled" }),
        200,
    )
}

/// `GET /v1/leaves?employee_id=&month=` — طلبات الشهر + أيام الراحة المعتمدة (التقويم).
pub async fn list_leaves(req: &Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(req, env, "attendance.view.all").await?;
    let url = req.url().map_err(|_| ApiError::Internal("failed to read the URL"))?;
    let mut employee_id = String::new();
    let mut month = String::new();
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "employee_id" => employee_id = value.to_string(),
            "month" => month = value.to_string(),
            _ => {}
        }
    }
    if employee_id.is_empty() || month.len() != 7 {
        return Err(ApiError::Validation("لازم employee_id و month=YYYY-MM"));
    }
    let db = db(env)?;
    let target = employee(&db, &employee_id).await?;
    if actor.role_code != "ops" && !gs_owns(&actor, &target) {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }

    let requests = bound(
        &db,
        &format!(
            "SELECT {REQUEST_COLUMNS} FROM rest_day_requests
              WHERE employee_id = ?1 AND substr(effective_from, 1, 7) = ?2
              ORDER BY effective_from"
        ),
        &[
            wasm_bindgen::JsValue::from_str(&employee_id),
            wasm_bindgen::JsValue::from_str(&month),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read leave requests"))?
    .results::<RequestRow>()
    .map_err(|_| ApiError::Internal("failed to read leave requests"))?;

    #[derive(Deserialize, serde::Serialize)]
    struct RestDayRow {
        id: String,
        work_date: String,
        status: String,
        source: String,
    }
    let rest_days = bound(
        &db,
        "SELECT id, work_date, status, source FROM rest_days
          WHERE employee_id = ?1 AND substr(work_date, 1, 7) = ?2 ORDER BY work_date",
        &[
            wasm_bindgen::JsValue::from_str(&employee_id),
            wasm_bindgen::JsValue::from_str(&month),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read rest days"))?
    .results::<RestDayRow>()
    .map_err(|_| ApiError::Internal("failed to read rest days"))?;

    // أرصدة الأيام البديلة (اللي حضر في يوم راحته) — استهلاكها في حساب المرتب (الجزء ٦).
    #[derive(Deserialize, serde::Serialize)]
    struct SubstituteRow {
        id: String,
        rest_day_id: String,
        work_date: String,
        status: String,
    }
    let substitutes = bound(
        &db,
        "SELECT id, rest_day_id, work_date, status FROM rest_day_substitutes
          WHERE employee_id = ?1 AND month = ?2 ORDER BY work_date",
        &[
            wasm_bindgen::JsValue::from_str(&employee_id),
            wasm_bindgen::JsValue::from_str(&month),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read substitutes"))?
    .results::<SubstituteRow>()
    .map_err(|_| ApiError::Internal("failed to read substitutes"))?;

    http::json(
        &serde_json::json!({
            "employee_id": employee_id,
            "month": month,
            "requests": requests,
            "rest_days": rest_days,
            "substitutes": substitutes,
        }),
        200,
    )
}

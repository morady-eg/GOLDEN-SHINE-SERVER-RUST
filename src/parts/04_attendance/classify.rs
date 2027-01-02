//! الجزء ٤ بند ٣ — البصمة وتحديد حالة اليوم (classify) والمراجعة.
//!
//! القواعد من مواصفة صاحب النظام، وكل قيمة من `settings` / `attendance_rules`:
//! - بره **كل** مواقع الشركة = رفض وما تتسجلش (`attendance.reject_outside_company`).
//! - موقع تاني من مواقع الشركة والملف فيه موقع ووردية = تتسجل + مراجعة على أقرب وردية
//!   (`attendance.reject_out_of_site` = ٠، قرار ٢٩ ديسمبر اللي بيغلب قاعدة ٢٣ ديسمبر).
//! - موظف بلا وردية في ملفه: السيرفر يختار أقرب وردية للموقع؛ أبعد من الحد أو تعادل = مراجعة.
//! - موقع بلا ورديات = مراجعة. أوفلاين = مراجعة. دقة GPS ضعيفة = مراجعة.
//! - البصمة على يوم بدايتها إلا لو الوردية بدأت قبل نص الليل → يوم بداية الوردية مع التأخير.
//! - بصمة واحدة في اليوم، ومفيش بصمة خروج.
//! - يوم المراجعة مالوش أي أثر لحد قرار ops؛ والمرفوض = غياب، والمعدّل = حضور والأصل محفوظ.
//! - «لم يسجل بعد» → «غياب» لما نافذة الوردية تقفل.
//! - بصمة في يوم راحة معتمد = حضور مدفوع + راحة حضرها + رصيد بديل.

use serde::{Deserialize, Serialize};
use worker::*;

use crate::error::ApiError;
use crate::http;
use crate::parts::attendance::settings::{bool_setting, int_setting_checked};
use crate::parts::security::routes::{bound, require, run_batch_n, UserRow};
use crate::parts::time::cairo;
use crate::parts::time::rules::{parse_utc, resolve_rules, shift_window, Rules};

fn db(env: &Env) -> Result<worker::D1Database, ApiError> {
    env.d1("DB")
        .map_err(|_| ApiError::Internal("D1 binding DB is missing"))
}

/// المسافة بين نقطتين بالمتر (هافرسين).
pub fn distance_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().asin()
}

#[derive(Deserialize)]
struct EmployeeRow {
    id: String,
    site_id: Option<String>,
    shift_id: Option<String>,
    status: String,
    hired_at: String,
    left_at: Option<String>,
}

async fn load_employee(db: &worker::D1Database, id: &str) -> Result<EmployeeRow, ApiError> {
    bound(
        db,
        "SELECT id, site_id, shift_id, status, hired_at, left_at FROM employees WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<EmployeeRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct SiteRow {
    id: String,
    lat: f64,
    lng: f64,
    second_lat: Option<f64>,
    second_lng: Option<f64>,
    radius_m: i64,
}

/// أقرب موقع من مواقع الشركة للنقطة، والمسافة ليه.
async fn nearest_site(
    db: &worker::D1Database,
    lat: f64,
    lng: f64,
) -> Result<Option<(SiteRow, f64)>, ApiError> {
    let sites = bound(
        db,
        "SELECT id, lat, lng, second_lat, second_lng, radius_m FROM sites WHERE status = 'active'",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read sites"))?
    .results::<SiteRow>()
    .map_err(|_| ApiError::Internal("failed to read sites"))?;

    let mut best: Option<(SiteRow, f64)> = None;
    for site in sites {
        let mut distance = distance_m(lat, lng, site.lat, site.lng);
        if let (Some(second_lat), Some(second_lng)) = (site.second_lat, site.second_lng) {
            let second = distance_m(lat, lng, second_lat, second_lng);
            if second < distance {
                distance = second;
            }
        }
        if best.as_ref().map(|(_, current)| distance < *current).unwrap_or(true) {
            best = Some((site, distance));
        }
    }
    Ok(best)
}

#[derive(Deserialize)]
struct ShiftAtSiteRow {
    id: String,
    start_time: String,
    is_primary: i64,
}

#[derive(Deserialize)]
struct ShiftRow {
    id: String,
    start_time: String,
    #[serde(default)]
    duration_min: i64,
}

async fn site_shifts(
    db: &worker::D1Database,
    site_id: &str,
) -> Result<Vec<ShiftAtSiteRow>, ApiError> {
    Ok(bound(
        db,
        "SELECT s.id, s.start_time, ss.is_primary
           FROM site_shifts ss JOIN shifts s ON s.id = ss.shift_id
          WHERE ss.site_id = ?1 AND s.active = 1
          ORDER BY ss.is_primary DESC, s.start_time",
        &[wasm_bindgen::JsValue::from_str(site_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read site shifts"))?
    .results::<ShiftAtSiteRow>()
    .map_err(|_| ApiError::Internal("failed to read site shifts"))?)
}

async fn shift_row(db: &worker::D1Database, id: &str) -> Result<Option<ShiftRow>, ApiError> {
    bound(
        db,
        "SELECT id, start_time, duration_min FROM shifts WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<ShiftRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read shift"))
}

/// نافذة وردية على تاريخ محلي: (بداية UTC بالثواني، فتح، قفل).
fn window_seconds(date: &str, start_time: &str, rules: &Rules) -> Option<(i64, i64, i64)> {
    let local = format!("{date}T{start_time}");
    let (start, opens, closes) = shift_window(&local, rules).ok()?;
    Some((
        parse_utc(&start)?,
        parse_utc(&opens)?,
        parse_utc(&closes)?,
    ))
}

fn date_of_utc(seconds: i64) -> String {
    cairo::format_local(cairo::utc_to_local(seconds))[..10].to_string()
}

fn add_days(date: &str, days: i64) -> String {
    let local = match cairo::parse_local(date) {
        Some(value) => value,
        None => return date.to_string(),
    };
    let next = local + days * 86_400;
    cairo::format_local(next)[..10].to_string()
}

/// نتيجة اختيار الوردية: (الوردية، يوم العمل، دقايق التأخير، هل محتاجة مراجعة، السبب).
struct ShiftChoice {
    shift_id: Option<String>,
    work_date: String,
    late_minutes: i64,
    review_reason: Option<String>,
}

/// بيختار الوردية اللي البصمة بتتحسب عليها.
///
/// - لو الموظف عنده وردية في ملفه وبصم في موقعه: ورديته هي الوردية.
/// - غير كده: أقرب وردية للموقع اللي نافذتها مفتوحة؛ لو مفيش، أقرب وردية في الحد
///   (`attendance.nearest_shift_max_minutes`) بمراجعة؛ ولو أبعد أو تعادل → مراجعة بلا وردية.
fn choose_shift(
    candidates: &[(String, String)],
    check_in: i64,
    check_date: &str,
    rules: &Rules,
    max_minutes: i64,
    tie_minutes: i64,
    own_shift: Option<&str>,
) -> ShiftChoice {
    let mut open: Vec<(String, i64, i64)> = Vec::new();
    let mut nearest: Vec<(String, i64, i64)> = Vec::new();
    for (shift_id, start_time) in candidates {
        for offset in [0i64, -1] {
            let date = if offset == 0 {
                check_date.to_string()
            } else {
                add_days(check_date, offset)
            };
            let Some((start, opens, closes)) = window_seconds(&date, start_time, rules) else {
                continue;
            };
            let distance = (check_in - start).abs();
            nearest.push((shift_id.clone(), start, distance));
            if check_in >= opens && check_in <= closes {
                open.push((shift_id.clone(), start, distance));
            }
        }
    }

    let pick = |rows: &Vec<(String, i64, i64)>| -> Option<(String, i64, i64)> {
        let mut sorted = rows.clone();
        sorted.sort_by_key(|row| row.2);
        sorted.first().cloned()
    };

    if let Some((shift_id, start, chosen_distance)) = pick(&open) {
        // تعادل بين ورديتين مفتوحتين = السيرفر مش قادر يحسم.
        // المقارنة بين **مسافتين** (مسافة الوردية المختارة ومسافة الوردية التانية)،
        // مش بين مسافة وتوقيت بداية الوردية — الخطأ ده كان بيخلي التعادل مايتكشفش.
        let tied = open
            .iter()
            .filter(|row| {
                row.0 != shift_id && (row.2 - chosen_distance).abs() <= tie_minutes * 60
            })
            .count();
        let work_date = date_of_utc(start);
        let late_minutes = ((check_in - start) / 60).max(0);
        return ShiftChoice {
            shift_id: Some(shift_id),
            work_date,
            late_minutes,
            review_reason: if tied > 0 {
                Some("مش قادر يحسم بين ورديتين".to_string())
            } else {
                None
            },
        };
    }

    match pick(&nearest) {
        Some((shift_id, start, distance)) if distance <= max_minutes * 60 => ShiftChoice {
            shift_id: Some(shift_id),
            work_date: date_of_utc(start),
            late_minutes: ((check_in - start) / 60).max(0),
            review_reason: Some("بصمة بره نافذة الوردية".to_string()),
        },
        Some(_) => ShiftChoice {
            shift_id: None,
            work_date: check_date.to_string(),
            late_minutes: 0,
            review_reason: Some("بصمة بعيدة عن أي وردية".to_string()),
        },
        None => ShiftChoice {
            shift_id: None,
            work_date: check_date.to_string(),
            late_minutes: 0,
            review_reason: Some("الموقع مفيهوش ورديات".to_string()),
        },
    }
}

#[derive(Deserialize)]
struct CheckInBody {
    lat: f64,
    lng: f64,
    accuracy_m: f64,
    captured_at: String,
    #[serde(default)]
    offline: bool,
    /// التطبيق بيبلّغ إن الموقع جاي من mock provider. أي بصمة كده بتروح مراجعة.
    #[serde(default)]
    mock: bool,
    #[serde(default)]
    site_id: Option<String>,
    #[serde(default)]
    client_uuid: Option<String>,
}

/// `POST /v1/attendance/check-in` — البصمة.
pub async fn check_in(mut req: Request, env: &Env) -> Result<Response, ApiError> {
    let actor = require(&req, env, "attendance.checkin").await?;
    let employee_id = actor
        .employee_id
        .clone()
        .ok_or(ApiError::Forbidden("الحساب ده مش مربوط بملف موظف"))?;
    let body: CheckInBody = req
        .json()
        .await
        .map_err(|_| ApiError::Validation("بيانات البصمة غير صحيحة"))?;
    let db = db(env)?;
    let employee = load_employee(&db, &employee_id).await?;
    if employee.status != "active" {
        return Err(ApiError::Forbidden("الحساب مش نشط — مفيش بصمة"));
    }
    if !(-90.0..=90.0).contains(&body.lat) || !(-180.0..=180.0).contains(&body.lng) {
        return Err(ApiError::Validation("إحداثيات غير صالحة"));
    }
    if body.accuracy_m < 0.0 {
        return Err(ApiError::Validation("دقة GPS غير صالحة"));
    }

    let captured = parse_utc(&body.captured_at)
        .ok_or(ApiError::Validation("وقت القراءة غير صالح"))?;
    let now = parse_utc(&crate::parts::security::session::iso_after_minutes(0))
        .ok_or(ApiError::Internal("failed to read the clock"))?;
    let max_age = int_setting_checked(env, "attendance.max_reading_age_seconds").await?;
    if (now - captured).abs() > max_age {
        return Err(ApiError::Validation("قراءة الموقع قديمة — أعد التسجيل"));
    }

    // ١) الموقع: بره كل مواقع الشركة = رفض.
    let nearest = nearest_site(&db, body.lat, body.lng).await?;
    let (site, distance) = match nearest {
        Some(found) => found,
        None => return Err(ApiError::OutOfSiteRange("مفيش مواقع مسجلة")),
    };
    let inside = distance <= site.radius_m as f64;
    if !inside && bool_setting(env, "attendance.reject_outside_company").await? {
        return Err(ApiError::OutOfSiteRange("بره كل مواقع الشركة"));
    }

    let mut review_reasons: Vec<String> = Vec::new();
    if !inside {
        review_reasons.push("البصمة بره نطاق الموقع".to_string());
    }
    if body.offline && bool_setting(env, "attendance.review_on_offline").await? {
        review_reasons.push("بصمة أوفلاين".to_string());
    }
    if body.mock {
        review_reasons.push("موقع وهمي (mock) — مراجعة".to_string());
    }
    let max_accuracy = int_setting_checked(env, "attendance.max_accuracy_m").await?;
    if body.accuracy_m > max_accuracy as f64 {
        review_reasons.push("دقة GPS ضعيفة".to_string());
    }
    if body.site_id.as_deref().is_some_and(|chosen| chosen != site.id) {
        return Err(ApiError::Validation("الموقع المختار مش هو اللي إنت واقف فيه"));
    }
    // ٢) موقع تاني والملف فيه موقع ووردية.
    let own_site = employee.site_id.as_deref() == Some(site.id.as_str());
    if !own_site {
        if bool_setting(env, "attendance.reject_out_of_site").await? {
            return Err(ApiError::OutOfSiteRange("بصمة بره موقع الموظف والسويتش مقفول"));
        }
        if employee.site_id.is_some() {
            review_reasons.push("بصمة في موقع تاني".to_string());
        }
    }

    // ٣) الوردية. **وقت السيرفر** هو مرجع التاريخ والتأخير (قرار ٢٤ و٢٩ ديسمبر):
    // وقت الجهاز (`captured_at`) بيتسجل للمعلومة والتدقيق بس، ومابيدخلش في حساب التأخير.
    let check_date = date_of_utc(now);
    let (rules, _) = resolve_rules(&db, Some(&site.id)).await?;
    let shifts = site_shifts(&db, &site.id).await?;
    let own_shift = if own_site { employee.shift_id.clone() } else { None };

    let mut candidates: Vec<(String, String)> = shifts
        .iter()
        .map(|row| (row.id.clone(), row.start_time.clone()))
        .collect();
    if let Some(own) = own_shift.as_deref() {
        if !candidates.iter().any(|row| row.0 == own) {
            if let Some(row) = shift_row(&db, own).await? {
                candidates.push((row.id, row.start_time));
            }
        }
    }

    let max_minutes = int_setting_checked(env, "attendance.nearest_shift_max_minutes").await?;
    let tie_minutes = int_setting_checked(env, "attendance.nearest_shift_tie_minutes").await?;

    let choice = if candidates.is_empty() {
        if bool_setting(env, "attendance.review_when_site_has_no_shifts").await? {
            review_reasons.push("الموقع مفيهوش ورديات".to_string());
        }
        ShiftChoice {
            shift_id: own_shift.clone(),
            work_date: check_date.clone(),
            late_minutes: 0,
            review_reason: None,
        }
    } else if let Some(own) = own_shift.as_deref() {
        // وردية الملف هي الحاسبة لو نافذتها مفتوحة؛ وإلا أقرب وردية مع مراجعة.
        let mut ordered = candidates.clone();
        ordered.sort_by_key(|row| if row.0 == own { 0 } else { 1 });
        let mut decided = choose_shift(
            &ordered, now, &check_date, &rules, max_minutes, tie_minutes, Some(own),
        );
        if decided.shift_id.as_deref() != Some(own) {
            review_reasons.push("بصمة على وردية غير وردية الملف".to_string());
        }
        decided
    } else {
        choose_shift(&candidates, now, &check_date, &rules, max_minutes, tie_minutes, None)
    };
    if let Some(reason) = choice.review_reason.clone() {
        review_reasons.push(reason);
    }

    // ٤) التأخير بعد السماحية.
    let late_minutes = if choice.late_minutes > rules.grace_minutes {
        choice.late_minutes
    } else {
        0
    };

    // ٤ب) الشهر المقفول ما يتسجلش فيه بصمة (الجزء ٧).
    crate::parts::money::common::ensure_month_open(&db, &choice.work_date).await?;
    // حاجز الاختبار (بند ٤٩): بنوقف الطلب هنا — بعد الفحص المسبق وقبل الكتابة — عشان
    // الاختبار يقفل الشهر في النص ويتأكد إن الحارس الذري بيرفض الكتابة.
    #[cfg(feature = "fault-injection")]
    crate::parts::security::routes::barrier(&req, env, &db, "month_pause").await?;

    // ٥) يوم راحة معتمد؟ البصمة فيه = حضور مدفوع + راحة حضرها + رصيد بديل.
    let rest_day = bound(
        &db,
        "SELECT id FROM rest_days WHERE employee_id = ?1 AND work_date = ?2 AND status = 'approved'",
        &[
            wasm_bindgen::JsValue::from_str(&employee_id),
            wasm_bindgen::JsValue::from_str(&choice.work_date),
        ],
    )?
    .first::<RestRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read rest day"))?;

    let needs_review = !review_reasons.is_empty();
    let status = if needs_review {
        "needs_review"
    } else if late_minutes > 0 {
        "late"
    } else {
        "present"
    };

    // خصم التأخير بيتحسب مرة واحدة وقت تحديد التأخير وبيتخزن على الصف، والسقف بيجمعه من
    // القاعدة (مراجعة الجزء ٥ جولة ١: مفيش حساب سقف في Rust).
    let late_deduction = late_deduction_for(
        &db,
        &rules,
        &employee_id,
        &choice.work_date,
        choice.shift_id.as_deref(),
        late_minutes,
    )
    .await?;
    // بند ٤٥: لقطة القواعد والوردية **وقت البصمة**. كل قرار مراجعة بعد كده بيحسب منها،
    // فالتعديل في الوردية أو السماح أو المعدل أو الأساسي ما بيغيّرش بصمة قديمة.
    let (snapshot_start, snapshot_duration) = match choice.shift_id.as_deref() {
        Some(shift_id) => match shift_row(&db, shift_id).await? {
            Some(shift) => (Some(shift.start_time), shift.duration_min),
            None => (None, 0),
        },
        None => (None, 0),
    };
    let snapshot_basic = crate::parts::money::cap::basic_salary(&db, &employee_id, &choice.work_date)
        .await?
        .unwrap_or(0);
    let rules_snapshot = serde_json::to_string(&RulesSnapshot {
        rules: rules.clone(),
        shift_start: snapshot_start,
        shift_duration_min: snapshot_duration,
        basic_salary: snapshot_basic,
    })
    .unwrap_or_default();
    let id = crate::parts::security::session::uuid_like()?;
    let mut statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> = vec![(
        "INSERT INTO attendance (id, employee_id, site_id, shift_id, work_date, check_in_at, captured_at,
                                 lat, lng, accuracy_m, distance_m, status, late_minutes,
                                 counts_as_paid_day, review_status, review_reason, client_uuid, source,
                                 late_deduction_piasters, rules_snapshot)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
        vec![
            wasm_bindgen::JsValue::from_str(&id),
            wasm_bindgen::JsValue::from_str(&employee_id),
            wasm_bindgen::JsValue::from_str(&site.id),
            match choice.shift_id.as_deref() {
                Some(value) => wasm_bindgen::JsValue::from_str(value),
                None => wasm_bindgen::JsValue::NULL,
            },
            wasm_bindgen::JsValue::from_str(&choice.work_date),
            wasm_bindgen::JsValue::from_str(&crate::parts::time::cairo::format_utc(captured)),
            wasm_bindgen::JsValue::from_str(&body.captured_at),
            wasm_bindgen::JsValue::from_f64(body.lat),
            wasm_bindgen::JsValue::from_f64(body.lng),
            wasm_bindgen::JsValue::from_f64(body.accuracy_m),
            wasm_bindgen::JsValue::from_f64(distance.round()),
            wasm_bindgen::JsValue::from_str(status),
            wasm_bindgen::JsValue::from_f64(late_minutes as f64),
            wasm_bindgen::JsValue::from_f64(if needs_review { 0.0 } else { 1.0 }),
            wasm_bindgen::JsValue::from_str(if needs_review { "pending" } else { "auto" }),
            wasm_bindgen::JsValue::from_str(&review_reasons.join("، ")),
            match body.client_uuid.as_deref() {
                Some(value) => wasm_bindgen::JsValue::from_str(value),
                None => wasm_bindgen::JsValue::NULL,
            },
            wasm_bindgen::JsValue::from_str(if body.offline { "offline" } else { "gps" }),
            wasm_bindgen::JsValue::from_f64(late_deduction as f64),
            wasm_bindgen::JsValue::from_str(&rules_snapshot),
        ],
    )];

    // تدقيق لكل بصمة بإحداثياتها ودقتها ومصدرها وحالة المراجعة (خطة مكافحة تزوير
    // الموقع): البصمة نفسها بتتسجل هنا حتى لو راحت مراجعة.
    statements.push((
        "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, 'attendance.check_in', 'attendance', ?2, NULL, ?3)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&id),
            wasm_bindgen::JsValue::from_str(
                &serde_json::json!({
                    "lat": body.lat,
                    "lng": body.lng,
                    "accuracy_m": body.accuracy_m,
                    "source": if body.offline { "offline" } else { "gps" },
                    "mock": body.mock,
                    "status": status,
                    "review_reason": review_reasons.join("، "),
                })
                .to_string(),
            ),
        ],
    ));

    // بصمة في المراجعة مالهاش أي أثر: الراحة والرصيد البديل بيتحركوا وقت الاعتماد بس
    // (في `apply_review`)، والرفض بيرجّعهم زي ما كانوا.
    if let Some(rest) = rest_day.as_ref().filter(|_| !needs_review) {
        statements.push((
            "UPDATE rest_days SET status = 'attended' WHERE id = ?1 AND status = 'approved'",
            vec![wasm_bindgen::JsValue::from_str(&rest.id)],
        ));
        let substitute_on = bool_setting(env, "leave.substitute_on_attendance").await?;
        if substitute_on {
            let substitute_id = crate::parts::security::session::uuid_like()?;
            statements.push((
                "INSERT INTO rest_day_substitutes (id, employee_id, rest_day_id, work_date, month)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                vec![
                    wasm_bindgen::JsValue::from_str(&substitute_id),
                    wasm_bindgen::JsValue::from_str(&employee_id),
                    wasm_bindgen::JsValue::from_str(&rest.id),
                    wasm_bindgen::JsValue::from_str(&choice.work_date),
                    wasm_bindgen::JsValue::from_str(&choice.work_date[..7]),
                ],
            ));
        }
    }

    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("فيه بصمة مسجلة بالفعل في اليوم ده"))?;

    http::json(
        &serde_json::json!({
            "id": id,
            "work_date": choice.work_date,
            "site_id": site.id,
            "shift_id": choice.shift_id,
            "status": status,
            "late_minutes": late_minutes,
            "needs_review": needs_review,
            "review_reason": if review_reasons.is_empty() { serde_json::Value::Null } else { serde_json::json!(review_reasons.join("، ")) },
            "counts_as_paid_day": !needs_review,
            "rest_day": rest_day.map(|row| row.id),
        }),
        201,
    )
}

// ============ المراجعة ============

#[derive(Deserialize, serde::Serialize)]
pub struct AttendanceRow {
    pub id: String,
    employee_id: String,
    site_id: Option<String>,
    shift_id: Option<String>,
    work_date: String,
    check_in_at: String,
    status: String,
    late_minutes: i64,
    pub review_status: String,
    review_reason: Option<String>,
    counts_as_paid_day: i64,
    original_json: Option<String>,
    /// لقطة قواعد وقت البصمة (بند ٤٥) — `None` للصفوف القديمة.
    rules_snapshot: Option<String>,
}

#[derive(Deserialize)]
struct RestRow {
    id: String,
}

const ATTENDANCE_COLUMNS: &str = "id, employee_id, site_id, shift_id, work_date, check_in_at,
     status, late_minutes, review_status, review_reason, counts_as_paid_day, original_json,
     rules_snapshot";

pub async fn load_attendance(db: &worker::D1Database, id: &str) -> Result<AttendanceRow, ApiError> {
    bound(
        db,
        &format!("SELECT {ATTENDANCE_COLUMNS} FROM attendance WHERE id = ?1"),
        &[wasm_bindgen::JsValue::from_str(id)],
    )?
    .first::<AttendanceRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read attendance"))?
    .ok_or(ApiError::NotFound)
}

fn gs_owns_supervisor(actor: &UserRow, supervisor_id: Option<&str>) -> bool {
    match (actor.role_code.as_str(), actor.employee_id.as_deref()) {
        ("gs", Some(own)) => supervisor_id == Some(own),
        _ => false,
    }
}

async fn supervisor_of(db: &worker::D1Database, employee_id: &str) -> Result<Option<String>, ApiError> {
    #[derive(Deserialize)]
    struct Row {
        supervisor_id: Option<String>,
    }
    Ok(bound(
        db,
        "SELECT supervisor_id FROM employees WHERE id = ?1",
        &[wasm_bindgen::JsValue::from_str(employee_id)],
    )?
    .first::<Row>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read employee"))?
    .and_then(|row| row.supervisor_id))
}

fn audit(
    actor: &UserRow,
    action: &str,
    entity_id: &str,
    old_value: String,
    new_value: String,
) -> (&'static str, Vec<wasm_bindgen::JsValue>) {
    (
        "INSERT INTO audit_log (actor_user_id, actor_role, action, entity_type, entity_id, old_value, new_value)
         VALUES (?1, ?2, ?3, 'attendance', ?4, ?5, ?6)",
        vec![
            wasm_bindgen::JsValue::from_str(&actor.id),
            wasm_bindgen::JsValue::from_str(&actor.role_code),
            wasm_bindgen::JsValue::from_str(action),
            wasm_bindgen::JsValue::from_str(entity_id),
            wasm_bindgen::JsValue::from_str(&old_value),
            wasm_bindgen::JsValue::from_str(&new_value),
        ],
    )
}

#[derive(Deserialize)]
struct ReviewBody {
    reason: Option<String>,
    /// للتعديل: وقت البصمة الجديد بتوقيت UTC و/أو الوردية.
    check_in_at: Option<String>,
    shift_id: Option<String>,
}

/// `POST /v1/attendance/:id/review/approve|reject|edit`
pub async fn review(mut req: Request, env: &Env, id: &str, action: &str) -> Result<Response, ApiError> {
    let key = match action {
        "approve" => "attendance.review.approve",
        "reject" => "attendance.review.reject",
        _ => "attendance.review.edit",
    };
    let actor = require(&req, env, key).await?;
    let body: ReviewBody = req.json().await.unwrap_or(ReviewBody {
        reason: None,
        check_in_at: None,
        shift_id: None,
    });
    let db = db(env)?;
    let row = load_attendance(&db, id).await?;
    // الشهر المقفول ما يتعدلش فيه قرار مراجعة (الجزء ٧).
    crate::parts::money::common::ensure_month_open(&db, &row.work_date).await?;
    if row.review_status != "pending" {
        return Err(ApiError::Conflict("البصمة دي مش في المراجعة"));
    }
    let supervisor = supervisor_of(&db, &row.employee_id).await?;
    let is_ops = actor.role_code == "ops";
    if !is_ops && !gs_owns_supervisor(&actor, supervisor.as_deref()) {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }

    // المشرف العام من غير مفتاح التجاوز: قراره مبدئي — الطلب بيروح لـops.
    let final_now = is_ops
        || crate::parts::attendance::approvals::can_bypass(env, &actor, "attendance_review").await?;
    if !final_now {
        let payload = serde_json::json!({
            "attendance_id": row.id,
            "action": action,
            "reason": body.reason,
            "check_in_at": body.check_in_at,
            "shift_id": body.shift_id,
        });
        let request_id = crate::parts::attendance::approvals::create_request(
            env, &actor, "attendance_review", Some(&row.employee_id), Some(&row.id), &payload,
        )
        .await?;
        return http::json(
            &serde_json::json!({
                "status": "pending_approval",
                "request_ids": [request_id],
                "attendance_id": row.id,
            }),
            202,
        );
    }

    // حاجز تزامن للاختبار الحتمي: الطلب بيسجّل وصوله ويستنى لحد ما الطلبين يوصلوا،
    // وبعدها بس يفرج. بيشتغل بهيدر `x-fault: review_pause` + `x-barrier` في بناء الاختبار بس،
    // والجدول `_test_barrier` بيعمله harness الاختبار — مفيش أي أثر في الإنتاج ولا ترحيل.
    #[cfg(feature = "fault-injection")]
    {
        let cfg = crate::config::Config::from_env(env);
        if crate::parts::security::routes::fault(&req, &cfg, "review_pause")? {
            let header = |name: &str| -> Option<String> {
                req.headers()
                    .get(name)
                    .ok()
                    .flatten()
                    .filter(|value| !value.is_empty())
            };
            if let (Some(key), Some(tag)) = (header("x-barrier"), header("x-barrier-tag")) {
                run_batch_n(
                    &db,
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
                let mut arrived = 0i64;
                for _ in 0..200 {
                    #[derive(Deserialize)]
                    struct CountRow {
                        c: i64,
                    }
                    arrived = bound(
                        &db,
                        "SELECT count(*) AS c FROM _test_barrier WHERE key = ?1",
                        &[wasm_bindgen::JsValue::from_str(&key)],
                    )?
                    .first::<CountRow>(None)
                    .await
                    .map_err(|_| ApiError::Internal("failed to read test barrier"))?
                    .map(|row| row.c)
                    .unwrap_or(0);
                    if arrived >= 2 {
                        break;
                    }
                    worker::Delay::from(std::time::Duration::from_millis(50)).await;
                }
                // لو الطلب التاني ما وصلش، الاختبار لازم يفشل صراحة — مش يعدي بالصدفة.
                if arrived < 2 {
                    return Err(ApiError::Internal(
                        "test barrier timed out: الطلب التاني ما وصلش نقطة الوقفة",
                    ));
                }
            }
        }
    }
    let decision = ReviewDecision {
        action,
        reason: body.reason.as_deref(),
        check_in_at: body.check_in_at.as_deref(),
        shift_id: body.shift_id.as_deref(),
    };
    let statements = apply_review(&db, env, &actor, &row, &decision).await?;
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Conflict("البصمة اتحسمت في نفس اللحظة — أعد القراءة"))?;

    http::json(
        &serde_json::json!({
            "id": row.id,
            "work_date": row.work_date,
            "review_status": if action == "reject" { "rejected" } else if action == "edit" { "edited" } else { "approved" },
            "status": if action == "reject" { "absent" } else { "present" },
        }),
        200,
    )
}

/// قرار مراجعة البصمة.
pub struct ReviewDecision<'a> {
    pub action: &'a str,
    pub reason: Option<&'a str>,
    pub check_in_at: Option<&'a str>,
    pub shift_id: Option<&'a str>,
}

/// بينفّذ قرار المراجعة — **المسار الوحيد** للمراجعة، سواء القرار اتنفّذ مباشرة
/// أو ops اعتمد طلب المشرف من `approval_requests`. فالتعديل والرفض وحفظ الأصل
/// وإعادة حساب التأخير ومنح راحة اليوم البديل بيحصلوا في الحالتين بنفس الكود.
pub async fn apply_review(
    db: &worker::D1Database,
    env: &Env,
    actor: &UserRow,
    row: &AttendanceRow,
    decision: &ReviewDecision<'_>,
) -> Result<Vec<(&'static str, Vec<wasm_bindgen::JsValue>)>, ApiError> {
    let mut statements: Vec<(&'static str, Vec<wasm_bindgen::JsValue>)> = Vec::new();
    let original = serde_json::json!({
        "status": row.status,
        "check_in_at": row.check_in_at,
        "shift_id": row.shift_id,
        "late_minutes": row.late_minutes,
    })
    .to_string();
    let reason_value = match decision.reason {
        Some(text) => wasm_bindgen::JsValue::from_str(text),
        None => wasm_bindgen::JsValue::NULL,
    };

    match decision.action {
        "reject" => {
            // الرفض بيرجّع يوم الراحة والرصيد البديل زي ما كانوا قبل البصمة.
            statements.push((
                "DELETE FROM rest_day_substitutes WHERE rest_day_id IN (
                     SELECT id FROM rest_days WHERE employee_id = ?1 AND work_date = ?2)",
                vec![
                    wasm_bindgen::JsValue::from_str(&row.employee_id),
                    wasm_bindgen::JsValue::from_str(&row.work_date),
                ],
            ));
            statements.push((
                "UPDATE rest_days SET status = 'approved'
                  WHERE employee_id = ?1 AND work_date = ?2 AND status = 'attended'",
                vec![
                    wasm_bindgen::JsValue::from_str(&row.employee_id),
                    wasm_bindgen::JsValue::from_str(&row.work_date),
                ],
            ));
            statements.push((
                "UPDATE attendance
                    SET status = 'absent', review_status = 'rejected', counts_as_paid_day = 0,
                        reviewed_by_user_id = ?1, reviewed_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        review_note = ?2, original_json = ?3
                  WHERE id = ?4 AND review_status = 'pending'",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    reason_value,
                    wasm_bindgen::JsValue::from_str(&original),
                    wasm_bindgen::JsValue::from_str(&row.id),
                ],
            ));
            // حارس مباشرة بعد تحديث البصمة: `changes()` = عدد الصفوف اللي الجملة اللي قبله
            // عدّلتها. صفر صفوف (قرار تاني، ولو من نفس المستخدم) = المعاملة كلها ترجع.
            statements.push((
                "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
                Vec::new(),
            ));
            statements.push(audit(actor, "attendance.rejected", &row.id, "pending".into(), "absent".into()));
        }
        "edit" => {
            let check_in = decision
                .check_in_at
                .map(|text| text.to_string())
                .unwrap_or_else(|| row.check_in_at.clone());
            let shift = decision
                .shift_id
                .map(|text| text.to_string())
                .or_else(|| row.shift_id.clone());
            // بند ٤٥: تعديل الوقت بيعيد الحساب بلقطة البصمة (ورديتها وسماحها ومعدلها).
            // تغيير الوردية نفسه قرار صريح من المراجع، فبيستخدم تعريفها الحالي.
            // المقارنة بالقيمة مش بوجود الحقل: لو المراجع بعت نفس وردية البصمة الأصلية،
            // ده مش تغيير وردية — وإلا كان أي تعديل وقت بيلغي اللقطة ويرجع للقواعد الحالية.
            let shift_changed = match (decision.shift_id.as_deref(), row.shift_id.as_deref()) {
                (Some(requested), Some(original)) => requested != original,
                (Some(_), None) => true,
                (None, _) => false,
            };
            let snapshot = snapshot_of(row);
            let late = match (&snapshot, shift_changed) {
                (Some(snapshot), false) => {
                    match (snapshot.shift_start.as_deref(), parse_utc(&check_in)) {
                        (Some(start), Some(check_in_secs)) => {
                            match window_seconds(&row.work_date, start, &snapshot.rules) {
                                Some((window_start, _, _)) => {
                                    let minutes = ((check_in_secs - window_start) / 60).max(0);
                                    if minutes > snapshot.rules.grace_minutes { minutes } else { 0 }
                                }
                                None => 0,
                            }
                        }
                        _ => 0,
                    }
                }
                _ => recompute_late(db, row, shift.as_deref(), &check_in).await?,
            };
            let late_deduction = match (&snapshot, shift_changed) {
                (Some(snapshot), false) => late_deduction_from_snapshot(snapshot, late)?,
                _ => {
                    let (late_rules, _) =
                        crate::parts::time::rules::resolve_rules(db, row.site_id.as_deref()).await?;
                    late_deduction_for(
                        db,
                        &late_rules,
                        &row.employee_id,
                        &row.work_date,
                        shift.as_deref(),
                        late,
                    )
                    .await?
                }
            };
            statements.push((
                "UPDATE attendance
                    SET status = CASE WHEN ?7 > 0 THEN 'late' ELSE 'present' END,
                        review_status = 'edited', counts_as_paid_day = 1,
                        check_in_at = ?1, shift_id = ?2, late_minutes = ?7,
                        late_deduction_piasters = ?8,
                        reviewed_by_user_id = ?3, reviewed_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        review_note = ?4, original_json = ?5
                  WHERE id = ?6 AND review_status = 'pending'",
                vec![
                    wasm_bindgen::JsValue::from_str(&check_in),
                    match shift.as_deref() {
                        Some(value) => wasm_bindgen::JsValue::from_str(value),
                        None => wasm_bindgen::JsValue::NULL,
                    },
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    reason_value,
                    wasm_bindgen::JsValue::from_str(&original),
                    wasm_bindgen::JsValue::from_str(&row.id),
                    wasm_bindgen::JsValue::from_f64(late as f64),
                    wasm_bindgen::JsValue::from_f64(late_deduction as f64),
                ],
            ));
            // حارس مباشرة بعد تحديث البصمة: `changes()` = عدد الصفوف اللي الجملة اللي قبله
            // عدّلتها. صفر صفوف (قرار تاني، ولو من نفس المستخدم) = المعاملة كلها ترجع.
            statements.push((
                "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
                Vec::new(),
            ));
            statements.push(audit(actor, "attendance.edited", &row.id, row.check_in_at.clone(), check_in));
            grant_rest_day(db, env, row, &mut statements).await?;
        }
        _ => {
            // الاعتماد بيثبّت خصم التأخير بقواعد الموقع السارية في نفس الجملة. من غير كده
            // الصف اللي اتعبّى بقواعد العام (٠٠٦١) بيفضل بقيمته الغلط بعد الاعتماد، ويدخل
            // حارس السقف بقيمة ناقصة فيسمح بطلبات زيادة.
            // بند ٤٥: اللقطة بتغلب — الاعتماد ما بيعيدش الحساب بقواعد أو وردية حالية.
            let late_deduction = match snapshot_of(row) {
                Some(snapshot) => late_deduction_from_snapshot(&snapshot, row.late_minutes)?,
                None => {
                    let (late_rules, _) =
                        crate::parts::time::rules::resolve_rules(db, row.site_id.as_deref()).await?;
                    late_deduction_for(
                        db,
                        &late_rules,
                        &row.employee_id,
                        &row.work_date,
                        row.shift_id.as_deref(),
                        row.late_minutes,
                    )
                    .await?
                }
            };
            statements.push((
                "UPDATE attendance
                    SET status = CASE WHEN late_minutes > 0 THEN 'late' ELSE 'present' END,
                        review_status = 'approved', counts_as_paid_day = 1,
                        late_deduction_piasters = ?4,
                        reviewed_by_user_id = ?1, reviewed_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        review_note = ?2
                  WHERE id = ?3 AND review_status = 'pending'",
                vec![
                    wasm_bindgen::JsValue::from_str(&actor.id),
                    reason_value,
                    wasm_bindgen::JsValue::from_str(&row.id),
                    wasm_bindgen::JsValue::from_f64(late_deduction as f64),
                ],
            ));
            // حارس مباشرة بعد تحديث البصمة: `changes()` = عدد الصفوف اللي الجملة اللي قبله
            // عدّلتها. صفر صفوف (قرار تاني، ولو من نفس المستخدم) = المعاملة كلها ترجع.
            statements.push((
                "INSERT INTO guard_abort (marker) SELECT 'state_changed' WHERE changes() = 0",
                Vec::new(),
            ));
            statements.push(audit(actor, "attendance.approved", &row.id, "pending".into(), "approved".into()));
            grant_rest_day(db, env, row, &mut statements).await?;
        }
    }
    Ok(statements)
}

/// لقطة قواعد وقت البصمة (بند ٤٥).
///
/// بتتحفظ على صف البصمة، وكل قرار مراجعة بعد كده بيحسب منها بدل ما يقرا الوردية
/// والقواعد الحالية. كده تعديل بداية الوردية أو السماح أو معدل الخصم أو حذف الوردية
/// ما يغيّرش حساب بصمة اتسجلت قبل التعديل.
#[derive(Clone, Debug, Deserialize, Serialize)]
struct RulesSnapshot {
    rules: Rules,
    shift_start: Option<String>,
    shift_duration_min: i64,
    basic_salary: i64,
}

fn snapshot_of(row: &AttendanceRow) -> Option<RulesSnapshot> {
    row.rules_snapshot
        .as_deref()
        .and_then(|text| serde_json::from_str::<RulesSnapshot>(text).ok())
}

/// نفس حساب `late_deduction_for` بس من اللقطة، من غير أي قراءة جديدة.
fn late_deduction_from_snapshot(snapshot: &RulesSnapshot, minutes: i64) -> Result<i64, ApiError> {
    if minutes <= 0 || snapshot.rules.late_deduction_enabled == 0 {
        return Ok(0);
    }
    if snapshot.rules.late_deduction_tiers_json.is_some() {
        return Ok(crate::parts::time::rules::late_amount_from_daily(
            &snapshot.rules,
            minutes,
            0,
            0,
        ));
    }
    if snapshot.shift_duration_min <= 0 {
        return Err(ApiError::Validation(
            "مفيش وردية مربوطة بالبصمة — مش ممكن حساب خصم التأخير من يومية الموظف",
        ));
    }
    if snapshot.basic_salary <= 0 {
        return Err(ApiError::Validation(
            "ملف الموظف مفيهوش أساسي — مش ممكن حساب خصم التأخير",
        ));
    }
    Ok(crate::parts::time::rules::late_amount_from_daily(
        &snapshot.rules,
        minutes,
        snapshot.basic_salary,
        snapshot.shift_duration_min,
    ))
}

/// التأخير من وقت البصمة والوردية والقواعد السارية (بعد السماحية).
/// خصم التأخير لموظف: (الأساسي ÷ ٣٠) ÷ دقايق ورديته — بند ٩.
/// الأساسي بيتقرا في تاريخ العمل، ودقايق الوردية من جدول الورديات، والشرائح بتغلب لو متسجّلة.
async fn late_deduction_for(
    db: &worker::D1Database,
    rules: &crate::parts::time::rules::Rules,
    employee_id: &str,
    work_date: &str,
    shift_id: Option<&str>,
    minutes: i64,
) -> Result<i64, ApiError> {
    if minutes <= 0 || rules.late_deduction_enabled == 0 {
        return Ok(0);
    }
    // الشرائح لو متسجّلة بتغلب اليومية (قرار محمد) — ومش محتاجة أساسي ولا وردية.
    if rules.late_deduction_tiers_json.is_some() {
        return Ok(crate::parts::time::rules::late_amount_from_daily(
            rules, minutes, 0, 0,
        ));
    }
    let basic = crate::parts::money::cap::basic_salary(db, employee_id, work_date)
        .await?
        .unwrap_or(0);
    let shift_minutes = match shift_id {
        Some(id) => shift_row(db, id).await?.map(|row| row.duration_min).unwrap_or(0),
        None => 0,
    };
    // حكم المراجع على بند ٩: صفر صامت ممنوع. لو فيه تأخير فعلي وملف الموظف ناقص
    // (وردية أو أساسي)، الحساب بيرجع خطأ واضح بدل ما يخصم صفر.
    if shift_minutes <= 0 {
        return Err(ApiError::Validation(
            "مفيش وردية مربوطة بالبصمة — مش ممكن حساب خصم التأخير من يومية الموظف",
        ));
    }
    if basic <= 0 {
        return Err(ApiError::Validation(
            "ملف الموظف مفيهوش أساسي — مش ممكن حساب خصم التأخير",
        ));
    }
    Ok(crate::parts::time::rules::late_amount_from_daily(
        rules,
        minutes,
        basic,
        shift_minutes,
    ))
}

async fn recompute_late(
    db: &worker::D1Database,
    row: &AttendanceRow,
    shift_id: Option<&str>,
    check_in_at: &str,
) -> Result<i64, ApiError> {
    let Some(shift_id) = shift_id else {
        return Ok(0);
    };
    let Some(shift) = shift_row(db, shift_id).await? else {
        return Ok(0);
    };
    let (rules, _) = resolve_rules(db, row.site_id.as_deref()).await?;
    let Some((start, _, _)) = window_seconds(&row.work_date, &shift.start_time, &rules) else {
        return Ok(0);
    };
    let check_in = parse_utc(check_in_at).ok_or(ApiError::Validation("وقت البصمة غير صالح"))?;
    let late = ((check_in - start) / 60).max(0);
    Ok(if late > rules.grace_minutes { late } else { 0 })
}

/// البصمة اللي اتقبلت في يوم راحة معتمد: الراحة تتحول «حضرها» والرصيد البديل يتعمل.
async fn grant_rest_day(
    db: &worker::D1Database,
    env: &Env,
    row: &AttendanceRow,
    statements: &mut Vec<(&'static str, Vec<wasm_bindgen::JsValue>)>,
) -> Result<(), ApiError> {
    let rest = bound(
        db,
        "SELECT id FROM rest_days WHERE employee_id = ?1 AND work_date = ?2 AND status = 'approved'",
        &[
            wasm_bindgen::JsValue::from_str(&row.employee_id),
            wasm_bindgen::JsValue::from_str(&row.work_date),
        ],
    )?
    .first::<RestRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read rest day"))?;
    let Some(rest) = rest else {
        return Ok(());
    };
    statements.push((
        "UPDATE rest_days SET status = 'attended' WHERE id = ?1 AND status = 'approved'",
        vec![wasm_bindgen::JsValue::from_str(&rest.id)],
    ));
    if bool_setting(env, "leave.substitute_on_attendance").await? {
        let substitute_id = crate::parts::security::session::uuid_like()?;
        statements.push((
            "INSERT INTO rest_day_substitutes (id, employee_id, rest_day_id, work_date, month)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            vec![
                wasm_bindgen::JsValue::from_str(&substitute_id),
                wasm_bindgen::JsValue::from_str(&row.employee_id),
                wasm_bindgen::JsValue::from_str(&rest.id),
                wasm_bindgen::JsValue::from_str(&row.work_date),
                wasm_bindgen::JsValue::from_str(&row.work_date[..7]),
            ],
        ));
    }
    Ok(())
}

// ============ حالة اليوم ============

#[derive(Deserialize)]
struct RestDayStatusRow {
    status: String,
    source: String,
}

/// حالة يوم واحد لموظف: حضور/تأخير/غياب/راحة/مراجعة/لم يسجل بعد.
async fn day_status(
    db: &worker::D1Database,
    employee: &EmployeeRow,
    date: &str,
    now: i64,
) -> Result<serde_json::Value, ApiError> {
    // بره فترة العمل.
    if date < employee.hired_at.get(..10).unwrap_or("") {
        return Ok(serde_json::json!({ "date": date, "status": "outside_employment" }));
    }
    if let Some(left) = employee.left_at.as_deref() {
        if date > left.get(..10).unwrap_or("9999-99-99") {
            return Ok(serde_json::json!({ "date": date, "status": "outside_employment" }));
        }
    }

    let row = bound(
        db,
        &format!("SELECT {ATTENDANCE_COLUMNS} FROM attendance WHERE employee_id = ?1 AND work_date = ?2"),
        &[
            wasm_bindgen::JsValue::from_str(&employee.id),
            wasm_bindgen::JsValue::from_str(date),
        ],
    )?
    .first::<AttendanceRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read attendance"))?;

    if let Some(row) = row {
        let status = match row.review_status.as_str() {
            "pending" => "review",
            "rejected" => "absent",
            _ => {
                if row.late_minutes > 0 {
                    "late"
                } else {
                    "present"
                }
            }
        };
        return Ok(serde_json::json!({
            "date": date,
            "status": status,
            "check_in_at": row.check_in_at,
            "shift_id": row.shift_id,
            "site_id": row.site_id,
            "late_minutes": row.late_minutes,
            "review_reason": row.review_reason,
            "review_status": row.review_status,
            "original": row.original_json.as_deref()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()),
            "attendance_id": row.id,
        }));
    }

    let rest = bound(
        db,
        "SELECT status, source FROM rest_days WHERE employee_id = ?1 AND work_date = ?2 AND status <> 'cancelled'",
        &[
            wasm_bindgen::JsValue::from_str(&employee.id),
            wasm_bindgen::JsValue::from_str(date),
        ],
    )?
    .first::<RestDayStatusRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read rest day"))?;
    if let Some(rest) = rest {
        return Ok(serde_json::json!({ "date": date, "status": "rest", "rest_status": rest.status, "rest_source": rest.source }));
    }

    // «لم يسجل بعد» لحد ما نافذة الوردية تقفل، وبعدها غياب.
    let mut closed = false;
    if let Some(shift_id) = employee.shift_id.as_deref() {
        if let Some(shift) = shift_row(db, shift_id).await? {
            let (rules, _) = resolve_rules(db, employee.site_id.as_deref()).await?;
            if let Some((_, _, closes)) = window_seconds(date, &shift.start_time, &rules) {
                closed = now > closes;
            }
        }
    }
    Ok(serde_json::json!({
        "date": date,
        "status": if closed { "absent" } else { "not_recorded" },
    }))
}

/// مين يقدر يشوف حضور الموظف: ops، مشرفه العام، أو الموظف نفسه بمفتاح `attendance.view.own`.
async fn can_view(
    env: &Env,
    actor: &UserRow,
    employee_id: &str,
    supervisor: Option<&str>,
) -> Result<bool, ApiError> {
    if actor.role_code == "ops" {
        return Ok(true);
    }
    if gs_owns_supervisor(actor, supervisor) {
        // بند ٥٦: تطابق المعرّف لوحده مش كفاية — المشرف الموقوف/الخارج أو اللي وظيفته
        // ما بقتش تسمح بالإشراف ما يقدرش يقرا حضور موظفينه.
        let database = db(env)?;
        #[derive(Deserialize)]
        struct EligibilityRow {
            status: String,
            can_supervise: i64,
        }
        let eligible = bound(
            &database,
            "SELECT e.status AS status,
                    COALESCE((SELECT f.can_supervise FROM job_title_flags f WHERE f.job_id = e.job_id), 0)
                      AS can_supervise
               FROM employees e WHERE e.id = ?1",
            &[wasm_bindgen::JsValue::from_str(actor.employee_id.as_deref().unwrap_or_default())],
        )?
        .first::<EligibilityRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to read supervisor eligibility"))?
        .map(|row| row.status == "active" && row.can_supervise == 1)
        .unwrap_or(false);
        return Ok(eligible);
    }
    if actor.employee_id.as_deref() == Some(employee_id) {
        let permissions = crate::parts::security::routes::permissions_of(env, &actor.id).await?;
        return Ok(permissions.iter().any(|key| key == "attendance.view.own"));
    }
    Ok(false)
}

fn query_param(req: &Request, name: &str) -> String {
    req.url()
        .ok()
        .map(|url| {
            url.query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.to_string())
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// `GET /v1/attendance/day?employee_id=&date=`
pub async fn get_day(req: &Request, env: &Env) -> Result<Response, ApiError> {
    // H-01: النطاق بيتحدد في `can_view` (ops / المشرف / صاحب البصمة بمفتاح
    // `attendance.view.own`)، فالمصادقة بس هنا — مش `attendance.view.all`.
    let actor = crate::parts::security::routes::authenticate(req, env).await?;
    let db = db(env)?;
    let employee_id = query_param(req, "employee_id");
    let date = query_param(req, "date");
    if employee_id.is_empty() || date.len() != 10 {
        return Err(ApiError::Validation("لازم employee_id و date=YYYY-MM-DD"));
    }
    let employee = load_employee(&db, &employee_id).await?;
    let supervisor = supervisor_of(&db, &employee_id).await?;
    if !can_view(env, &actor, &employee_id, supervisor.as_deref()).await? {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }
    let now = parse_utc(&crate::parts::security::session::iso_after_minutes(0))
        .ok_or(ApiError::Internal("failed to read the clock"))?;
    let status = day_status(&db, &employee, &date, now).await?;
    http::json(&status, 200)
}

/// `GET /v1/attendance/calendar?employee_id=&month=YYYY-MM`
pub async fn get_calendar(req: &Request, env: &Env) -> Result<Response, ApiError> {
    // H-01: نفس قاعدة `get_day` — النطاق في `can_view`.
    let actor = crate::parts::security::routes::authenticate(req, env).await?;
    let db = db(env)?;
    let employee_id = query_param(req, "employee_id");
    let month = query_param(req, "month");
    if employee_id.is_empty() || month.len() != 7 {
        return Err(ApiError::Validation("لازم employee_id و month=YYYY-MM"));
    }
    let employee = load_employee(&db, &employee_id).await?;
    let supervisor = supervisor_of(&db, &employee_id).await?;
    if !can_view(env, &actor, &employee_id, supervisor.as_deref()).await? {
        return Err(ApiError::Forbidden("الموظف ده مش تحت إشرافك"));
    }
    let now = parse_utc(&crate::parts::security::session::iso_after_minutes(0))
        .ok_or(ApiError::Internal("failed to read the clock"))?;

    let start = cairo::parse_local(&format!("{month}-01"))
        .ok_or(ApiError::Validation("الشهر غير صالح"))?;
    let mut days: Vec<serde_json::Value> = Vec::new();
    let mut cursor = start;
    while cairo::format_local(cursor)[..7] == *month {
        let date = cairo::format_local(cursor)[..10].to_string();
        days.push(day_status(&db, &employee, &date, now).await?);
        cursor += 86_400;
    }
    http::json(
        &serde_json::json!({ "employee_id": employee_id, "month": month, "days": days }),
        200,
    )
}

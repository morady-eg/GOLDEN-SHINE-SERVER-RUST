//! الجزء ٦ — حساب مرتب الشهر (مسودة) وكشف السطور.
//!
//! القواعد المقفولة (قرارات صاحب النظام ١٦ و١٧ و٢٨ و٣٠ ديسمبر ٢٠٢٦):
//! - المستحق = الأساسي × الأيام المدفوعة ÷ أيام الشهر، والتقريب **مرة واحدة على الصافي**.
//! - الأيام المدفوعة = حضور (`present`/`late`) + راحة أسبوعية مدفوعة بدون شرط، بس اللي عدّت،
//!   وجوّه مدى الموظف، بسقف `payroll.rest_cap_per_month` وبسقف `payroll.paid_days_cap`.
//! - الإضافات: المكافآت + التطبيقات المعتمدة. الخصومات: مصاريف معتمدة + جزاءات نشطة معتمدة
//!   + خصم التأخير المخزّن، كل بند في شهر تاريخه (`work_date`) مش تاريخ الموافقة.
//! - **ترتيب تطبيق الخصم إعداد** (`payroll.deduction_order`) مش ثابت في الكود، والقيمة
//!   الافتراضية `penalties,expenses,late`. سقف الخصم = المستحق من الأساسي − أرضية الصافي،
//!   واللي مايلحقش **ما يتخصمش وما يتأجلش** وبيتسجل في الكشف كسطر «غير مخصوم».
//! - كل ده في **معاملة واحدة** (batch واحد)، وكل رقم بيتقرا من الإعدادات في نفس اللحظة.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::parts::security::routes::{bound, run_batch_n};

use crate::parts::money::common::{db as money_db, number, text};

/// صنف خصم واحد بترتيبه في التطبيق.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Expenses,
    Penalties,
    Late,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Expenses => "expenses",
            Kind::Penalties => "penalties",
            Kind::Late => "late",
        }
    }

    fn pool_column(self) -> &'static str {
        match self {
            Kind::Expenses => "expenses_applied_piasters",
            Kind::Penalties => "penalties_applied_piasters",
            Kind::Late => "late_applied_piasters",
        }
    }

    fn total_column(self) -> &'static str {
        match self {
            Kind::Expenses => "expenses_piasters",
            Kind::Penalties => "penalties_piasters",
            Kind::Late => "late_deduction_piasters",
        }
    }

    /// جدول البنود وشرط اعتمادها، والمبلغ، واسم السطر في الكشف.
    fn source(self) -> (&'static str, &'static str, &'static str, &'static str, &'static str) {
        match self {
            // (الجدول، شرط الاعتماد، عمود المبلغ، عمود التاريخ، وصف السطر)
            Kind::Expenses => ("expenses", "x.status = 'approved'", "x.amount_piasters", "x.work_date", "مصاريف"),
            Kind::Penalties => (
                "penalties",
                "x.status = 'active' AND x.ops_approval_status IN ('not_required','approved')",
                "x.amount_piasters",
                "x.work_date",
                "جزاء",
            ),
            Kind::Late => (
                "attendance",
                "x.status = 'late' AND x.review_status IN ('auto','approved','edited')",
                "x.late_deduction_piasters",
                "x.work_date",
                "خصم تأخير",
            ),
        }
    }
}

fn parse_kind(value: &str) -> Option<Kind> {
    match value.trim() {
        "expenses" => Some(Kind::Expenses),
        "penalties" => Some(Kind::Penalties),
        "late" => Some(Kind::Late),
        _ => None,
    }
}

/// ترتيب الخصم من الإعدادات. ناقص أو فيه صنف مجهول أو مكرر = ٥٠٠ (إعداد شاذ عطل).
/// لقطة إعدادات واحدة: كل مفاتيح المرتب بتتقرا في استعلام واحد، فالمنطق كله بيشتغل على
/// نفس اللقطة (مفيش قراءة أول مفتاح وبعده تغيير الإعداد قبل التاني).
pub struct Snapshot {
    pub paid_cap: i64,
    pub rest_cap: i64,
    pub floor: i64,
    pub order: Vec<Kind>,
}

async fn settings_snapshot(env: &Env) -> Result<Snapshot, ApiError> {
    #[derive(Deserialize)]
    struct Row {
        key: String,
        value: String,
        value_type: String,
        min_value: Option<String>,
        max_value: Option<String>,
    }
    let db = money_db(env)?;
    let rows = bound(
        &db,
        "SELECT key, value, value_type, min_value, max_value FROM settings
          WHERE key IN ('payroll.paid_days_cap',
                        'payroll.rest_cap_per_month','payroll.net_floor_piasters',
                        'payroll.deduction_order')",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read the payroll settings"))?
    .results::<Row>()
    .map_err(|_| ApiError::Internal("failed to read the payroll settings"))?;

    let int_of = |key: &str| -> Result<i64, ApiError> {
        let row = rows
            .iter()
            .find(|row| row.key == key)
            .ok_or(ApiError::Internal("a payroll setting is missing from the database"))?;
        if row.value_type != "int" {
            return Err(ApiError::Internal("a payroll setting has the wrong type"));
        }
        let value = row
            .value
            .parse::<i64>()
            .map_err(|_| ApiError::Internal("a payroll setting is not a number"))?;
        let min = row
            .min_value
            .as_deref()
            .ok_or(ApiError::Internal("a payroll setting is missing its minimum"))?
            .parse::<i64>()
            .map_err(|_| ApiError::Internal("a payroll setting minimum is not a number"))?;
        let max = row
            .max_value
            .as_deref()
            .ok_or(ApiError::Internal("a payroll setting is missing its maximum"))?
            .parse::<i64>()
            .map_err(|_| ApiError::Internal("a payroll setting maximum is not a number"))?;
        if value < min || value > max {
            return Err(ApiError::Internal("a payroll setting is outside its bounds"));
        }
        Ok(value)
    };

    let order_row = rows
        .iter()
        .find(|row| row.key == "payroll.deduction_order")
        .ok_or(ApiError::Internal("payroll.deduction_order is missing from the database"))?;
    if order_row.value_type != "text" {
        return Err(ApiError::Internal("payroll.deduction_order has the wrong type"));
    }
    let mut order = Vec::new();
    for part in order_row.value.split(',') {
        let kind = parse_kind(part)
            .ok_or(ApiError::Internal("payroll.deduction_order has an unknown kind"))?;
        if order.contains(&kind) {
            return Err(ApiError::Internal("payroll.deduction_order repeats a kind"));
        }
        order.push(kind);
    }
    for required in [Kind::Expenses, Kind::Penalties, Kind::Late] {
        if !order.contains(&required) {
            return Err(ApiError::Internal("payroll.deduction_order misses a kind"));
        }
    }

    Ok(Snapshot {
        // سقف الأيام المدفوعة: الإعداد ممكن يقلّل السقف بس، وعمره ما يعدّي ٣٠ يوم
        // (شهر ٣١ يوم ما يدفعش أكتر من ٣٠) — قرار محمد ٣١ ديسمبر ٢٠٢٦.
        paid_cap: int_of("payroll.paid_days_cap")?.min(30),
        rest_cap: int_of("payroll.rest_cap_per_month")?,
        floor: int_of("payroll.net_floor_piasters")?,
        order,
    })
}

/// ثواني UTC دلوقتي — بتتستخدم لحساب تاريخ القاهرة (بند ٦٥).
fn now_seconds() -> i64 {
    (Date::now().as_millis() / 1000) as i64
}

/// آخر يوم في الشهر (فبراير والسنين الكبيسة).
pub fn last_day(month: &str) -> Result<String, ApiError> {
    if month.len() != 7 || month.as_bytes()[4] != b'-' {
        return Err(ApiError::Validation("الشهر لازم يكون بصيغة YYYY-MM"));
    }
    let year: i64 = month[0..4].parse().map_err(|_| ApiError::Validation("الشهر غير صالح"))?;
    let number: i64 = month[5..7].parse().map_err(|_| ApiError::Validation("الشهر غير صالح"))?;
    if !(1..=12).contains(&number) {
        return Err(ApiError::Validation("الشهر غير صالح"));
    }
    let days = match number {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
    };
    Ok(format!("{month}-{days:02}"))
}

/// أول وآخر يوم في الشهر.
pub fn month_bounds(month: &str) -> Result<(String, String), ApiError> {
    let last = last_day(month)?;
    Ok((format!("{month}-01"), last))
}

#[derive(Deserialize)]
struct CountRow {
    c: i64,
}

/// بيحسب مسودة الشهر كله ويكتبها في `payslips` و`payslip_lines` في معاملة واحدة.
/// معلومات التجميد: لما الجزء ٧ يقفل الشهر، الكشوف بتتجمد في **نفس معاملة** الحساب.
pub struct Freeze {
    pub actor_id: String,
    pub note: Option<String>,
}

pub async fn compute_month(
    env: &Env,
    month: &str,
    freeze: Option<&Freeze>,
) -> Result<i64, ApiError> {
    let (first, last) = month_bounds(month)?;
    let db = money_db(env)?;
    let snapshot = settings_snapshot(env).await?;
    let (paid_cap, rest_cap) = (snapshot.paid_cap, snapshot.rest_cap);
    let floor = snapshot.floor;
    let order = snapshot.order.clone();

    let mut owned: Vec<(String, Vec<wasm_bindgen::JsValue>)> = Vec::new();

    // ٢ب) مدد الإيقاف: بتتقرا هنا كـ**تواريخ بس** (بداية/نهاية) وبتتمرّر للـSQL كـJSON.
    // ممنوع أي استعلام مترابط على `employee_status_history` جوّه جملة في الـbatch — بيسقّط
    // الـWorkers runtime (اتجرب ٥ أشكال وكلها كراش). الفلترة والعدّ والفلوس كلها في SQL.
    #[derive(Deserialize)]
    struct SuspRow {
        employee_id: String,
        from_d: String,
        to_d: String,
    }
    let susp_rows = bound(
        &db,
        "SELECT h.employee_id AS employee_id,
                date(h.effective_at) AS from_d,
                COALESCE(date(MIN(h2.effective_at), '-1 day'), '9999-12-31') AS to_d
           FROM employee_status_history h
           LEFT JOIN employee_status_history h2
             ON h2.employee_id = h.employee_id AND h2.status = 'active'
            AND h2.effective_at > h.effective_at
          WHERE h.status = 'suspended'
          GROUP BY h.id",
        &[],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read the suspension periods"))?
    .results::<SuspRow>()
    .map_err(|_| ApiError::Internal("failed to read the suspension periods"))?;
    let susp_json = susp_rows
        .iter()
        .map(|row| {
            format!(
                "[\"{}\",\"{}\",\"{}\"]",
                row.employee_id, row.from_d, row.to_d
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let susp_json = format!("[{susp_json}]");

    // ٠أ) حارس الترتيب: لو الإعداد اتغير بين القراءة والمعاملة، المعاملة بتفشل (٥٠٠) بدل ما
    // تحسب بترتيب قديم. الحالة الغلط بتحاول تكتب حالة مش مسموحة في `payroll_months`، فالـCHECK
    // بيرفض الصف كله والمعاملة بتترجع.
    owned.push((
        "INSERT INTO payroll_months (month, status)
         SELECT ?1, 'stale_deduction_order'
          WHERE COALESCE((SELECT value FROM settings WHERE key = 'payroll.deduction_order'), '') <> ?2"
            .to_string(),
        vec![
            text(month),
            text(&order.iter().map(|kind| kind.key()).collect::<Vec<_>>().join(",")),
        ],
    ));

    // ٠ب) رصيد البديل اللي الكشف السابق (المسودة) استهلكه بيرجع متاح قبل الحذف.
    owned.push((
        "UPDATE rest_day_substitutes SET status = 'available', used_at = NULL, used_by_payslip_id = NULL
          WHERE used_by_payslip_id IN (SELECT id FROM payslips WHERE month = ?1 AND is_final = 0)"
            .to_string(),
        vec![text(month)],
    ));

    // ١) مسح المسودة القديمة (اللقطات المجمدة `is_final = 1` ما بتتمسحش أبدًا).
    owned.push((
        "DELETE FROM payslip_lines WHERE payslip_id IN (SELECT id FROM payslips WHERE month = ?1 AND is_final = 0)".to_string(),
        vec![text(month)],
    ));
    owned.push((
        "DELETE FROM payslips WHERE month = ?1 AND is_final = 0".to_string(),
        vec![text(month)],
    ));

    // ٢) كشف لكل موظف ليه أساسي ساري أو حركة في الشهر.
    owned.push((
        PAYSLIPS_INSERT.to_string(),
        vec![
            text(month),
            text(&first),
            text(&last),
            text(&susp_json),
            // «النهارده» بتوقيت القاهرة مش UTC (بند ٦٥): يوم راحة لسه ما جاش مش بيتحسب،
            // والقرار بيتاخد على تاريخ القاهرة مش على تاريخ السيرفر.
            text(&crate::parts::time::cairo::local_date(now_seconds())),
        ],
    ));

    // ٣) تطبيق الخصم بالترتيب اللي في الإعداد + الصافي.
    let mut sets: Vec<String> = Vec::new();
    let mut applied_expressions: Vec<String> = Vec::new();
    for kind in order.iter() {
        // كل تعبير بيتحسب من قيم الصف القديمة، فمساحة كل صنف بتتخصم من **تعبيرات**
        // الأصناف اللي قبله مش من أعمدتها (الأعمدة دي بتتكتب في نفس الجملة).
        let mut room = String::from("MAX(0, MIN(earned_piasters, basic_piasters) - net_floor_piasters)");
        for previous in &applied_expressions {
            room = format!("MAX(0, {room} - {previous})");
        }
        let expression = format!("MIN({}, {room})", kind.total_column());
        sets.push(format!("{} = {}", kind.pool_column(), expression));
        applied_expressions.push(expression);
    }
    let applied_sum = applied_expressions.join(" + ");
    sets.push(format!("deductions_applied_piasters = {applied_sum}"));
    sets.push(format!(
        "net_piasters = MAX(0, earned_piasters + bonuses_piasters + extra_shifts_piasters - ({applied_sum}))"
    ));
    owned.push((
        format!(
            "UPDATE payslips SET {} WHERE month = ?1 AND is_final = 0",
            sets.join(", ")
        ),
        vec![text(month)],
    ));

    // ٣ب) استهلاك رصيد اليوم البديل: الـids المؤهلة بتتقرا باستعلام SELECT عادي (نفس شرط العدّ:
    // متاح في الشهر، وحالة الموظف في يومه مش «موقوف»)، والترتيب بالأقدم. الاستهلاك نفسه بيتعمل
    // بجملة لكل id فيها الحراسة (`status='available' AND month=?1`) + شرط إن الرصيد اللي دخل
    // الحساب فعلًا (`substitute_rest_days`) يغطي ترتيبه — فلو حاجة اتغيرت بين القراءة والكتابة،
    // الرصيد ما يتستهلكش غلط.
    #[derive(Deserialize)]
    struct SubRow {
        id: String,
        employee_id: String,
        rn: i64,
    }
    #[derive(Deserialize)]
    struct AvailRow {
        id: String,
        employee_id: String,
        work_date: String,
    }
    let available = bound(
        &db,
        "SELECT s.id AS id, s.employee_id AS employee_id, s.work_date AS work_date
           FROM rest_day_substitutes s
          WHERE s.month = ?1
            -- المتاح + اللي مسودة الشهر ده استهلكته (بيرجع متاح في نفس المعاملة).
            AND (s.status = 'available'
                 OR s.used_by_payslip_id IN (SELECT p.id FROM payslips p
                                              WHERE p.month = ?1 AND p.is_final = 0))
          ORDER BY s.employee_id, s.created_at, s.id",
        &[text(month)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read the substitute rest balance"))?
    .results::<AvailRow>()
    .map_err(|_| ApiError::Internal("failed to read the substitute rest balance"))?;
    // فلترة أيام الإيقاف بتتم هنا على التواريخ بس (مفيش أي حساب فلوس في Rust).
    let mut counters: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
    let mut eligible: Vec<(String, String, i64)> = Vec::new();
    for row in &available {
        let suspended = susp_rows.iter().any(|range| {
            range.employee_id == row.employee_id
                && row.work_date.as_str() >= range.from_d.as_str()
                && row.work_date.as_str() <= range.to_d.as_str()
        });
        if suspended {
            continue;
        }
        let slot = counters.entry(row.employee_id.as_str()).or_insert(0);
        *slot += 1;
        eligible.push((row.id.clone(), row.employee_id.clone(), *slot));
    }
    for (sub_id, employee_id, rn) in &eligible {
        owned.push((
            "UPDATE rest_day_substitutes
                SET status = 'used',
                    used_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                    used_by_payslip_id = (SELECT p.id FROM payslips p
                                           WHERE p.employee_id = ?2 AND p.month = ?1 AND p.is_final = 0)
              WHERE id = ?3 AND status = 'available' AND month = ?1
                AND ?4 <= COALESCE((SELECT p.substitute_rest_days FROM payslips p
                                     WHERE p.employee_id = ?2 AND p.month = ?1 AND p.is_final = 0), 0)
                -- نفس فلتر الإيقاف جوه الجملة، ومقروء من القاعدة **وقت التنفيذ** مش من لقطة
                -- القراءة: لو الإيقاف اتضاف بين القراءة والتنفيذ، الرصيد ما يتستهلكش.
                AND COALESCE((SELECT h.status FROM employee_status_history h
                               WHERE h.employee_id = ?2
                                 AND date(h.effective_at) <= (SELECT s2.work_date
                                                                FROM rest_day_substitutes s2
                                                               WHERE s2.id = ?3)
                               ORDER BY h.effective_at DESC LIMIT 1), 'active') <> 'suspended'"
                .to_string(),
            vec![text(month), text(employee_id), text(sub_id), number(*rn)],
        ));
    }

    // ٤) سطور الأيام: حضور، راحة، وتقريب.
    owned.push((DAY_LINES.to_string(), vec![text(month), text(&susp_json)]));
    owned.push((REST_LINES.to_string(), vec![text(month)]));
    owned.push((ROUNDING_LINES.to_string(), vec![text(month)]));

    // ٥) الإضافات.
    owned.push((BONUS_LINES.to_string(), vec![text(month)]));
    owned.push((EXTRA_LINES.to_string(), vec![text(month)]));

    // ٦) الخصومات: سطر بالمطبّق فعلًا + سطر «غير مخصوم» بالفرق.
    for kind in &order {
        let values = if matches!(kind, Kind::Late) {
            vec![text(month), text(&susp_json)]
        } else {
            vec![text(month)]
        };
        owned.push((deduction_lines(*kind, false), values.clone()));
        owned.push((deduction_lines(*kind, true), values));
    }

    // ٧) التجميد (الجزء ٧): في نفس المعاملة — الكشوف تبقى لقطة، والشهر يستنى الاعتماد،
    // والمجاميع تتسجل في `totals_json`.
    if let Some(freeze) = freeze {
        // حارس الحالة: لو الشهر اتقفل/اتغيّر بين القراءة والمعاملة، الصف ده بيكسر الـCHECK
        // فالمعاملة كلها بترجع (والـroute بيحوّلها ٤٠٩).
        owned.push((
            "INSERT INTO payroll_months (month, status)
             SELECT ?1, 'stale_close'
              WHERE EXISTS (SELECT 1 FROM payroll_months WHERE month = ?1 AND status <> 'open')"
                .to_string(),
            vec![text(month)],
        ));
        // حارس المعلقات جوه المعاملة: أي معلّق جديد بين القراءة والقفل بيوقف القفل.
        owned.push((
            "INSERT INTO payroll_months (month, status)
             SELECT ?1, 'blockers_present'
              WHERE EXISTS (SELECT 1 FROM attendance a
                             WHERE a.work_date BETWEEN ?2 AND ?3 AND a.review_status = 'pending')
                 OR EXISTS (SELECT 1 FROM expenses x
                             WHERE x.work_date BETWEEN ?2 AND ?3 AND x.status IN ('pending','first_approved'))
                 OR EXISTS (SELECT 1 FROM penalties x
                             WHERE x.work_date BETWEEN ?2 AND ?3 AND x.status = 'active'
                               AND x.ops_approval_status = 'pending')
                 OR EXISTS (SELECT 1 FROM extra_shifts x
                             WHERE x.work_date BETWEEN ?2 AND ?3 AND x.status IN ('pending','first_approved'))
                 OR EXISTS (SELECT 1 FROM rest_day_requests r
                             WHERE substr(r.effective_from, 1, 7) = substr(?2, 1, 7)
                               AND r.status = 'pending')
                 OR EXISTS (SELECT 1 FROM approval_requests r
                             WHERE r.status = 'pending' AND substr(r.created_at, 1, 7) = substr(?2, 1, 7))
                 OR EXISTS (SELECT 1 FROM employees e
                             WHERE NOT EXISTS (SELECT 1 FROM employee_salaries s
                                                WHERE s.employee_id = e.id AND s.effective_from <= ?3)
                               AND (EXISTS (SELECT 1 FROM attendance a
                                             WHERE a.employee_id = e.id AND a.work_date BETWEEN ?2 AND ?3)
                                 OR EXISTS (SELECT 1 FROM expenses x
                                             WHERE x.employee_id = e.id AND x.work_date BETWEEN ?2 AND ?3)
                                 OR EXISTS (SELECT 1 FROM penalties x
                                             WHERE x.employee_id = e.id AND x.work_date BETWEEN ?2 AND ?3)
                                 OR EXISTS (SELECT 1 FROM bonuses x
                                             WHERE x.employee_id = e.id AND x.work_date BETWEEN ?2 AND ?3)
                                 OR EXISTS (SELECT 1 FROM extra_shifts x
                                             WHERE x.employee_id = e.id AND x.work_date BETWEEN ?2 AND ?3)))"
                .to_string(),
            vec![text(month), text(&first), text(&last)],
        ));
        owned.push((
            "UPDATE payslips SET is_final = 1 WHERE month = ?1 AND is_final = 0".to_string(),
            vec![text(month)],
        ));
        owned.push((
            "INSERT INTO payroll_months (month, status, closed_at, closed_by_user_id, snapshot_at,
                                         totals_json, created_at)
             SELECT ?1, 'awaiting_approval', strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?2,
                    strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                    json_object('employees', count(*),
                                'paid_days', COALESCE(SUM(paid_days), 0),
                                'earned_piasters', COALESCE(SUM(earned_piasters), 0),
                                'bonuses_piasters', COALESCE(SUM(bonuses_piasters), 0),
                                'extra_shifts_piasters', COALESCE(SUM(extra_shifts_piasters), 0),
                                'deductions_applied_piasters', COALESCE(SUM(deductions_applied_piasters), 0),
                                'net_piasters', COALESCE(SUM(net_piasters), 0)),
                    strftime('%Y-%m-%dT%H:%M:%fZ','now')
               FROM payslips WHERE month = ?1 AND is_final = 1
             ON CONFLICT(month) DO UPDATE SET
                status = 'awaiting_approval',
                closed_at = excluded.closed_at,
                closed_by_user_id = excluded.closed_by_user_id,
                snapshot_at = excluded.snapshot_at,
                totals_json = excluded.totals_json,
                unlocked_at = NULL,
                unlocked_by_user_id = NULL,
                reopen_reason = NULL"
                .to_string(),
            vec![text(month), text(&freeze.actor_id)],
        ));
        owned.push((
            "INSERT INTO audit_log (actor_user_id, action, entity_type, entity_id, new_value)
             VALUES (?1, 'payroll.month_closed', 'payroll_month', ?2, ?3)"
                .to_string(),
            vec![
                text(&freeze.actor_id),
                text(month),
                text(freeze.note.as_deref().unwrap_or("")),
            ],
        ));
    }

    let statements: Vec<(&str, Vec<wasm_bindgen::JsValue>)> =
        owned.iter().map(|(sql, values)| (sql.as_str(), values.clone())).collect();
    run_batch_n(&db, statements)
        .await
        .map_err(|_| ApiError::Internal("failed to compute the month payroll"))?;

    let frozen = freeze.is_some();
    let row = bound(
        &db,
        "SELECT count(*) AS c FROM payslips WHERE month = ?1 AND is_final = ?2",
        &[text(month), number(if frozen { 1 } else { 0 })],
    )?
    .first::<CountRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read the computed payslips"))?;
    Ok(row.map(|row| row.c).unwrap_or(0))
}

/// كشف موظف واحد (مسودة أو لقطة) مع سطوره.
pub async fn payslip_for(
    db: &worker::D1Database,
    employee_id: &str,
    month: &str,
) -> Result<Option<(serde_json::Value, Vec<serde_json::Value>)>, ApiError> {
    let slip = bound(
        db,
        "SELECT p.*, e.name_ar AS employee_name, e.code AS employee_code
           FROM payslips p JOIN employees e ON e.id = p.employee_id
          WHERE p.employee_id = ?1 AND p.month = ?2",
        &[text(employee_id), text(month)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read the payslip"))?
    .results::<serde_json::Value>()
    .map_err(|_| ApiError::Internal("failed to read the payslip"))?;
    let Some(slip) = slip.into_iter().next() else {
        return Ok(None);
    };
    let payslip_id = slip
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string();
    let lines = bound(
        db,
        "SELECT kind, ref_id, work_date, description, amount_piasters, original_amount_piasters,
                direction, applied
           FROM payslip_lines WHERE payslip_id = ?1
          ORDER BY CASE kind WHEN 'basic_day' THEN 0 WHEN 'rest_day' THEN 1 ELSE 2 END,
                   work_date, kind",
        &[text(&payslip_id)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read the payslip lines"))?
    .results::<serde_json::Value>()
    .map_err(|_| ApiError::Internal("failed to read the payslip lines"))?;
    Ok(Some((slip, lines)))
}

const PAYSLIPS_INSERT: &str = concat!(
    "INSERT INTO payslips (id, employee_id, month, basic_piasters, daily_rate_piasters, paid_days,
                           rest_days, earned_piasters, earned_numerator_piasters, earned_denominator,
                           late_minutes, late_deduction_piasters, deductions_piasters,
                           additions_piasters, bonuses_piasters, extra_shifts_piasters,
                           expenses_piasters, penalties_piasters, gross_piasters, net_piasters,
                           recorded_rest_days, substitute_rest_days, net_floor_piasters,
                           notes_json, computed_at, is_final)
     WITH base AS (
       SELECT e.id AS employee_id,
              (SELECT s.basic_piasters FROM employee_salaries s
                WHERE s.employee_id = e.id AND s.effective_from <= ?3
                ORDER BY s.effective_from DESC LIMIT 1) AS basic,
              MAX(date(?2), date(e.hired_at)) AS r_start,
              MIN(date(?3), COALESCE(date(e.left_at), date(?3))) AS r_end
         FROM employees e
     ), blocked AS (
       -- أيام الإيقاف اللي بتقع جوّه المدى. يوم الإيقاف نفسه داخل الفترة فما بيتحسبش مدفوع،
       -- والمدى بيرجع يبدأ من يوم العودة.
       SELECT b.*,
              COALESCE((SELECT SUM(MAX(0,
                  CAST(julianday(MIN(json_extract(j.value, '$[2]'), b.r_end)) AS INTEGER)
                - CAST(julianday(MAX(json_extract(j.value, '$[1]'), b.r_start)) AS INTEGER) + 1))
                 FROM json_each(?4) j
                WHERE json_extract(j.value, '$[0]') = b.employee_id), 0) AS suspended_days
         FROM base b
     ), counted AS (
       SELECT b.*,
              MAX(0, CAST(julianday(b.r_end) - julianday(b.r_start) AS INTEGER) + 1
                     - b.suspended_days) AS range_days,
              (SELECT count(*) FROM attendance a
                WHERE a.employee_id = b.employee_id
                  AND a.work_date BETWEEN b.r_start AND b.r_end
                  AND a.status IN ('present','late')
                  AND a.review_status IN ('auto','approved','edited')
                  -- أيام الإيقاف مش مدفوعة، حتى لو فيه بصمة مزروعة جوّاها.
                  AND NOT EXISTS (SELECT 1 FROM json_each(?4) j
                                   WHERE json_extract(j.value, '$[0]') = a.employee_id
                                     AND a.work_date BETWEEN json_extract(j.value, '$[1]')
                                                          AND json_extract(j.value, '$[2]'))) AS attended,
              -- أيام الراحة **المسجلة فعلاً** (معتمدة أو اتحضرت) اللي عدّت، + رصيد البديل
              -- المتاح في الشهر. الأيام الفاضية لوحدها مش راحة: الغياب يفضل غير مدفوع.
              -- H-03: يوم الراحة اللي اتحضر خلاص بيتحسب في `attended` فوق، فمايتحسبش
              -- راحة كمان — غير كده اليوم الواحد يتدفع مرتين (حضور + راحة + بديل).
              (SELECT count(*) FROM rest_days r
                WHERE r.employee_id = b.employee_id
                  AND r.status = 'approved' 
                  AND r.work_date BETWEEN b.r_start AND b.r_end
                  AND r.work_date <= ?5
                  AND NOT EXISTS (SELECT 1 FROM json_each(?4) j
                                   WHERE json_extract(j.value, '$[0]') = r.employee_id
                                     AND r.work_date BETWEEN json_extract(j.value, '$[1]')
                                                          AND json_extract(j.value, '$[2]')))
                AS recorded_rest,
              (SELECT count(*) FROM rest_day_substitutes s
                WHERE s.employee_id = b.employee_id AND s.month = ?1 AND s.status = 'available'
                  -- نفس فلتر الإيقاف: رصيد بيوم جوّه فترة إيقاف مش مدفوع.
                  AND NOT EXISTS (SELECT 1 FROM json_each(?4) j
                                   WHERE json_extract(j.value, '$[0]') = s.employee_id
                                     AND s.work_date BETWEEN json_extract(j.value, '$[1]')
                                                          AND json_extract(j.value, '$[2]')))
                AS substitute_rest,
              -- أيام تحت المراجعة: لا حضور ولا غياب، ومش مدفوعة (قرار ٣١ ديسمبر ٢٠٢٦).
              (SELECT count(*) FROM attendance a
                WHERE a.employee_id = b.employee_id
                  AND a.work_date BETWEEN b.r_start AND b.r_end
                  AND a.review_status = 'pending'
                  AND NOT EXISTS (SELECT 1 FROM json_each(?4) j
                                   WHERE json_extract(j.value, '$[0]') = a.employee_id
                                     AND a.work_date BETWEEN json_extract(j.value, '$[1]')
                                                          AND json_extract(j.value, '$[2]')))
                AS review_days
         FROM blocked b
     ), capped AS (
       SELECT c.*,
              MAX(0, MIN(CAST((SELECT value FROM settings WHERE key = 'payroll.rest_cap_per_month') AS INTEGER), CAST(c.range_days / 7 AS INTEGER))) AS rest_cap
         FROM counted c
     ), days AS (
       SELECT c.*,
              -- H-07: إعداد `leave.paid` لازم يتحكم في الدفع فعلاً. لو صفر، أيام الراحة
              -- (المسجلة والبديل) مش مدفوعة، والقيمة بتتنقل لباقي الحساب من هنا.
              CASE WHEN CAST((SELECT value FROM settings WHERE key = 'leave.paid') AS INTEGER) = 1
                   THEN MAX(0, MIN(c.rest_cap, c.recorded_rest)) ELSE 0 END AS recorded_used,
              CASE WHEN CAST((SELECT value FROM settings WHERE key = 'leave.paid') AS INTEGER) = 1
                   THEN MAX(0, MIN(c.rest_cap - MAX(0, MIN(c.rest_cap, c.recorded_rest)), c.substitute_rest))
                   ELSE 0 END AS substitute_used
         FROM capped c
     ), paid AS (
       SELECT d.*,
              d.recorded_used + d.substitute_used AS rest_days,
              -- قرار محمد ٣١ ديسمبر ٢٠٢٦ (البندان ٥٧ و٦١): الشهر ٣٠ يوم دايمًا، والغياب هو اللي
              -- بيخصم منها: المدفوع = ٣٠ − أيام الغياب − أيام المراجعة (المحدودة بين ٠ و٣٠).
              -- أيام المراجعة بتتقصّ مرتين: مرة من الحضور (فهي مش حضور) ومرة كخصم صريح،
              -- والنتيجة إن اليوم اللي تحت مراجعة ما بيدفعش ومش بيتحسب غياب في نفس الوقت.
              -- الشهر الجزئي (تعيين أو ترك في النص) زي ما هو: أيام الحضور × اليومية من غير تسوية.
              MIN(30, CAST((SELECT value FROM settings WHERE key = 'payroll.paid_days_cap') AS INTEGER),
                  -- الشهر الكامل بلا إيقاف = مقياس الـ٣٠ يوم (٣٠ − الغياب − المراجعة).
                  -- الشهر الجزئي أو اللي فيه إيقاف = أيام الحضور + الراحة المسجلة (زي ما كان).
                  CASE WHEN d.r_start > date(?2) OR d.r_end < date(?3) OR d.suspended_days > 0
                       THEN d.attended + d.recorded_used + d.substitute_used
                       ELSE MAX(0,
                                30
                                - MAX(0, d.range_days - d.attended - d.review_days
                                          - (d.recorded_used + d.substitute_used))
                                - d.review_days)
                  END) AS paid_days
         FROM days d
     ), money AS (
       SELECT d.*,
         (COALESCE(d.basic, 0) * d.paid_days * 2 + 30) / (2 * 30) AS earned,
         COALESCE((SELECT SUM(x.amount_piasters) FROM bonuses x
                    WHERE x.employee_id = d.employee_id AND x.status = 'active'
                      AND substr(x.work_date, 1, 7) = ?1), 0) AS bonuses,
         COALESCE((SELECT SUM(x.price_piasters) FROM extra_shifts x
                    WHERE x.employee_id = d.employee_id AND x.status = 'approved'
                      AND substr(x.work_date, 1, 7) = ?1), 0) AS extras,
         COALESCE((SELECT SUM(x.amount_piasters) FROM expenses x
                    WHERE x.employee_id = d.employee_id AND x.status = 'approved'
                      AND substr(x.work_date, 1, 7) = ?1), 0) AS expenses,
         COALESCE((SELECT SUM(x.amount_piasters) FROM penalties x
                    WHERE x.employee_id = d.employee_id AND x.status = 'active'
                      AND x.ops_approval_status IN ('not_required','approved')
                      AND substr(x.work_date, 1, 7) = ?1), 0) AS penalties,
         -- يوم الإيقاف ما يتحملش خصم تأخير: اليوم نفسه غير مدفوع، فالخصم عليه عقوبة بلا مقابل.
         COALESCE((SELECT SUM(x.late_deduction_piasters) FROM attendance x
                    WHERE x.employee_id = d.employee_id AND x.status = 'late'
                      AND x.review_status IN ('auto','approved','edited')
                      AND substr(x.work_date, 1, 7) = ?1
                      AND NOT EXISTS (SELECT 1 FROM json_each(?4) j
                                       WHERE json_extract(j.value, '$[0]') = x.employee_id
                                         AND x.work_date BETWEEN json_extract(j.value, '$[1]')
                                                             AND json_extract(j.value, '$[2]'))), 0) AS late_deduction,
         COALESCE((SELECT SUM(x.late_minutes) FROM attendance x
                    WHERE x.employee_id = d.employee_id AND x.status = 'late'
                      AND x.review_status IN ('auto','approved','edited')
                      AND substr(x.work_date, 1, 7) = ?1
                      AND NOT EXISTS (SELECT 1 FROM json_each(?4) j
                                       WHERE json_extract(j.value, '$[0]') = x.employee_id
                                         AND x.work_date BETWEEN json_extract(j.value, '$[1]')
                                                             AND json_extract(j.value, '$[2]'))), 0) AS late_minutes
       FROM paid d
     )
     SELECT lower(hex(randomblob(16))), m.employee_id, ?1,
            COALESCE(m.basic, 0),
            COALESCE(m.basic, 0) / 30,
            m.paid_days,
            m.rest_days,
            m.earned,
            COALESCE(m.basic, 0) * m.paid_days,
            30,
            m.late_minutes,
            m.late_deduction,
            m.expenses + m.penalties + m.late_deduction,
            m.bonuses + m.extras,
            m.bonuses,
            m.extras,
            m.expenses,
            m.penalties,
            m.earned + m.bonuses + m.extras,
            0,
            m.recorded_used,
            m.substitute_used,
            CAST((SELECT value FROM settings WHERE key = 'payroll.net_floor_piasters') AS INTEGER),
            json_object('paid_days', m.paid_days, 'rest_days', m.rest_days,
                        'recorded_rest_days', m.recorded_used, 'substitute_rest_days', m.substitute_used,
                        'range_start', m.r_start, 'range_end', m.r_end, 'month_days', 30,
                        'attended_days', m.attended, 'range_days', m.range_days,
                        'no_basic', CASE WHEN m.basic IS NULL THEN 1 ELSE 0 END),
            strftime('%Y-%m-%dT%H:%M:%fZ','now'), 0
       FROM money m
      WHERE m.basic IS NOT NULL
         OR m.attended > 0
         OR m.bonuses + m.extras + m.expenses + m.penalties + m.late_deduction > 0"
);

const DAY_LINES: &str = concat!(
    "INSERT INTO payslip_lines (id, payslip_id, kind, ref_id, work_date, description,
                                amount_piasters, original_amount_piasters, direction, applied)
     SELECT lower(hex(randomblob(16))), p.id, 'basic_day', a.id, a.work_date,
            CASE WHEN a.status = 'late' THEN 'يوم حضور (متأخر)' ELSE 'يوم حضور' END,
            CAST(p.basic_piasters / 30 AS INTEGER),
            CAST(p.basic_piasters / 30 AS INTEGER),
            'addition', 1
       FROM attendance a JOIN payslips p ON p.employee_id = a.employee_id
      WHERE p.month = ?1 AND p.is_final = 0
        AND a.work_date BETWEEN json_extract(p.notes_json, '$.range_start')
                            AND json_extract(p.notes_json, '$.range_end')
        AND a.status IN ('present','late')
        AND a.review_status IN ('auto','approved','edited')
        AND NOT EXISTS (SELECT 1 FROM json_each(?2) j
                         WHERE json_extract(j.value, '$[0]') = a.employee_id
                           AND a.work_date BETWEEN json_extract(j.value, '$[1]')
                                               AND json_extract(j.value, '$[2]'))"
);

const REST_LINES: &str = concat!(
    "INSERT INTO payslip_lines (id, payslip_id, kind, ref_id, work_date, description,
                                amount_piasters, original_amount_piasters, direction, applied)
     WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 31)
     SELECT lower(hex(randomblob(16))), p.id, 'rest_day', NULL, NULL,
            'راحة أسبوعية مدفوعة ' || n.i,
            CAST(p.basic_piasters / 30 AS INTEGER),
            CAST(p.basic_piasters / 30 AS INTEGER),
            'addition', 1
       FROM payslips p JOIN n ON n.i <= p.rest_days
      WHERE p.month = ?1 AND p.is_final = 0"
);

const ROUNDING_LINES: &str = concat!(
    "INSERT INTO payslip_lines (id, payslip_id, kind, ref_id, work_date, description,
                                amount_piasters, original_amount_piasters, direction, applied)
     SELECT lower(hex(randomblob(16))), p.id, 'rounding', NULL, NULL, 'تقريب المستحق',
            p.earned_piasters - (SELECT COALESCE(SUM(l.amount_piasters), 0) FROM payslip_lines l
                                  WHERE l.payslip_id = p.id AND l.kind IN ('basic_day','rest_day')),
            p.earned_piasters - (SELECT COALESCE(SUM(l.amount_piasters), 0) FROM payslip_lines l
                                  WHERE l.payslip_id = p.id AND l.kind IN ('basic_day','rest_day')),
            'addition', 1
       FROM payslips p
      WHERE p.month = ?1 AND p.is_final = 0
        AND p.earned_piasters <> (SELECT COALESCE(SUM(l.amount_piasters), 0) FROM payslip_lines l
                                   WHERE l.payslip_id = p.id AND l.kind IN ('basic_day','rest_day'))"
);

const BONUS_LINES: &str = concat!(
    "INSERT INTO payslip_lines (id, payslip_id, kind, ref_id, work_date, description,
                                amount_piasters, original_amount_piasters, direction, applied)
     SELECT lower(hex(randomblob(16))), p.id, 'bonus', x.id, x.work_date,
            'مكافأة: ' || x.reason, x.amount_piasters, x.amount_piasters, 'addition', 1
       FROM bonuses x JOIN payslips p ON p.employee_id = x.employee_id
      WHERE p.month = ?1 AND p.is_final = 0 AND x.status = 'active'
        AND substr(x.work_date, 1, 7) = ?1"
);

const EXTRA_LINES: &str = concat!(
    "INSERT INTO payslip_lines (id, payslip_id, kind, ref_id, work_date, description,
                                amount_piasters, original_amount_piasters, direction, applied)
     SELECT lower(hex(randomblob(16))), p.id, 'extra_shift', x.id, x.work_date,
            'تطبيق' || CASE WHEN s.name_ar IS NOT NULL THEN ' — ' || s.name_ar ELSE '' END,
            x.price_piasters, x.price_piasters, 'addition', 1
       FROM extra_shifts x JOIN payslips p ON p.employee_id = x.employee_id
       LEFT JOIN sites s ON s.id = x.site_id
      WHERE p.month = ?1 AND p.is_final = 0 AND x.status = 'approved'
        AND substr(x.work_date, 1, 7) = ?1"
);

/// سطور صنف خصم: المطبّق فعلًا، أو «غير مخصوم» بالفرق (بمبلغ صفر عشان مجموع السطور = الصافي).
fn deduction_lines(kind: Kind, unapplied: bool) -> String {
    let (table, base_filter, amount, date, label) = kind.source();
    // سطر خصم التأخير بيستبعد أيام الإيقاف زي المجموع بالظبط.
    let susp_filter = |alias: &str| {
        if matches!(kind, Kind::Late) {
            format!(
                " AND NOT EXISTS (SELECT 1 FROM json_each(?2) j
                                   WHERE json_extract(j.value, '$[0]') = {alias}.employee_id
                                     AND {alias}.work_date BETWEEN json_extract(j.value, '$[1]')
                                                                AND json_extract(j.value, '$[2]'))"
            )
        } else {
            String::new()
        }
    };
    let filter = format!("{base_filter}{}", susp_filter("x"));
    let pool = kind.pool_column();
    let kind_key = match kind {
        Kind::Expenses => "expense",
        Kind::Penalties => "penalty",
        Kind::Late => "late",
    };
    let amount_y = amount.replace("x.", "y.");
    let allocated = format!(
        "MIN({amount}, MAX(0, p.{pool} - COALESCE((SELECT SUM({amount_y}) FROM {table} y
            WHERE y.employee_id = x.employee_id AND {filter_y}
              AND substr({date_y}, 1, 7) = ?1
              AND ({date_y} < {date} OR ({date_y} = {date} AND y.id < x.id))), 0)))",
        filter_y = format!("{}{}", base_filter.replace("x.", "y."), susp_filter("y")),
        date_y = date.replace("x.", "y."),
    );
    if unapplied {
        format!(
            "WITH alloc AS (
               SELECT x.id AS ref_id, {date} AS work_date, {amount} AS original,
                      {allocated} AS applied_amount, p.id AS payslip_id
                 FROM {table} x JOIN payslips p ON p.employee_id = x.employee_id
                WHERE p.month = ?1 AND p.is_final = 0 AND {filter}
                  AND substr({date}, 1, 7) = ?1
             )
             INSERT INTO payslip_lines (id, payslip_id, kind, ref_id, work_date, description,
                                        amount_piasters, original_amount_piasters, direction, applied)
             SELECT lower(hex(randomblob(16))), payslip_id, '{kind_key}', ref_id, work_date,
                    '{label} غير مخصوم — الأصلي ' || original || ' والمخصوم ' || applied_amount
                      || ' (حد الخصم)',
                    0, original, 'deduction', 0
               FROM alloc WHERE applied_amount < original"
        )
    } else {
        format!(
            "WITH alloc AS (
               SELECT x.id AS ref_id, {date} AS work_date, {amount} AS original,
                      {allocated} AS applied_amount, p.id AS payslip_id
                 FROM {table} x JOIN payslips p ON p.employee_id = x.employee_id
                WHERE p.month = ?1 AND p.is_final = 0 AND {filter}
                  AND substr({date}, 1, 7) = ?1
             )
             INSERT INTO payslip_lines (id, payslip_id, kind, ref_id, work_date, description,
                                        amount_piasters, original_amount_piasters, direction, applied)
             SELECT lower(hex(randomblob(16))), payslip_id, '{kind_key}', ref_id, work_date,
                    CASE WHEN applied_amount < original
                         THEN '{label} — المخصوم من ' || original
                         ELSE '{label}' END,
                    applied_amount, original, 'deduction', 1
               FROM alloc"
        )
    }
}


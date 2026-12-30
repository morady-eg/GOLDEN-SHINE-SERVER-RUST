//! الجزء ٥ — سقف المصاريف: شرط SQL واحد لكل مسار بيكتب مبلغ.
//!
//! القاعدة (٢٤ و٢٨ ديسمبر ٢٠٢٦): المتاح للخصم = الأساسي − أرضية الصافي − إجمالي اللي عليه
//! في نفس الشهر (مصاريف معتمدة + جزاءات نشطة معتمدة + خصم التأخير + أي خصم تاني).
//!
//! **مفيش أي حساب سقف في Rust**: الشرط بيتنفذ جوه نفس جملة الكتابة، وكل أرقامه بتتقرا من
//! القاعدة في نفس اللحظة (الأساسي من `employee_salaries`، الأرضية من `settings`،
//! وخصم التأخير من `attendance.late_deduction_piasters` المخزّن على كل صف).
//! عشان كده طلبين متزامنين ما بيعدّوش السقف.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::parts::security::routes::bound;

use super::common::{maybe, number, text};

/// شرط السقف. كل قيمه بلاستخدام `?` بالترتيب اللي في [`cap_values`].
///
/// الترتيب: المبلغ الجديد، الموظف، الشهر، استثناء مصروف، الموظف، الشهر، استثناء جزاء،
/// الموظف، الشهر، الموظف (للأساسي)، تاريخ الأساسي.
/// شرط السقف بنصوص ثابتة وأرقام معاملات صريحة.
///
/// D1 بيربط القيم بالترتيب، وعلامة `?` المجرّدة بتترقّم جوّه SQLite بالترتيب اللي بتظهر بيه،
/// وده مش مضمون لما الجملة بتتجمّع من أجزاء. فكل موقع بياخد نسخة بأرقام صريحة متسلسلة
/// ورا معاملاته هو (مثلًا معاملات ?1 و?2 قبله تبقى الشرط من ?3).
#[macro_export]
macro_rules! cap_sql {
    (1) => { $crate::cap_sql!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11) };
    (2) => { $crate::cap_sql!(2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12) };
    (3) => { $crate::cap_sql!(3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13) };
    (4) => { $crate::cap_sql!(4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14) };
    (11) => { $crate::cap_sql!(11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21) };
    ($amount:literal, $emp1:literal, $month1:literal, $excl_exp:literal,
     $emp2:literal, $month2:literal, $excl_pen:literal,
     $emp3:literal, $month3:literal, $emp4:literal, $date:literal) => {
        concat!(
            "(?", $amount, " + COALESCE((SELECT SUM(e.amount_piasters) FROM expenses e",
            " WHERE e.employee_id = ?", $emp1, " AND e.status = 'approved'",
            " AND substr(e.work_date, 1, 7) = ?", $month1,
            " AND (?", $excl_exp, " IS NULL OR e.id <> ?", $excl_exp, ")), 0)",
            " + COALESCE((SELECT SUM(p.amount_piasters) FROM penalties p",
            " WHERE p.employee_id = ?", $emp2, " AND p.status = 'active'",
            " AND p.ops_approval_status IN ('not_required','approved')",
            " AND substr(p.work_date, 1, 7) = ?", $month2,
            " AND (?", $excl_pen, " IS NULL OR p.id <> ?", $excl_pen, ")), 0)",
            " + COALESCE((SELECT SUM(a.late_deduction_piasters) FROM attendance a",
            " WHERE a.employee_id = ?", $emp3, " AND substr(a.work_date, 1, 7) = ?", $month3,
            " AND a.status = 'late' AND a.review_status IN ('auto','approved','edited')), 0)",
            ") <= (COALESCE((SELECT basic_piasters FROM employee_salaries",
            " WHERE employee_id = ?", $emp4, " AND effective_from <= ?", $date,
            " ORDER BY effective_from DESC LIMIT 1), 0)",
            " - COALESCE((SELECT CAST(value AS INTEGER) FROM settings",
            " WHERE key = 'payroll.net_floor_piasters'), 0))"
        )
    };
}

/// شرط السقف **وقت الطلب**: بيحسب كمان المصاريف المعلّقة والموافقة الأولى، عشان الطلب
/// اللي هيعدّي المتاح يترفض فورًا بدل ما يتقبل ويتعلق وبعدين يترفض عند الاعتماد.
#[macro_export]
macro_rules! cap_sql_request {
    (1) => { $crate::cap_sql_request!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11) };
    (2) => { $crate::cap_sql_request!(2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12) };
    (3) => { $crate::cap_sql_request!(3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13) };
    (4) => { $crate::cap_sql_request!(4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14) };
    (8) => { $crate::cap_sql_request!(8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18) };
    ($amount:literal, $emp1:literal, $month1:literal, $excl_exp:literal,
     $emp2:literal, $month2:literal, $excl_pen:literal,
     $emp3:literal, $month3:literal, $emp4:literal, $date:literal) => {
        concat!(
            "(?", $amount, " + COALESCE((SELECT SUM(e.amount_piasters) FROM expenses e",
            " WHERE e.employee_id = ?", $emp1,
            " AND e.status IN ('pending','first_approved','approved')",
            " AND substr(e.work_date, 1, 7) = ?", $month1,
            " AND (?", $excl_exp, " IS NULL OR e.id <> ?", $excl_exp, ")), 0)",
            " + COALESCE((SELECT SUM(p.amount_piasters) FROM penalties p",
            " WHERE p.employee_id = ?", $emp2, " AND p.status = 'active'",
            " AND p.ops_approval_status IN ('not_required','approved')",
            " AND substr(p.work_date, 1, 7) = ?", $month2,
            " AND (?", $excl_pen, " IS NULL OR p.id <> ?", $excl_pen, ")), 0)",
            " + COALESCE((SELECT SUM(a.late_deduction_piasters) FROM attendance a",
            " WHERE a.employee_id = ?", $emp3, " AND substr(a.work_date, 1, 7) = ?", $month3,
            " AND a.status = 'late' AND a.review_status IN ('auto','approved','edited')), 0)",
            ") <= (COALESCE((SELECT basic_piasters FROM employee_salaries",
            " WHERE employee_id = ?", $emp4, " AND effective_from <= ?", $date,
            " ORDER BY effective_from DESC LIMIT 1), 0)",
            " - COALESCE((SELECT CAST(value AS INTEGER) FROM settings",
            " WHERE key = 'payroll.net_floor_piasters'), 0))"
        )
    };
}

/// قيم شرط السقف بنفس ترتيب [`CAP_CONDITION`].
pub fn cap_values(
    amount_piasters: i64,
    employee_id: &str,
    month: &str,
    exclude_expense: Option<&str>,
    exclude_penalty: Option<&str>,
    on_date: &str,
) -> Vec<wasm_bindgen::JsValue> {
    vec![
        number(amount_piasters),
        text(employee_id),
        text(month),
        maybe(exclude_expense),
        text(employee_id),
        text(month),
        maybe(exclude_penalty),
        text(employee_id),
        text(month),
        text(employee_id),
        text(on_date),
    ]
}

#[derive(Deserialize)]
struct OkRow {
    ok: i64,
}

/// فحص السقف قبل الكتابة (وقت الطلب أو التعديل): نفس الشرط بالظبط، من غير أي حساب في Rust.
///
/// ده **مش** الحارس النهائي — الحارس هو نفس الشرط جوّه جملة الكتابة.
pub async fn cap_allows(
    db: &worker::D1Database,
    amount_piasters: i64,
    employee_id: &str,
    month: &str,
    exclude_expense: Option<&str>,
    exclude_penalty: Option<&str>,
    on_date: &str,
) -> Result<bool, ApiError> {
    let sql = format!("SELECT CASE WHEN {} THEN 1 ELSE 0 END AS ok", crate::cap_sql_request!(1));
    let values = cap_values(amount_piasters, employee_id, month, exclude_expense, exclude_penalty, on_date);
    let row = bound(db, &sql, &values)?
        .first::<OkRow>(None)
        .await
        .map_err(|_| ApiError::Internal("failed to check the deduction cap"))?;
    Ok(row.map(|row| row.ok == 1).unwrap_or(false))
}

/// الأساسي الساري في تاريخ معيّن — للرسائل بس (السقف نفسه بيتحسب في SQL).
pub async fn basic_salary(
    db: &worker::D1Database,
    employee_id: &str,
    on_date: &str,
) -> Result<Option<i64>, ApiError> {
    #[derive(Deserialize)]
    struct SalaryRow {
        basic_piasters: i64,
    }
    Ok(bound(
        db,
        "SELECT basic_piasters FROM employee_salaries
          WHERE employee_id = ?1 AND effective_from <= ?2
          ORDER BY effective_from DESC LIMIT 1",
        &[text(employee_id), text(on_date)],
    )?
    .first::<SalaryRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to read salary"))?
    .map(|row| row.basic_piasters))
}

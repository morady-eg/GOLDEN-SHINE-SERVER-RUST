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

/// شرط السقف — **نسخة واحدة لكل المسارات**.
///
/// بيدخل في الحساب كل اللي بيتخصم من نفس الشهر:
/// - المصاريف **المعلّقة والموافقة أول مرة والمعتمدة** (المعلّق بيحجز من المتاح وقت الطلب،
///   والقرار في المراجعة كان: المعلّق يتحسب وقت الطلب مش يتقبل ويتعلق وبعدين يترفض)،
/// - الجزاءات النشطة اللي اعتمادها خلص (`not_required` أو `approved`)،
/// - خصم التأخير المخزّن على صف الحضور.
///
/// **نفس الشرط في كل جملة كتابة** ممكن تزوّد أو تعتمد أو تعدّل مبلغ: إنشاء مصروف، تعديل
/// مصروف، اعتماد مصروف، توقيع جزاء، اعتماد جزاء المشرف، وتغيير مبلغ باعتراض. لو حارس مسار
/// شايف المعلّق ومسار تاني مش شايفه، الطلبات بتعدّي السقف من باب الجزاءات.
///
/// D1 بيربط القيم بالترتيب، وعلامة `?` المجرّدة مش مضمونة الترتيب لما الجملة بتتجمّع من
/// أجزاء، فكل موقع بياخد نسخة بأرقام معاملات صريحة متسلسلة ورا معاملاته هو (مثلًا لو قبله
/// `?1` و`?2` تبقى الشرط من `?3`). الأرقام دي هي أول معامل في الشرط.
#[macro_export]
macro_rules! cap_sql {
    (1) => { $crate::cap_sql!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11) };
    (2) => { $crate::cap_sql!(2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12) };
    (3) => { $crate::cap_sql!(3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13) };
    (4) => { $crate::cap_sql!(4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14) };
    (5) => { $crate::cap_sql!(5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15) };
    (6) => { $crate::cap_sql!(6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16) };
    (7) => { $crate::cap_sql!(7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17) };
    (8) => { $crate::cap_sql!(8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18) };
    (9) => { $crate::cap_sql!(9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19) };
    (10) => { $crate::cap_sql!(10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20) };
    (11) => { $crate::cap_sql!(11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21) };
    (12) => { $crate::cap_sql!(12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22) };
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
    let sql = format!("SELECT CASE WHEN {} THEN 1 ELSE 0 END AS ok", crate::cap_sql!(1));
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

#[cfg(test)]
mod cap_sql_numbering {
    /// كل أرقام المعاملات في جملة، بترتيب ظهورها من غير تكرار.
    fn numbers(sql: &str) -> Vec<u32> {
        let bytes = sql.as_bytes();
        let mut found: Vec<u32> = Vec::new();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'?' {
                let start = index + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                assert!(end > start, "علامة ? مجرّدة في: {sql}");
                let value: u32 = sql[start..end].parse().expect("رقم معامل");
                if !found.contains(&value) {
                    found.push(value);
                }
                index = end;
            } else {
                index += 1;
            }
        }
        found
    }

    #[test]
    fn every_arm_is_sequential_from_its_start() {
        for start in 1u32..=12 {
            let sql = match start {
                1 => crate::cap_sql!(1),
                2 => crate::cap_sql!(2),
                3 => crate::cap_sql!(3),
                4 => crate::cap_sql!(4),
                5 => crate::cap_sql!(5),
                6 => crate::cap_sql!(6),
                7 => crate::cap_sql!(7),
                8 => crate::cap_sql!(8),
                9 => crate::cap_sql!(9),
                10 => crate::cap_sql!(10),
                11 => crate::cap_sql!(11),
                _ => crate::cap_sql!(12),
            };
            let expected: Vec<u32> = (start..start + 11).collect();
            assert_eq!(numbers(sql), expected, "ترقيم معاملات النسخة اللي بتبدأ من ?{start}");
        }
    }

    /// مواقع الاستدعاء الفعلية: الحارس بيبدأ بعد معاملات الجملة اللي قبله.
    #[test]
    fn call_sites_start_after_their_own_parameters() {
        // اعتماد مصروف / اعتماد جزاء مشرف / تغيير مبلغ باعتراض: معاملين قبلهم (?1 ?2) → من ?3.
        assert_eq!(numbers(crate::cap_sql!(3))[0], 3);
        // تعديل مصروف: المبلغ والمعرّف والنافذة (?1..?3) → من ?4.
        assert_eq!(numbers(crate::cap_sql!(4))[0], 4);
        // إنشاء مصروف: سبع معاملات قبل الحارس (?1..?7) → من ?8.
        assert_eq!(numbers(crate::cap_sql!(8))[0], 8);
        // توقيع جزاء: عشرة معاملات قبل الحارس (?1..?10) → من ?11.
        assert_eq!(numbers(crate::cap_sql!(11))[0], 11);
    }

    /// كل المسارات بتستخدم نفس نص الشرط بالظبط — يعني نفس الحساب ونفس الحالات المحسوبة.
    #[test]
    fn all_paths_share_one_condition() {
        let three = crate::cap_sql!(3);
        let eleven = crate::cap_sql!(11);
        let strip = |sql: &str| -> String {
            let mut out = String::new();
            let bytes = sql.as_bytes();
            let mut index = 0;
            while index < bytes.len() {
                if bytes[index] == b'?' {
                    let mut end = index + 1;
                    while end < bytes.len() && bytes[end].is_ascii_digit() {
                        end += 1;
                    }
                    out.push('?');
                    index = end;
                } else {
                    out.push(bytes[index] as char);
                    index += 1;
                }
            }
            out
        };
        assert_eq!(strip(three), strip(eleven), "نص الشرط لازم يكون واحد في كل المسارات");
        assert!(three.contains("'pending','first_approved','approved'"), "المعلّق لازم يتحسب في كل المسارات");
    }
}

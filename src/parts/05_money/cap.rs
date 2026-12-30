//! الجزء ٥ — سقف المصاريف والخصومات في الشهر.
//!
//! القاعدة (٢٤ و٢٨ ديسمبر ٢٠٢٦): سقف المصاريف = الأساسي، ومحتسب على **إجمالي اللي عليه**
//! في نفس الشهر: مصاريف معتمدة + جزاءات نشطة معتمدة + خصم التأخير + أي خصم تاني.
//! والمتاح للطلب = الأساسي − أرضية الصافي − الخصومات التانية (قرار ٢٣).
//!
//! نفس الدالة بتتنادى وقت الطلب ووقت الاعتماد، والأرقام اللي بتتغيّر بالتوازي (المصاريف
//! والجزاءات) بتتراجع تاني جوه نفس المعاملة.

use serde::Deserialize;
use worker::*;

use crate::error::ApiError;
use crate::parts::attendance::settings::int_setting_checked;
use crate::parts::security::routes::bound;

use super::common::{db, month_of, number, text};

#[derive(Deserialize)]
struct SumRow {
    total: i64,
}

#[derive(Deserialize)]
struct SalaryRow {
    basic_piasters: i64,
}

/// الأساسي الساري في تاريخ معيّن: آخر صف `effective_from` ما بعدوش التاريخ.
pub async fn basic_salary(
    db: &worker::D1Database,
    employee_id: &str,
    on_date: &str,
) -> Result<Option<i64>, ApiError> {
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

/// المصاريف المعتمدة في الشهر (مع استثناء طلب واحد وقت اعتماده هو نفسه).
pub async fn approved_expenses(
    db: &worker::D1Database,
    employee_id: &str,
    month: &str,
    exclude_id: Option<&str>,
) -> Result<i64, ApiError> {
    let exclude = exclude_id.unwrap_or("");
    Ok(bound(
        db,
        "SELECT COALESCE(SUM(amount_piasters), 0) AS total FROM expenses
          WHERE employee_id = ?1 AND status = 'approved' AND substr(work_date, 1, 7) = ?2
            AND id <> ?3",
        &[text(employee_id), text(month), text(exclude)],
    )?
    .first::<SumRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to sum expenses"))?
    .map(|row| row.total)
    .unwrap_or(0))
}

/// الجزاءات اللي بتتخصم فعلًا: نشطة، ومعتمدة من مدير التشغيل (أو مسجلة منه أصلًا).
pub async fn active_penalties(
    db: &worker::D1Database,
    employee_id: &str,
    month: &str,
) -> Result<i64, ApiError> {
    Ok(bound(
        db,
        "SELECT COALESCE(SUM(amount_piasters), 0) AS total FROM penalties
          WHERE employee_id = ?1 AND status = 'active'
            AND ops_approval_status IN ('not_required', 'approved')
            AND substr(work_date, 1, 7) = ?2",
        &[text(employee_id), text(month)],
    )?
    .first::<SumRow>(None)
    .await
    .map_err(|_| ApiError::Internal("failed to sum penalties"))?
    .map(|row| row.total)
    .unwrap_or(0))
}

#[derive(Deserialize)]
struct LateRow {
    site_id: Option<String>,
    late_minutes: i64,
}

/// خصم التأخير: بيتحسب بس لو المفتاح مفتوح لقواعد موقع البصمة، والشرائح بتغلب معدل الدقيقة.
pub async fn lateness_deduction(
    db: &worker::D1Database,
    employee_id: &str,
    month: &str,
) -> Result<i64, ApiError> {
    let rows = bound(
        db,
        "SELECT site_id, late_minutes FROM attendance
          WHERE employee_id = ?1 AND status = 'late' AND late_minutes > 0
            AND review_status IN ('auto', 'approved', 'edited')
            AND substr(work_date, 1, 7) = ?2",
        &[text(employee_id), text(month)],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to read attendance for lateness"))?
    .results::<LateRow>()
    .map_err(|_| ApiError::Internal("failed to read attendance for lateness"))?;

    let mut cache: std::collections::BTreeMap<Option<String>, crate::parts::time::rules::Rules> =
        std::collections::BTreeMap::new();
    let mut total = 0_i64;
    for row in rows {
        if !cache.contains_key(&row.site_id) {
            let (rules, _) = crate::parts::time::rules::resolve_rules(db, row.site_id.as_deref()).await?;
            cache.insert(row.site_id.clone(), rules);
        }
        let rules = cache.get(&row.site_id).expect("rules cached");
        if rules.late_deduction_enabled == 0 {
            continue;
        }
        total += late_amount(rules, row.late_minutes);
    }
    Ok(total)
}

/// مبلغ التأخير لدقيقة واحدة: الشريحة اللي التأخير واقع فيها، وإلا معدل الدقيقة.
pub fn late_amount(rules: &crate::parts::time::rules::Rules, minutes: i64) -> i64 {
    if minutes <= 0 {
        return 0;
    }
    if let Some(raw) = rules.late_deduction_tiers_json.as_deref() {
        if let Ok(serde_json::Value::Array(tiers)) = serde_json::from_str::<serde_json::Value>(raw) {
            for tier in tiers {
                let up_to = tier.get("up_to_minutes").and_then(|value| value.as_i64()).unwrap_or(0);
                let amount = tier.get("amount_piasters").and_then(|value| value.as_i64()).unwrap_or(0);
                if minutes <= up_to {
                    return amount;
                }
            }
        }
    }
    minutes * rules.late_minute_rate_piasters
}

/// إجمالي اللي اتخصم من الموظف في الشهر.
pub async fn deductions_in_month(
    db: &worker::D1Database,
    employee_id: &str,
    month: &str,
    exclude_expense: Option<&str>,
) -> Result<i64, ApiError> {
    Ok(approved_expenses(db, employee_id, month, exclude_expense).await?
        + active_penalties(db, employee_id, month).await?
        + lateness_deduction(db, employee_id, month).await?)
}

/// الحد اللي بيتقارن بيه: الأساسي − الأرضية.
pub struct Budget {
    pub basic_piasters: i64,
    pub floor_piasters: i64,
    pub other_deductions_piasters: i64,
    pub available_piasters: i64,
}

/// المتاح للخصم. `None` = مفيش أساسي متسجل للموظف (طلب المصاريف بيترفض برسالة واضحة).
pub async fn budget_for(
    env: &Env,
    db: &worker::D1Database,
    employee_id: &str,
    date: &str,
    exclude_expense: Option<&str>,
) -> Result<Option<Budget>, ApiError> {
    let Some(basic) = basic_salary(db, employee_id, date).await? else {
        return Ok(None);
    };
    let floor = int_setting_checked(env, "payroll.net_floor_piasters").await?;
    let month = month_of(date).to_string();
    let other = deductions_in_month(db, employee_id, &month, exclude_expense).await?;
    let available = (basic - floor - other).max(0);
    Ok(Some(Budget {
        basic_piasters: basic,
        floor_piasters: floor,
        other_deductions_piasters: other,
        available_piasters: available,
    }))
}

/// نفس شرط الحد لكن جوه SQL: بيتنفذ في نفس جملة الكتابة، فطلبين متزامنين ما بيعدّوش السقف.
///
/// `budget` بيتحسب قبلها في Rust (الأساسي والأرضية وخصم التأخير)، والشرط بيعيد قراءة
/// المصاريف والجزاءات من القاعدة في نفس اللحظة.
pub fn cap_condition() -> &'static str {
    "(
       ?6 + COALESCE((SELECT SUM(e.amount_piasters) FROM expenses e
                       WHERE e.employee_id = ?7 AND e.status = 'approved'
                         AND substr(e.work_date, 1, 7) = ?8 AND e.id <> ?5), 0)
          + COALESCE((SELECT SUM(p.amount_piasters) FROM penalties p
                       WHERE p.employee_id = ?7 AND p.status = 'active'
                         AND p.ops_approval_status IN ('not_required','approved')
                         AND substr(p.work_date, 1, 7) = ?8), 0)
     ) <= ?9"
}

pub fn database(env: &Env) -> Result<worker::D1Database, ApiError> {
    db(env)
}

pub fn piasters(value: i64) -> wasm_bindgen::JsValue {
    number(value)
}

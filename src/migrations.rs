//! الترحيلات المدمجة في الـWorker. الملفات نفسها في `migrations/`، والمحتوى هنا نسخة وقت البناء.
//! ممنوع تعديل ملف اتطبق؛ التعديل بترحيل جديد.

pub struct Migration {
    pub version: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration { version: "0001_init", sql: include_str!("../migrations/0001_init.sql") },
    Migration { version: "0002_security", sql: include_str!("../migrations/0002_security.sql") },
    Migration { version: "0003_password_iterations_setting", sql: include_str!("../migrations/0003_password_iterations_setting.sql") },
    Migration { version: "0004_permissions_approved", sql: include_str!("../migrations/0004_permissions_approved.sql") },
    Migration { version: "0005_employees_sites_shifts", sql: include_str!("../migrations/0005_employees_sites_shifts.sql") },
    Migration { version: "0006_salary_effective_date_guard", sql: include_str!("../migrations/0006_salary_effective_date_guard.sql") },
    Migration { version: "0007_part2_followups", sql: include_str!("../migrations/0007_part2_followups.sql") },
    Migration { version: "0008_part2_hardening", sql: include_str!("../migrations/0008_part2_hardening.sql") },
    Migration { version: "0009_real_date_checks", sql: include_str!("../migrations/0009_real_date_checks.sql") },
    Migration { version: "0010_hired_at_strict", sql: include_str!("../migrations/0010_hired_at_strict.sql") },
    Migration { version: "0011_employee_id_cards", sql: include_str!("../migrations/0011_employee_id_cards.sql") },
    Migration { version: "0012_time_rules", sql: include_str!("../migrations/0012_time_rules.sql") },
    Migration { version: "0013_attendance", sql: include_str!("../migrations/0013_attendance.sql") },
    Migration { version: "0014_review_provisional", sql: include_str!("../migrations/0014_review_provisional.sql") },
    Migration { version: "0015_money", sql: include_str!("../migrations/0015_money.sql") },
    Migration { version: "0016_expenses_request_scope", sql: include_str!("../migrations/0016_expenses_request_scope.sql") },
    Migration { version: "0017_expense_reject_reason", sql: include_str!("../migrations/0017_expense_reject_reason.sql") },
    Migration { version: "0018_payroll", sql: include_str!("../migrations/0018_payroll.sql") },
    Migration { version: "0019_late_deduction_rate", sql: include_str!("../migrations/0019_late_deduction_rate.sql") },
    Migration { version: "0020_payslip_line_kinds", sql: include_str!("../migrations/0020_payslip_line_kinds.sql") },
    Migration { version: "0021_rule_override_rate", sql: include_str!("../migrations/0021_rule_override_rate.sql") },
    Migration { version: "0022_payslip_breakdown", sql: include_str!("../migrations/0022_payslip_breakdown.sql") },
    Migration { version: "0023_month_close", sql: include_str!("../migrations/0023_month_close.sql") },
    Migration { version: "0024_notifications", sql: include_str!("../migrations/0024_notifications.sql") },
    Migration { version: "0025_notification_dismissed", sql: include_str!("../migrations/0025_notification_dismissed.sql") },
    Migration { version: "0026_settings_money", sql: include_str!("../migrations/0026_settings_money.sql") },
    Migration { version: "0027_settings_two_more", sql: include_str!("../migrations/0027_settings_two_more.sql") },
    Migration { version: "0028_roles_deputy_and_hash_floor", sql: include_str!("../migrations/0028_roles_deputy_and_hash_floor.sql") },
    Migration { version: "0029_sessions_single_active", sql: include_str!("../migrations/0029_sessions_single_active.sql") },
    Migration { version: "0030_bootstrap_once", sql: include_str!("../migrations/0030_bootstrap_once.sql") },
    Migration { version: "0031_review2_hardening", sql: include_str!("../migrations/0031_review2_hardening.sql") },
    Migration { version: "0032_audit_values", sql: include_str!("../migrations/0032_audit_values.sql") },
    Migration { version: "0033_session_device_required", sql: include_str!("../migrations/0033_session_device_required.sql") },
    Migration { version: "0034_device_new_login", sql: include_str!("../migrations/0034_device_new_login.sql") },
];

-- بند ٦٦ (حكم المراجع): عدّاد كتابة عام + trigger على كل جدول.
-- verified معناها: مفيش أي كتابة (INSERT/UPDATE/DELETE) حصلت في أي جدول خلال التشغيل كله.
-- العدّاد بيتقرا في بداية التشغيل، والاعتماد بيتكتب في جملة واحدة بتقارن قيمته — مفيش نافذة بين الفحص والكتابة.
CREATE TABLE IF NOT EXISTS write_counter (
  id    INTEGER PRIMARY KEY CHECK (id = 1),
  value INTEGER NOT NULL DEFAULT 0
);
INSERT OR IGNORE INTO write_counter (id, value) VALUES (1, 0);
CREATE TRIGGER IF NOT EXISTS write_counter__migration_0049_kept_insert
AFTER INSERT ON "_migration_0049_kept"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter__migration_0049_kept_update
AFTER UPDATE ON "_migration_0049_kept"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter__migration_0049_kept_delete
AFTER DELETE ON "_migration_0049_kept"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_approval_requests_insert
AFTER INSERT ON "approval_requests"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_approval_requests_update
AFTER UPDATE ON "approval_requests"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_approval_requests_delete
AFTER DELETE ON "approval_requests"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_approvals_insert
AFTER INSERT ON "approvals"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_approvals_update
AFTER UPDATE ON "approvals"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_approvals_delete
AFTER DELETE ON "approvals"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_attendance_insert
AFTER INSERT ON "attendance"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_attendance_update
AFTER UPDATE ON "attendance"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_attendance_delete
AFTER DELETE ON "attendance"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_attendance_rules_insert
AFTER INSERT ON "attendance_rules"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_attendance_rules_update
AFTER UPDATE ON "attendance_rules"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_attendance_rules_delete
AFTER DELETE ON "attendance_rules"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_audit_log_insert
AFTER INSERT ON "audit_log"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_audit_log_update
AFTER UPDATE ON "audit_log"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_audit_log_delete
AFTER DELETE ON "audit_log"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_backup_runs_insert
AFTER INSERT ON "backup_runs"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_backup_runs_update
AFTER UPDATE ON "backup_runs"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_backup_runs_delete
AFTER DELETE ON "backup_runs"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_bonuses_insert
AFTER INSERT ON "bonuses"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_bonuses_update
AFTER UPDATE ON "bonuses"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_bonuses_delete
AFTER DELETE ON "bonuses"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_cron_state_insert
AFTER INSERT ON "cron_state"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_cron_state_update
AFTER UPDATE ON "cron_state"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_cron_state_delete
AFTER DELETE ON "cron_state"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_devices_insert
AFTER INSERT ON "devices"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_devices_update
AFTER UPDATE ON "devices"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_devices_delete
AFTER DELETE ON "devices"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_code_reservations_insert
AFTER INSERT ON "employee_code_reservations"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_code_reservations_update
AFTER UPDATE ON "employee_code_reservations"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_code_reservations_delete
AFTER DELETE ON "employee_code_reservations"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_id_cards_insert
AFTER INSERT ON "employee_id_cards"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_id_cards_update
AFTER UPDATE ON "employee_id_cards"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_id_cards_delete
AFTER DELETE ON "employee_id_cards"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_photos_insert
AFTER INSERT ON "employee_photos"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_photos_update
AFTER UPDATE ON "employee_photos"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_photos_delete
AFTER DELETE ON "employee_photos"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_profile_events_insert
AFTER INSERT ON "employee_profile_events"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_profile_events_update
AFTER UPDATE ON "employee_profile_events"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_profile_events_delete
AFTER DELETE ON "employee_profile_events"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_profile_events_new_insert
AFTER INSERT ON "employee_profile_events_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_profile_events_new_update
AFTER UPDATE ON "employee_profile_events_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_profile_events_new_delete
AFTER DELETE ON "employee_profile_events_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_salaries_insert
AFTER INSERT ON "employee_salaries"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_salaries_update
AFTER UPDATE ON "employee_salaries"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_salaries_delete
AFTER DELETE ON "employee_salaries"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_status_history_insert
AFTER INSERT ON "employee_status_history"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_status_history_update
AFTER UPDATE ON "employee_status_history"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employee_status_history_delete
AFTER DELETE ON "employee_status_history"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employees_insert
AFTER INSERT ON "employees"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employees_update
AFTER UPDATE ON "employees"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employees_delete
AFTER DELETE ON "employees"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employees_new_insert
AFTER INSERT ON "employees_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employees_new_update
AFTER UPDATE ON "employees_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_employees_new_delete
AFTER DELETE ON "employees_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_error_log_insert
AFTER INSERT ON "error_log"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_error_log_update
AFTER UPDATE ON "error_log"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_error_log_delete
AFTER DELETE ON "error_log"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_expenses_insert
AFTER INSERT ON "expenses"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_expenses_update
AFTER UPDATE ON "expenses"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_expenses_delete
AFTER DELETE ON "expenses"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_expenses_new_insert
AFTER INSERT ON "expenses_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_expenses_new_update
AFTER UPDATE ON "expenses_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_expenses_new_delete
AFTER DELETE ON "expenses_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_extra_shifts_insert
AFTER INSERT ON "extra_shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_extra_shifts_update
AFTER UPDATE ON "extra_shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_extra_shifts_delete
AFTER DELETE ON "extra_shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_extra_shifts_new_insert
AFTER INSERT ON "extra_shifts_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_extra_shifts_new_update
AFTER UPDATE ON "extra_shifts_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_extra_shifts_new_delete
AFTER DELETE ON "extra_shifts_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_job_title_flags_insert
AFTER INSERT ON "job_title_flags"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_job_title_flags_update
AFTER UPDATE ON "job_title_flags"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_job_title_flags_delete
AFTER DELETE ON "job_title_flags"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_job_titles_insert
AFTER INSERT ON "job_titles"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_job_titles_update
AFTER UPDATE ON "job_titles"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_job_titles_delete
AFTER DELETE ON "job_titles"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_jobs_insert
AFTER INSERT ON "jobs"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_jobs_update
AFTER UPDATE ON "jobs"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_jobs_delete
AFTER DELETE ON "jobs"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_login_attempts_insert
AFTER INSERT ON "login_attempts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_login_attempts_update
AFTER UPDATE ON "login_attempts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_login_attempts_delete
AFTER DELETE ON "login_attempts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_migration_guards_insert
AFTER INSERT ON "migration_guards"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_migration_guards_update
AFTER UPDATE ON "migration_guards"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_migration_guards_delete
AFTER DELETE ON "migration_guards"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_insert
AFTER INSERT ON "notifications"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_update
AFTER UPDATE ON "notifications"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_delete
AFTER DELETE ON "notifications"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v2_insert
AFTER INSERT ON "notifications_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v2_update
AFTER UPDATE ON "notifications_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v2_delete
AFTER DELETE ON "notifications_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v3_insert
AFTER INSERT ON "notifications_v3"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v3_update
AFTER UPDATE ON "notifications_v3"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v3_delete
AFTER DELETE ON "notifications_v3"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v4_insert
AFTER INSERT ON "notifications_v4"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v4_update
AFTER UPDATE ON "notifications_v4"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_notifications_v4_delete
AFTER DELETE ON "notifications_v4"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_objections_insert
AFTER INSERT ON "objections"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_objections_update
AFTER UPDATE ON "objections"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_objections_delete
AFTER DELETE ON "objections"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_password_resets_insert
AFTER INSERT ON "password_resets"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_password_resets_update
AFTER UPDATE ON "password_resets"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_password_resets_delete
AFTER DELETE ON "password_resets"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payroll_months_insert
AFTER INSERT ON "payroll_months"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payroll_months_update
AFTER UPDATE ON "payroll_months"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payroll_months_delete
AFTER DELETE ON "payroll_months"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payroll_months_new_insert
AFTER INSERT ON "payroll_months_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payroll_months_new_update
AFTER UPDATE ON "payroll_months_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payroll_months_new_delete
AFTER DELETE ON "payroll_months_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslip_lines_insert
AFTER INSERT ON "payslip_lines"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslip_lines_update
AFTER UPDATE ON "payslip_lines"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslip_lines_delete
AFTER DELETE ON "payslip_lines"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslip_lines_new_insert
AFTER INSERT ON "payslip_lines_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslip_lines_new_update
AFTER UPDATE ON "payslip_lines_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslip_lines_new_delete
AFTER DELETE ON "payslip_lines_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslips_insert
AFTER INSERT ON "payslips"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslips_update
AFTER UPDATE ON "payslips"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_payslips_delete
AFTER DELETE ON "payslips"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalties_insert
AFTER INSERT ON "penalties"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalties_update
AFTER UPDATE ON "penalties"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalties_delete
AFTER DELETE ON "penalties"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_insert
AFTER INSERT ON "penalty_catalog"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_update
AFTER UPDATE ON "penalty_catalog"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_delete
AFTER DELETE ON "penalty_catalog"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_history_insert
AFTER INSERT ON "penalty_catalog_history"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_history_update
AFTER UPDATE ON "penalty_catalog_history"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_history_delete
AFTER DELETE ON "penalty_catalog_history"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_v2_insert
AFTER INSERT ON "penalty_catalog_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_v2_update
AFTER UPDATE ON "penalty_catalog_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_penalty_catalog_v2_delete
AFTER DELETE ON "penalty_catalog_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_permissions_insert
AFTER INSERT ON "permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_permissions_update
AFTER UPDATE ON "permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_permissions_delete
AFTER DELETE ON "permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_permits_insert
AFTER INSERT ON "permits"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_permits_update
AFTER UPDATE ON "permits"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_permits_delete
AFTER DELETE ON "permits"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_push_tokens_insert
AFTER INSERT ON "push_tokens"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_push_tokens_update
AFTER UPDATE ON "push_tokens"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_push_tokens_delete
AFTER DELETE ON "push_tokens"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_day_requests_insert
AFTER INSERT ON "rest_day_requests"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_day_requests_update
AFTER UPDATE ON "rest_day_requests"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_day_requests_delete
AFTER DELETE ON "rest_day_requests"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_day_substitutes_insert
AFTER INSERT ON "rest_day_substitutes"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_day_substitutes_update
AFTER UPDATE ON "rest_day_substitutes"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_day_substitutes_delete
AFTER DELETE ON "rest_day_substitutes"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_days_insert
AFTER INSERT ON "rest_days"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_days_update
AFTER UPDATE ON "rest_days"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rest_days_delete
AFTER DELETE ON "rest_days"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_role_permissions_insert
AFTER INSERT ON "role_permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_role_permissions_update
AFTER UPDATE ON "role_permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_role_permissions_delete
AFTER DELETE ON "role_permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_role_permissions_v2_insert
AFTER INSERT ON "role_permissions_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_role_permissions_v2_update
AFTER UPDATE ON "role_permissions_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_role_permissions_v2_delete
AFTER DELETE ON "role_permissions_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_roles_insert
AFTER INSERT ON "roles"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_roles_update
AFTER UPDATE ON "roles"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_roles_delete
AFTER DELETE ON "roles"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_roles_v2_insert
AFTER INSERT ON "roles_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_roles_v2_update
AFTER UPDATE ON "roles_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_roles_v2_delete
AFTER DELETE ON "roles_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_limits_insert
AFTER INSERT ON "rule_limits"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_limits_update
AFTER UPDATE ON "rule_limits"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_limits_delete
AFTER DELETE ON "rule_limits"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_overrides_insert
AFTER INSERT ON "rule_overrides"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_overrides_update
AFTER UPDATE ON "rule_overrides"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_overrides_delete
AFTER DELETE ON "rule_overrides"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_overrides_new_insert
AFTER INSERT ON "rule_overrides_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_overrides_new_update
AFTER UPDATE ON "rule_overrides_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_rule_overrides_new_delete
AFTER DELETE ON "rule_overrides_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_schema_migrations_insert
AFTER INSERT ON "schema_migrations"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_schema_migrations_update
AFTER UPDATE ON "schema_migrations"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_schema_migrations_delete
AFTER DELETE ON "schema_migrations"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_sessions_insert
AFTER INSERT ON "sessions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_sessions_update
AFTER UPDATE ON "sessions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_sessions_delete
AFTER DELETE ON "sessions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_settings_insert
AFTER INSERT ON "settings"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_settings_update
AFTER UPDATE ON "settings"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_settings_delete
AFTER DELETE ON "settings"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_shifts_insert
AFTER INSERT ON "shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_shifts_update
AFTER UPDATE ON "shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_shifts_delete
AFTER DELETE ON "shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_group_members_insert
AFTER INSERT ON "site_group_members"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_group_members_update
AFTER UPDATE ON "site_group_members"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_group_members_delete
AFTER DELETE ON "site_group_members"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_groups_insert
AFTER INSERT ON "site_groups"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_groups_update
AFTER UPDATE ON "site_groups"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_groups_delete
AFTER DELETE ON "site_groups"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_shifts_insert
AFTER INSERT ON "site_shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_shifts_update
AFTER UPDATE ON "site_shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_shifts_delete
AFTER DELETE ON "site_shifts"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_supervisors_insert
AFTER INSERT ON "site_supervisors"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_supervisors_update
AFTER UPDATE ON "site_supervisors"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_site_supervisors_delete
AFTER DELETE ON "site_supervisors"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_sites_insert
AFTER INSERT ON "sites"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_sites_update
AFTER UPDATE ON "sites"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_sites_delete
AFTER DELETE ON "sites"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_system_bootstrap_insert
AFTER INSERT ON "system_bootstrap"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_system_bootstrap_update
AFTER UPDATE ON "system_bootstrap"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_system_bootstrap_delete
AFTER DELETE ON "system_bootstrap"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_user_permissions_insert
AFTER INSERT ON "user_permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_user_permissions_update
AFTER UPDATE ON "user_permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_user_permissions_delete
AFTER DELETE ON "user_permissions"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_insert
AFTER INSERT ON "users"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_update
AFTER UPDATE ON "users"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_delete
AFTER DELETE ON "users"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_new_insert
AFTER INSERT ON "users_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_new_update
AFTER UPDATE ON "users_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_new_delete
AFTER DELETE ON "users_new"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_v2_insert
AFTER INSERT ON "users_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_v2_update
AFTER UPDATE ON "users_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;
CREATE TRIGGER IF NOT EXISTS write_counter_users_v2_delete
AFTER DELETE ON "users_v2"
BEGIN
  UPDATE write_counter SET value = value + 1 WHERE id = 1;
END;

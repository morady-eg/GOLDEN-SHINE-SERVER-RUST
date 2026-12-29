-- 0054_settings_ranges_and_site_switch.sql — الجزء ٤: حدود قيم الإعدادات + قرار البصمة بره الموقع.
--
-- ١) حدود كل إعداد رقمي تبقى في القاعدة (`min_value` / `max_value`) مش أرقام في الكود:
--    الواجهة بتتحقق منها وهي اللي بترفض القيمة الشاذة.
-- ٢) قرار صاحب النظام ٢٩ ديسمبر ٢٠٢٦ (بيغلب قاعدة ٢٣ ديسمبر «مايقدرش يسجل غير في موقعه»):
--    - بصمة في موقع تاني من مواقع الشركة والملف فيه موقع ووردية: **تتسجل** وتتحوّل مراجعة
--      وتتحسب على أقرب وردية، وما تدخلش في أي حساب لحد قرار ops.
--    - بصمة بره **كل** مواقع الشركة: **تترفض** وما تتسجلش، ودي مش مراجعة.
--    فسويتش «ارفض البصمة بره موقع الموظف» بيرجع ٠ (مراجعة)، وسويتش «ارفض البصمة بره كل
--    مواقع الشركة» بيرجع ١ (رفض).

ALTER TABLE settings ADD COLUMN min_value TEXT;
ALTER TABLE settings ADD COLUMN max_value TEXT;

-- ============ حدود القيم الرقمية ============
UPDATE settings SET min_value = '10',   max_value = '1000'  WHERE key = 'attendance.max_accuracy_m';
UPDATE settings SET min_value = '0',    max_value = '720'   WHERE key = 'attendance.nearest_shift_max_minutes';
UPDATE settings SET min_value = '0',    max_value = '120'   WHERE key = 'attendance.nearest_shift_tie_minutes';
UPDATE settings SET min_value = '10',   max_value = '3600'  WHERE key = 'attendance.max_reading_age_seconds';
UPDATE settings SET min_value = '60',   max_value = '1440'  WHERE key = 'attendance.auto_checkout_after_minutes';
UPDATE settings SET min_value = '1',    max_value = '5'     WHERE key = 'attendance.max_points_per_site';
UPDATE settings SET min_value = '0',    max_value = '5000'  WHERE key = 'attendance.max_points_distance_m';
UPDATE settings SET min_value = '1',    max_value = '10'    WHERE key = 'attendance.max_shifts_per_site';

UPDATE settings SET min_value = '50',   max_value = '1000'  WHERE key = 'sites.default_radius_m';
UPDATE settings SET min_value = '10',   max_value = '500'   WHERE key = 'sites.min_radius_m';
UPDATE settings SET min_value = '50',   max_value = '10000' WHERE key = 'sites.max_radius_m';

UPDATE settings SET min_value = '30',   max_value = '1440'  WHERE key = 'shifts.min_duration_min';
UPDATE settings SET min_value = '60',   max_value = '1440'  WHERE key = 'shifts.max_duration_min';
UPDATE settings SET min_value = '60',   max_value = '1440'  WHERE key = 'shifts.default_duration_min';

UPDATE settings SET min_value = '0',    max_value = '7'     WHERE key = 'leave.weekly_limit';
UPDATE settings SET min_value = '0',    max_value = '31'    WHERE key = 'leave.monthly_limit';
UPDATE settings SET min_value = '0',    max_value = '6'     WHERE key = 'leave.week_start_day';
UPDATE settings SET min_value = '0',    max_value = '8'     WHERE key = 'leave.request_window_weeks';

UPDATE settings SET min_value = '28',   max_value = '31'    WHERE key = 'payroll.month_days';
UPDATE settings SET min_value = '1',    max_value = '31'    WHERE key = 'payroll.paid_days_cap';
UPDATE settings SET min_value = '0',    max_value = '100000000' WHERE key = 'payroll.net_floor_piasters';
UPDATE settings SET min_value = '0',    max_value = '100'   WHERE key = 'money.expense_cap_percent';

UPDATE settings SET min_value = '0',    max_value = '20'    WHERE key = 'expenses.daily_limit';
UPDATE settings SET min_value = '0',    max_value = '120'   WHERE key = 'expenses.edit_window_minutes';
UPDATE settings SET min_value = '0',    max_value = '168'   WHERE key = 'expenses.auto_confirm_hours';
UPDATE settings SET min_value = '1',    max_value = '20'    WHERE key = 'penalties.max_same_type_per_day';

UPDATE settings SET min_value = '1',    max_value = '10'    WHERE key = 'jobs.max_attempts';
UPDATE settings SET min_value = '0',    max_value = '240'   WHERE key = 'jobs.checkin_grace_minutes';
UPDATE settings SET min_value = '0',    max_value = '168'   WHERE key = 'jobs.receipt_reminder_hours';
UPDATE settings SET min_value = '0',    max_value = '10080' WHERE key = 'notifications.hide_after_read_minutes';
UPDATE settings SET min_value = '0',    max_value = '720'   WHERE key = 'apps.mandatory_update_hours';

UPDATE settings SET min_value = '1',    max_value = '50'    WHERE key = 'security.max_failed_attempts_account';
UPDATE settings SET min_value = '1',    max_value = '1000'  WHERE key = 'security.max_failed_attempts_ip';
UPDATE settings SET min_value = '1',    max_value = '50'    WHERE key = 'security.reset_codes_per_window';
UPDATE settings SET min_value = '1',    max_value = '100'   WHERE key = 'security.session_max_years';
UPDATE settings SET min_value = '8',    max_value = '128'   WHERE key = 'security.password_min_length';

-- ============ قرار البصمة بره الموقع (٢٩ ديسمبر ٢٠٢٦) ============
UPDATE settings
   SET value = '0',
       label_ar = 'ارفض البصمة بره موقع الموظف (٠ = تتسجل وتتحوّل مراجعة)'
 WHERE key = 'attendance.reject_out_of_site';

INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by, min_value, max_value) VALUES
  ('attendance.reject_outside_company', '1', 'bool', 'attendance',
   'ارفض البصمة بره كل مواقع الشركة (مش بتتسجل خالص)', 'ops', NULL, NULL);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0054', 'settings-ranges-site-switch', 'migration');

-- 0069_settings_defaults.sql — الجزء ٩: القيمة الافتراضية لكل إعداد وقاعدة وقت.
--
-- مسار «إعادة التعيين للافتراضي» محتاج يعرف الافتراضي من **القاعدة** مش من الكود
-- (قاعدة الكتالوج ٧: مفيش قيمة افتراضية مخبّية في الكود). العمودين دول بيسجّلوا
-- القيمة الافتراضية المسجّلة في `docs/settings-catalogue.md` وقت إنشاء الصف،
-- ومستقلين عن القيمة الحالية: تعديل مدير التشغيل مابيغيّرش الافتراضي.
--
-- `default_value` فاضي = افتراضي غير مسجّل، ومسار الإعادة بيرجّع ٥٠٠ بدل ما يخترع رقم.

ALTER TABLE settings ADD COLUMN default_value TEXT;

UPDATE settings SET default_value = CASE key
  WHEN 'alerts.contract_expiry_days' THEN '[30,20,10]'
  WHEN 'alerts.id_expiry_days' THEN '[30,20,10]'
  WHEN 'apps.mandatory_update_hours' THEN '48'
  WHEN 'attendance.auto_checkout_after_minutes' THEN '420'
  WHEN 'attendance.max_accuracy_m' THEN '100'
  WHEN 'attendance.max_points_distance_m' THEN '500'
  WHEN 'attendance.max_points_per_site' THEN '2'
  WHEN 'attendance.max_reading_age_seconds' THEN '120'
  WHEN 'attendance.max_shifts_per_site' THEN '2'
  WHEN 'attendance.nearest_shift_max_minutes' THEN '180'
  WHEN 'attendance.nearest_shift_tie_minutes' THEN '0'
  WHEN 'attendance.reject_out_of_site' THEN '0'
  WHEN 'attendance.reject_outside_company' THEN '1'
  WHEN 'attendance.review_on_offline' THEN '1'
  WHEN 'attendance.review_when_site_has_no_shifts' THEN '1'
  WHEN 'expenses.auto_confirm_hours' THEN '30'
  WHEN 'expenses.daily_limit' THEN '1'
  WHEN 'expenses.edit_window_minutes' THEN '5'
  WHEN 'extra_shift.default_price_piasters' THEN '15000'
  WHEN 'jobs.checkin_grace_minutes' THEN '15'
  WHEN 'jobs.max_attempts' THEN '3'
  WHEN 'jobs.receipt_reminder_hours' THEN '30'
  WHEN 'jobs.run_interval_minutes' THEN '5'
  WHEN 'leave.block_after_left' THEN '1'
  WHEN 'leave.block_when_suspended' THEN '1'
  WHEN 'leave.default_day_of_week' THEN 'null'
  WHEN 'leave.monthly_limit' THEN '4'
  WHEN 'leave.paid' THEN '1'
  WHEN 'leave.request_window_weeks' THEN '0'
  WHEN 'leave.require_request_when_fixed' THEN '0'
  WHEN 'leave.substitute_on_attendance' THEN '1'
  WHEN 'leave.week_start_day' THEN '6'
  WHEN 'leave.weekly_limit' THEN '1'
  WHEN 'money.expense_cap_percent' THEN '100'
  WHEN 'notifications.hide_after_read_minutes' THEN '0'
  WHEN 'payroll.deduction_order' THEN 'penalties,expenses,late'
  WHEN 'payroll.month_days' THEN '30'
  WHEN 'payroll.net_floor_piasters' THEN '50000'
  WHEN 'payroll.paid_days_cap' THEN '30'
  WHEN 'payroll.rest_cap_per_month' THEN '4'
  WHEN 'penalties.max_same_type_per_day' THEN '1'
  WHEN 'security.max_failed_attempts_account' THEN '3'
  WHEN 'security.max_failed_attempts_ip' THEN '20'
  WHEN 'security.password_iterations' THEN '100000'
  WHEN 'security.password_min_length' THEN '12'
  WHEN 'security.reset_codes_per_window' THEN '3'
  WHEN 'security.session_max_years' THEN '10'
  WHEN 'shifts.default_duration_min' THEN '480'
  WHEN 'shifts.max_duration_min' THEN '1440'
  WHEN 'shifts.min_duration_min' THEN '60'
  WHEN 'sites.default_radius_m' THEN '150'
  WHEN 'sites.max_radius_m' THEN '1000'
  WHEN 'sites.min_radius_m' THEN '50'
  ELSE NULL END;

ALTER TABLE rule_limits ADD COLUMN default_value INTEGER;

UPDATE rule_limits SET default_value = CASE field
  WHEN 'grace_minutes' THEN 15
  WHEN 'window_open_minutes' THEN 15
  WHEN 'window_close_minutes' THEN 180
  WHEN 'late_deduction_enabled' THEN 0
  WHEN 'rest_days_per_month' THEN 4
  WHEN 'late_minute_rate_piasters' THEN 0
  ELSE NULL END;


-- إعدادات ملغية: الصف بيفضل موجود للتوافق، بس مابيتحكمش في أي حاجة.
-- `money.expense_cap_percent` (قرار محمد، ٣١ ديسمبر ٢٠٢٦): القاعدة الفعلية سقف بالأرضية
-- في `src/parts/05_money/cap.rs` (`payroll.net_floor_piasters`)، والنسبة قاعدة قديمة اتشالت.
ALTER TABLE settings ADD COLUMN deprecated INTEGER NOT NULL DEFAULT 0;

-- `security.password_iterations` إعداد ميت (جولة مراجعة ١، ٣١ ديسمبر ٢٠٢٦): مسار التشفير في
-- `src/parts/01_security/hash.rs` بيستخدم ثابت `ITERATIONS = 5_000` ومش بيقرا الإعداد خالص.
-- الصف بيفضل للتوافق، والقيمة بتعكس الثابت للتوثيق بس، ومعلّم ملغي (مابيتعدلش ومابيتعادش تعيينه).
-- توصيل الإعداد بالتنفيذ = تغيير في مسار كلمات السر، وده بند منفصل بقرار محمد.
UPDATE settings SET value = '5000', default_value = '5000', deprecated = 1
 WHERE key = 'security.password_iterations';

UPDATE settings SET deprecated = 1 WHERE key = 'money.expense_cap_percent';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0069', 'settings_defaults', 'migration');

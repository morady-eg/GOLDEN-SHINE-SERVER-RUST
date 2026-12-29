-- 0053_settings_and_rest_days.sql — الجزء ٤: الإعدادات القابلة للتعديل + الراحة الأسبوعية.
--
-- قاعدة صاحب النظام (٢٩ ديسمبر ٢٠٢٦، عن طريق مدير التشغيل): «القيم اللي بتتعدل من الأدمن
-- من غير نشر نسخة» — مفيش رقم أو قاعدة مكتوبة جوّه الكود، وكل قيمة قابلة للتغيير تتخزن في
-- القاعدة وتشتغل على طول. الكتالوج الكامل في `docs/settings-catalogue.md`.
--
-- القيم هنا **نفس قيم المواصفة** وقت كتابة الترحيل، فمفيش أي تغيير في السلوك لحد ما مدير
-- التشغيل يعدّلها من الأدمن. القواعد اللي ليها استثناء لكل موقع أو مجموعة (السماحية، نافذة
-- البصمة، سويتش الخصم وشرائحه، الراحة في الشهر) مكانها `attendance_rules` من `0012`، وبتتقرا
-- وتتعدل من نفس واجهة الإعدادات — قيمة واحدة، مكان واحد.

-- ============ إعدادات الحضور والتصنيف ============
INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by) VALUES
  ('attendance.max_accuracy_m',              '100', 'int',  'attendance', 'أقصى دقة GPS مقبولة في البصمة (متر)',                 'ops'),
  ('attendance.review_on_offline',           '1',   'bool', 'attendance', 'البصمة الأوفلاين تروح مراجعة',                          'ops'),
  ('attendance.nearest_shift_max_minutes',   '180', 'int',  'attendance', 'أقصى بُعد عن أي وردية قبل ما تتحوّل مراجعة (دقيقة)',   'ops'),
  ('attendance.nearest_shift_tie_minutes',   '0',   'int',  'attendance', 'فرق الدقايق اللي يعتبر تعادل بين ورديتين (مراجعة)',    'ops'),
  ('attendance.review_when_site_has_no_shifts','1', 'bool', 'attendance', 'الموقع اللي مفيش فيه ورديات: البصمة تروح مراجعة',      'ops'),
  ('attendance.reject_out_of_site',          '1',   'bool', 'attendance', 'رفض البصمة بره موقع الموظف (بدل ما تروح مراجعة)',      'ops'),
  ('attendance.max_points_per_site',         '2',   'int',  'sites',      'أقصى عدد نقاط على الخريطة للموقع',                     'ops'),
  ('attendance.max_points_distance_m',       '500', 'int',  'sites',      'أقصى مسافة بين نقطتي الموقع (متر)',                    'ops'),
  ('attendance.max_shifts_per_site',         '2',   'int',  'sites',      'أقصى عدد ورديات للموقع (الأولى أساسية)',               'ops'),
  ('attendance.auto_checkout_after_minutes', '420', 'int',  'attendance', 'تسجيل خروج تلقائي بعد كام دقيقة من بداية الوردية',     'ops'),
  ('sites.default_radius_m',                 '150', 'int',  'sites',      'نطاق الموقع الافتراضي (متر)',                          'ops'),
  ('sites.min_radius_m',                     '50',  'int',  'sites',      'أقل نطاق مسموح للموقع (متر)',                          'ops'),
  ('sites.max_radius_m',                     '1000','int',  'sites',      'أكبر نطاق مسموح للموقع (متر)',                         'ops'),
  ('shifts.min_duration_min',                '60',  'int',  'shifts',     'أقل مدة وردية (دقيقة)',                                'ops'),
  ('shifts.max_duration_min',                '1440','int',  'shifts',     'أكبر مدة وردية (دقيقة)',                               'ops'),
  ('shifts.default_duration_min',            '480', 'int',  'shifts',     'مدة الوردية الافتراضية (دقيقة)',                       'ops');

-- ============ إعدادات الراحة الأسبوعية ============
INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by) VALUES
  ('leave.weekly_limit',            '1',    'int',  'leaves', 'أقصى عدد أيام راحة في الأسبوع',                    'ops'),
  ('leave.monthly_limit',           '4',    'int',  'leaves', 'أقصى عدد أيام راحة في الشهر',                      'ops'),
  ('leave.week_start_day',          '6',    'int',  'leaves', 'أول يوم في الأسبوع (٠=الأحد … ٦=السبت)',           'ops'),
  ('leave.paid',                    '1',    'bool', 'leaves', 'الراحة الأسبوعية مدفوعة',                          'ops'),
  ('leave.default_day_of_week',     'null', 'json', 'leaves', 'يوم الراحة الافتراضي (null = مفيش)',               'ops'),
  ('leave.request_window_weeks',    '0',    'int',  'leaves', 'الطلب مسموح لكام أسبوع جاي (٠ = الأسبوع الحالي)',  'ops'),
  ('leave.substitute_on_attendance','1',    'bool', 'leaves', 'البصمة في يوم راحة معتمد تستحق يوم بديل مدفوع',    'ops'),
  ('leave.block_after_left',        '1',    'bool', 'leaves', 'ممنوع راحة مدفوعة بعد ترك العمل',                  'ops'),
  ('leave.block_when_suspended',    '1',    'bool', 'leaves', 'ممنوع راحة مدفوعة أثناء الإيقاف',                  'ops'),
  ('leave.require_request_when_fixed','0',  'bool', 'leaves', 'موظف له يوم ثابت في الملف يعمل طلب (٠ = مفيش طلب)','ops');

-- ============ إعدادات المرتب والمصاريف والجزاءات ============
INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by) VALUES
  ('payroll.net_floor_piasters',        '50000', 'int',  'payroll',  'أرضية الصافي (قروش) — الخصم ما ينزلش تحتها',   'ops'),
  ('expenses.daily_limit',              '1',     'int',  'expenses', 'أقصى عدد طلبات مصاريف في اليوم',               'ops'),
  ('expenses.edit_window_minutes',      '3',     'int',  'expenses', 'مدة تعديل أو إلغاء طلب المصاريف (دقيقة)',       'ops'),
  ('expenses.auto_confirm_hours',       '30',    'int',  'expenses', 'ساعات قبل تأكيد الاستلام تلقائيًا (ملغى بـ0004)','ops'),
  ('penalties.max_same_type_per_day',   '1',     'int',  'penalties','أقصى تكرار لنفس نوع الجزاء في اليوم للموظف',   'ops');

-- ============ التنبيهات والمهام والإشعارات ============
INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by) VALUES
  ('alerts.contract_expiry_days',       '[30,20,10]', 'json', 'alerts',        'أيام التنبيه قبل انتهاء عقد الموقع',        'ops'),
  ('alerts.id_expiry_days',             '[30,20,10]', 'json', 'alerts',        'أيام التنبيه قبل انتهاء بطاقة الموظف',      'ops'),
  ('jobs.max_attempts',                 '3',          'int',  'jobs',          'أقصى محاولات للمهمة قبل ما تبقى dead',      'ops'),
  ('notifications.hide_after_read_minutes','0',       'int',  'notifications', 'دقايق بعد قراءة الإشعار قبل ما يختفي (٠ = فورًا)','ops'),
  ('apps.mandatory_update_hours',       '48',         'int',  'apps',          'ساعات قبل ما التحديث يبقى إجباري',          'ops');

-- ============ الأمان ============
INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by) VALUES
  ('security.max_failed_attempts_account','3',  'int', 'security', 'أقصى محاولات دخول فاشلة للحساب',            'ops'),
  ('security.max_failed_attempts_ip',    '20',  'int', 'security', 'أقصى محاولات دخول فاشلة من نفس IP',         'ops'),
  ('security.reset_codes_per_window',    '3',   'int', 'security', 'أقصى أكواد إعادة تعيين في النافذة',         'ops'),
  ('security.session_max_years',         '10',  'int', 'security', 'أقصى عمر للجلسة (سنة) — حد تقني مش مدة أمان','ops');

-- ============ مفتاح اعتماد الراحة ============
-- المواصفة (roles.md، ١٩ ديسمبر): المشرف العام يعتمد طلبات راحة موظفينه، واعتماد ops نهائي،
-- وحامل `final.weekly_leave` بيتجاوز. المفتاح ده هو الموافقة الأولى؛ مكانه في الكتالوج تنفيذ
-- لقاعدة مكتوبة، مش قرار جديد.
INSERT OR IGNORE INTO permissions(key, section, label_ar, is_sensitive)
VALUES ('leaves.approve', 'leaves', 'يعتمد طلب راحة أسبوعية (موافقة أولى)', 0);

INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-ops', 'leaves.approve'),
  ('role-gs',  'leaves.approve');

-- ============ أيام الراحة المعتمدة ============
-- اليوم المعتمد بيتحفظ بتاريخه (مش بمعادلة في الكود)، عشان التقويم والمرتب يقرأوا حقيقة واحدة.
CREATE TABLE IF NOT EXISTS rest_days (
  id                   TEXT PRIMARY KEY,
  employee_id          TEXT NOT NULL REFERENCES employees(id) ON DELETE CASCADE,
  work_date            TEXT NOT NULL CHECK (length(work_date) = 10 AND date(work_date) IS work_date),
  status               TEXT NOT NULL DEFAULT 'approved'
                         CHECK (status IN ('approved','cancelled','attended')),
  source               TEXT NOT NULL DEFAULT 'request'
                         CHECK (source IN ('request','fixed','supervisor','ops')),
  rest_day_request_id  TEXT,
  created_by_user_id   TEXT REFERENCES users(id),
  approved_by_user_id  TEXT REFERENCES users(id),
  approved_at          TEXT,
  cancelled_by_user_id TEXT REFERENCES users(id),
  cancelled_at         TEXT,
  cancel_reason        TEXT,
  created_at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, work_date)
);
CREATE INDEX IF NOT EXISTS idx_rest_days_employee ON rest_days(employee_id, work_date);
CREATE INDEX IF NOT EXISTS idx_rest_days_status ON rest_days(status, work_date);

-- اليوم البديل: رصيد مربوط بيوم الراحة اللي الموظف حضر فيه (قاعدة ٢٠ و٢٣ ديسمبر).
-- استهلاكه في حساب المرتب (الجزء ٦).
CREATE TABLE IF NOT EXISTS rest_day_substitutes (
  id           TEXT PRIMARY KEY,
  employee_id  TEXT NOT NULL REFERENCES employees(id) ON DELETE CASCADE,
  rest_day_id  TEXT NOT NULL REFERENCES rest_days(id) ON DELETE CASCADE,
  work_date    TEXT NOT NULL CHECK (length(work_date) = 10 AND date(work_date) IS work_date),
  month        TEXT NOT NULL CHECK (length(month) = 7),
  status       TEXT NOT NULL DEFAULT 'available'
                 CHECK (status IN ('available','used','cancelled')),
  used_at      TEXT,
  created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (rest_day_id)
);
CREATE INDEX IF NOT EXISTS idx_rest_substitutes_employee ON rest_day_substitutes(employee_id, month, status);

-- ============ مصدر البصمة ============
-- gps = الموظف بصم من موبايله، offline = بصمة أوفلاين بوقت الموبايل، manual = إدخال يدوي،
-- supervisor = مشرف سجلها. المصدر بيحدد هل البصمة تروح مراجعة (قاعدة ٢٠ ديسمبر).
ALTER TABLE attendance ADD COLUMN source TEXT NOT NULL DEFAULT 'gps'
  CHECK (source IN ('gps','offline','manual','supervisor'));

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0053', 'settings-and-rest-days', 'migration');

-- 0026_settings_money.sql — الأرقام اللي بتحرك فلوس تبقى إعدادات (الجزء ٩).
--
-- كل رقم كان ثابت في الكود بيتحول لصف في `settings` بنفس قيمته الحالية،
-- فمفيش أي تغيير في الحساب لحد ما مدير التشغيل يعدله من الأدمن.

INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by) VALUES
  ('payroll.month_days',            '30',  'int', 'payroll',  'أيام الشهر اللي الحساب بيتقسم عليها',            'ops'),
  ('payroll.paid_days_cap',         '30',  'int', 'payroll',  'أقصى أيام مدفوعة في الشهر',                       'ops'),
  ('money.expense_cap_percent',     '100', 'int', 'money',    'سقف المصاريف كنسبة من الأساسي (٪)',               'ops'),
  ('jobs.receipt_reminder_hours',   '30',  'int', 'jobs',     'ساعات بعد الاعتماد قبل تذكير استلام المصاريف',    'ops'),
  ('security.session_ttl_hours',    '12',  'int', 'security', 'مدة الجلسة بالساعات',                             'ops'),
  ('security.password_min_length',  '12',  'int', 'security', 'أقل طول لكلمة المرور',                            'ops');
-- ملاحظة: الصفين الأخيرين بيتقروا من `src/lib/security.ts` و`src/lib/password.ts`
-- عبر `settingInt`، مش ثوابت.

-- صلاحية تعديل الإعدادات
INSERT OR IGNORE INTO permissions(key, section, label_ar, is_sensitive)
VALUES ('settings.edit', 'settings', 'يعدل أرقام وإعدادات السيرفر', 1);

INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-ops', 'settings.edit'),
  ('role-gm',  'settings.edit');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0026', 'settings-money', 'migration');

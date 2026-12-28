-- 0027_settings_two_more.sql — رقمين كانوا ثابتين في الكود + تضييق صلاحية الإعدادات.
--
-- ١) عمر القراءة المقبول في البصمة (كان ١٢٠ ثانية ثابت في attendance.ts).
-- ٢) سماح تذكير البصم بعد بداية الوردية (كان ١٥ دقيقة ثابت في jobs.ts).
-- ٣) تعديل أرقام السيرفر لمدير التشغيل بس — المدير العام بيقرا ويعتمد الشهر، مش بيعدّل أرقامه.

INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by) VALUES
  ('attendance.max_reading_age_seconds', '120', 'int', 'attendance', 'أقصى عمر لقراءة البصمة (ثانية)', 'ops'),
  ('jobs.checkin_grace_minutes',         '15',  'int', 'jobs',       'سماح تذكير البصم بعد بداية الوردية (دقيقة)', 'ops');

DELETE FROM role_permissions WHERE role_id = 'role-gm' AND permission_key = 'settings.edit';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0027', 'settings-two-more', 'migration');

-- 0065_part8_notifications.sql — الجزء ٨ (الإشعارات والمهام المجدولة).
--
-- ١) فترة تشغيل المهام المجدولة تبقى إعداد في القاعدة (مش ثابت في الكود ولا في wrangler).
-- ٢) فهرس استحقاق المهام: الـcron بيسأل كل شوية «إيه المستحق النهاردة» لكل نوع.
-- مفيش أي تغيير في `notifications` أو `push_tokens`: الأنواع الستة موجودة من 0024 و0034،
-- وقرار ٣٠ ديسمبر بيلغي `expense_autoconfirm` خلاص، فمفيش نوع جديد يتضاف.

INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by, min_value, max_value) VALUES
  ('jobs.run_interval_minutes', '5', 'int', 'jobs',
   'كل كام دقيقة المهام المجدولة تتشغّل', 'ops', '1', '60');

CREATE INDEX IF NOT EXISTS idx_jobs_kind_due ON jobs(kind, status, run_after);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0065', 'part8-notifications', 'migration');

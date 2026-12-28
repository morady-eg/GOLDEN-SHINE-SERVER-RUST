-- 0019_late_deduction_rate.sql — إعدادات خصم التأخير في قواعد الوقت.
--
-- قرار صاحب النظام (٢٨ ديسمبر ٢٠٢٦): مفيش رقم ثابت — مدير التشغيل هو اللي يحدد
-- معدل الدقيقة أو شرائح من الأدمن، والمفتاح مقفول افتراضيًا، ومن غير معدل = صفر خصم.

ALTER TABLE attendance_rules ADD COLUMN late_minute_rate_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE attendance_rules ADD COLUMN late_deduction_tiers_json TEXT;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0019', 'late-deduction-rate', 'migration');

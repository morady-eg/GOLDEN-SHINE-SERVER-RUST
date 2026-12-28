-- 0014_review_provisional.sql — اعتماد المشرف العام مبدئي لحد اعتماد مدير التشغيل.
--
-- قاعدة صاحب النظام (٢٨ ديسمبر ٢٠٢٦): اعتماد المشرف العام معلّق لحد ما مدير التشغيل يعتمده،
-- إلا لو المشرف عنده مفتاح final.attendance_review. العمود ده بيسجل الحالة.

ALTER TABLE attendance ADD COLUMN provisional INTEGER NOT NULL DEFAULT 0;
ALTER TABLE permits ADD COLUMN provisional INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rest_day_requests ADD COLUMN provisional INTEGER NOT NULL DEFAULT 0;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0014', 'review-provisional', 'migration');

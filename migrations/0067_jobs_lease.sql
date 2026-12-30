-- 0067_jobs_lease.sql — الجزء ٨ (جولة المراجعة ٢).
--
-- ١) `cron_state` لازم يبقى فيه صف من الأول: الحجز على صف مش موجود بيرجع صفر، فالدورة المجدولة
--    على قاعدة جديدة كانت بتخرج فورًا للأبد. الصف بيتزرع هنا، و`claim_slot` كمان بيعمل
--    `INSERT OR IGNORE` قبله (دفاع مزدوج).
-- ٢) `jobs.lease`: مفتاح قفل المهمة. الحجز بيدّي قفل جديد، و`finish_ok`/`finish_err` بيكتبوا
--    بشرط إن القفل لسه بتاعهم — العامل القديم اللي رجع بعد إعادة الحجز ما يقدرش يغيّر حالة مهمة
--    بقى مالكها عامل تاني.
-- ٣) `notifications.sending_until`: قفل إرسال مؤقت عشان إعادة دفع `queued` تبقى بحجز ذري
--    (طلبين متزامنين ما يبعتوش نفس الإشعار مرتين).

INSERT OR IGNORE INTO cron_state (name, last_run_at) VALUES ('jobs', '1970-01-01T00:00:00.000Z');

ALTER TABLE jobs ADD COLUMN lease TEXT;

ALTER TABLE notifications ADD COLUMN sending_until TEXT;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0067', 'jobs-lease', 'migration');

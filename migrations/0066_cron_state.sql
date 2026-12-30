-- 0066_cron_state.sql — الجزء ٨ (جولة المراجعة ١).
--
-- `jobs.run_interval_minutes` كان بيتقرا ويتحقق من حدوده ومش مؤثر على التكرار. عشان الإعداد
-- يبقى له أثر حقيقي، محتاجين نعرف آخر مرة الـcron اشتغل فعلًا: صف واحد في الجدول ده، والحجز
-- عليه ذري (UPDATE … RETURNING) عشان دورتين متزامنتين ما يشتغلوش الاتنين.

CREATE TABLE IF NOT EXISTS cron_state (
  name         TEXT PRIMARY KEY,
  last_run_at  TEXT NOT NULL
);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0066', 'cron-state', 'migration');

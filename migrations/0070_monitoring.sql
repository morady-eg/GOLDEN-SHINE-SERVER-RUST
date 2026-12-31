-- 0070_monitoring.sql — الجزء ١٠: تشغيل النسخ الاحتياطي.
--
-- `error_log` موجود من `0001`، والجزء ١٠ بيبدأ يكتب فيه كل خطأ ٥٠٠ ويقراه في تقرير.
-- `backup_runs` سجل كل تصدير: مين اتعمل، فين، كام بايت، عدد صفوف كل جدول، وامتى اتأكد
-- وامتى اتعمل عليه تدريب استعادة.

CREATE TABLE IF NOT EXISTS backup_runs (
  id                TEXT PRIMARY KEY,
  at                TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  env               TEXT NOT NULL,
  file_key          TEXT,
  bytes             INTEGER NOT NULL DEFAULT 0,
  row_counts_json   TEXT,
  verified_at       TEXT,
  restore_tested_at TEXT,
  status            TEXT NOT NULL DEFAULT 'pending'
                      CHECK (status IN ('pending','done','failed','verified')),
  note              TEXT,
  -- الحجز الذري: صف `pending` قبل أي تصدير، وقفل بوقت انتهاء (زي `jobs.locked_until`).
  lease             TEXT,
  locked_until      TEXT,
  -- التشغيل بالإجبار ليه مسار مستقل، فمابيتعارضش مع نسخة اليوم.
  forced            INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_backup_runs_at ON backup_runs(at);

-- تشغيل يومي واحد بس (غير مُجبر) لكل بيئة. الصفوف المفروضة بره القيد.
CREATE UNIQUE INDEX IF NOT EXISTS idx_backup_runs_daily
  ON backup_runs(env, substr(at, 1, 10))
  WHERE forced = 0 AND status IN ('pending','done','verified');
CREATE INDEX IF NOT EXISTS idx_error_log_env_at ON error_log(environment, at);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0070', 'monitoring', 'migration');

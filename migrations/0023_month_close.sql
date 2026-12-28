-- 0023_month_close.sql — قفل الشهر واعتماده وأرشفته (الجزء ٧).
--
-- ليه: الشهر بيمر بـ(مفتوح → مقفول مستني الاعتماد → معتمد)، والقفل بيجمّد الأرقام
-- ويسجل مين قفل وامتى، والاعتماد بيسجل مين اعتمد، وإعادة الفتح بتحتاج سبب.
-- SQLite مابيسمحش بتعديل CHECK، فبنعيد بناء الجدول مع نقل البيانات.

CREATE TABLE payroll_months_new (
  month        TEXT PRIMARY KEY,                 -- YYYY-MM
  status       TEXT NOT NULL DEFAULT 'open'
                 CHECK (status IN ('open','locked','awaiting_approval','approved')),
  locked_at    TEXT,
  locked_by_user_id TEXT REFERENCES users(id),
  unlocked_at  TEXT,
  unlocked_by_user_id TEXT REFERENCES users(id),
  closed_at    TEXT,
  closed_by_user_id TEXT REFERENCES users(id),
  approved_at  TEXT,
  approved_by_user_id TEXT REFERENCES users(id),
  approval_note TEXT,
  snapshot_at  TEXT,
  totals_json  TEXT,
  reopen_reason TEXT,
  created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT INTO payroll_months_new(month, status, locked_at, locked_by_user_id, unlocked_at, unlocked_by_user_id, created_at)
SELECT month,
       CASE WHEN status = 'locked' THEN 'awaiting_approval' ELSE status END,
       locked_at, locked_by_user_id, unlocked_at, unlocked_by_user_id, created_at
  FROM payroll_months;

DROP TABLE payroll_months;

ALTER TABLE payroll_months_new RENAME TO payroll_months;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0023', 'month-close', 'migration');

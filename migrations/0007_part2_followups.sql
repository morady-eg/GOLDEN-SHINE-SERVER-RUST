-- 0007_part2_followups.sql — قرارات مدير التشغيل على أسئلة الجزء ٢ (٢٨ ديسمبر).
--
-- ١) كود الموظف ما يتعادش استخدامه بعد الحذف: جدول حجز ما بيتمسحش.
-- ٢) مين ينفع يكون مشرف: جدول علامات على الوظيفة (بدل عمود يتضاف بـALTER،
--    لأن ALTER TABLE ADD COLUMN مش آمن لإعادة التطبيق).
--
-- الملف ده آمن لإعادة التطبيق: كله CREATE IF NOT EXISTS / INSERT OR IGNORE.

CREATE TABLE IF NOT EXISTS employee_code_reservations (
  code        TEXT PRIMARY KEY CHECK (length(code) = 4 AND code NOT GLOB '*[^0-9]*'),
  employee_id TEXT,
  reserved_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT OR IGNORE INTO employee_code_reservations(code, employee_id)
SELECT code, id FROM employees;

CREATE TABLE IF NOT EXISTS job_title_flags (
  job_id        TEXT PRIMARY KEY REFERENCES job_titles(id),
  can_supervise INTEGER NOT NULL DEFAULT 0 CHECK (can_supervise IN (0,1))
);

INSERT OR IGNORE INTO job_title_flags(job_id, can_supervise) VALUES ('job-gs', 1);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0007', 'part2-followups', 'migration');

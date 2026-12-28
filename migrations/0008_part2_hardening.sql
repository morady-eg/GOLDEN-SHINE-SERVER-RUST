-- 0008_part2_hardening.sql — من المراجعة المستقلة للجزء ٢ (٢٨ ديسمبر).
--
-- ١) نطاق المشرف العام بالمواقع: جدول ربط موقع ← مشرف (جدول بدل عمود، عشان إعادة التطبيق آمنة).
-- ٢) قيود أقوى على القاعدة: وقت وردية حقيقي، تواريخ بصيغة صحيحة، تاريخ تعيين مش نص حر.
--
-- كله CREATE IF NOT EXISTS / DROP TRIGGER IF EXISTS / INSERT OR IGNORE.

-- ============ نطاق المشرف العام ============
-- كل موقع له مشرف واحد، والمشرف ممكن يكون له أكتر من موقع، ومدير التشغيل هو اللي بيربط.
CREATE TABLE IF NOT EXISTS site_supervisors (
  site_id     TEXT PRIMARY KEY REFERENCES sites(id),
  employee_id TEXT NOT NULL REFERENCES employees(id),
  assigned_by_user_id TEXT REFERENCES users(id),
  assigned_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_site_supervisors_employee ON site_supervisors(employee_id);

-- ============ علامة «مين ينفع مشرف» ============
-- 0007 بينشئها كمان؛ التكرار هنا مقصود عشان أي قاعدة اتطبق عليها النسخة القديمة من 0007
-- (اللي كانت بتضيف عمود بدل الجدول) تاخد الجدول برضه. كله IF NOT EXISTS.
CREATE TABLE IF NOT EXISTS job_title_flags (
  job_id        TEXT PRIMARY KEY REFERENCES job_titles(id),
  can_supervise INTEGER NOT NULL DEFAULT 0 CHECK (can_supervise IN (0,1))
);
INSERT OR IGNORE INTO job_title_flags(job_id, can_supervise) VALUES ('job-gs', 1);

-- ============ قيود الوقت والتواريخ ============
-- CHECK في SQLite ما بيتضافش لجدول موجود، فالحماية بـtriggers.

-- وقت الوردية: 00:00 لحد 23:59 بس (GLOB القديم كان بيقبل 29:59).
DROP TRIGGER IF EXISTS trg_shifts_time_insert;
CREATE TRIGGER trg_shifts_time_insert
BEFORE INSERT ON shifts
WHEN NEW.start_time NOT GLOB '[0-1][0-9]:[0-5][0-9]' AND NEW.start_time NOT GLOB '2[0-3]:[0-5][0-9]'
BEGIN
  SELECT RAISE(ABORT, 'BAD_SHIFT_TIME');
END;

DROP TRIGGER IF EXISTS trg_shifts_time_update;
CREATE TRIGGER trg_shifts_time_update
BEFORE UPDATE OF start_time ON shifts
WHEN NEW.start_time NOT GLOB '[0-1][0-9]:[0-5][0-9]' AND NEW.start_time NOT GLOB '2[0-3]:[0-5][0-9]'
BEGIN
  SELECT RAISE(ABORT, 'BAD_SHIFT_TIME');
END;

-- تاريخ التعيين: لازم يبدأ بـYYYY-MM-DD بشهر ويوم منطقيين (مش نص حر).
DROP TRIGGER IF EXISTS trg_employees_hired_insert;
CREATE TRIGGER trg_employees_hired_insert
BEFORE INSERT ON employees
WHEN NEW.hired_at NOT GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]*'
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

DROP TRIGGER IF EXISTS trg_employees_hired_update;
CREATE TRIGGER trg_employees_hired_update
BEFORE UPDATE OF hired_at ON employees
WHEN NEW.hired_at NOT GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]*'
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

-- تاريخ سريان المرتب: نفس التشديد (الشهر ٠١–١٢ واليوم ٠١–٣١).
DROP TRIGGER IF EXISTS trg_employee_salaries_date_insert;
CREATE TRIGGER trg_employee_salaries_date_insert
BEFORE INSERT ON employee_salaries
WHEN NEW.effective_from NOT GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]'
BEGIN
  SELECT RAISE(ABORT, 'BAD_EFFECTIVE_FROM');
END;

DROP TRIGGER IF EXISTS trg_employee_salaries_date_update;
CREATE TRIGGER trg_employee_salaries_date_update
BEFORE UPDATE OF effective_from ON employee_salaries
WHEN NEW.effective_from NOT GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]'
BEGIN
  SELECT RAISE(ABORT, 'BAD_EFFECTIVE_FROM');
END;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0008', 'part2-hardening', 'migration');

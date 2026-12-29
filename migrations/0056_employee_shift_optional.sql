-- 0056_employee_shift_optional.sql — الجزء ٤ بند ٣: الوردية في ملف الموظف بقت اختيارية.
--
-- القاعدة (٢٣ ديسمبر ٢٠٢٦، ونطاق البند اللي صاحب النظام وافق عليه): «موظف بلا وردية في ملفه:
-- السيرفر يختار أقرب وردية للموقع». الحالة دي كانت مستحيلة لأن `shift_id` إلزامي من `0005`،
-- والقاعدة المكتوبة بتفترض وجودها. الترحيل ده بيخليها ممكنة من غير ما يغيّر أي صف موجود.
--
-- إعادة البناء بنفس نمط `0043` (SQLite مفيهاش تغيير قيد عمود موجود): الجدول الجديد بنفس كل
-- الأعمدة والقيود، و`shift_id` بيبقى `NULL` مسموح. الفهارس والـtriggers بتتعاد زي ما هي،
-- و`PRAGMA foreign_key_check` بيتأكد إن مفيش صف طفل اتكسر.

CREATE TABLE employees_new (
  id               TEXT PRIMARY KEY,
  code             TEXT NOT NULL UNIQUE CHECK (length(code) = 4 AND code NOT GLOB '*[^0-9]*'),
  name_ar          TEXT NOT NULL CHECK (length(name_ar) BETWEEN 3 AND 80),
  job_id           TEXT NOT NULL REFERENCES job_titles(id),
  department       TEXT NOT NULL,
  site_id          TEXT REFERENCES sites(id),
  shift_id         TEXT REFERENCES shifts(id),
  supervisor_id    TEXT REFERENCES employees(id),
  weekly_off_day   INTEGER CHECK (weekly_off_day IS NULL OR weekly_off_day BETWEEN 0 AND 6),
  photo_key        TEXT,
  status           TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','suspended','left')),
  hired_at         TEXT NOT NULL,
  left_at          TEXT,
  created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  national_id_enc  TEXT,
  national_id_hash TEXT,
  mobile_enc       TEXT,
  mobile_hash      TEXT,
  CHECK (supervisor_id IS NULL OR supervisor_id <> id),
  CHECK (status <> 'left' OR left_at IS NOT NULL)
);

INSERT INTO employees_new (id, code, name_ar, job_id, department, site_id, shift_id,
                           supervisor_id, weekly_off_day, photo_key, status, hired_at, left_at,
                           created_at, updated_at, national_id_enc, national_id_hash,
                           mobile_enc, mobile_hash)
SELECT id, code, name_ar, job_id, department, site_id, shift_id,
       supervisor_id, weekly_off_day, photo_key, status, hired_at, left_at,
       created_at, updated_at, national_id_enc, national_id_hash,
       mobile_enc, mobile_hash
FROM employees;

DROP TABLE employees;
ALTER TABLE employees_new RENAME TO employees;

CREATE INDEX IF NOT EXISTS idx_employees_site ON employees(site_id);
CREATE INDEX IF NOT EXISTS idx_employees_shift ON employees(shift_id);
CREATE INDEX IF NOT EXISTS idx_employees_status ON employees(status);
CREATE INDEX IF NOT EXISTS idx_employees_supervisor ON employees(supervisor_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_national_id_hash ON employees(national_id_hash);
CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_mobile_hash ON employees(mobile_hash);

CREATE TRIGGER IF NOT EXISTS trg_employees_hired_insert
BEFORE INSERT ON employees
WHEN NOT (
  (length(NEW.hired_at) = 10 AND date(NEW.hired_at) IS NEW.hired_at)
  OR (
    length(NEW.hired_at) >= 16
    AND substr(NEW.hired_at, 11, 1) = 'T'
    AND substr(NEW.hired_at, 14, 1) = ':'
    AND date(substr(NEW.hired_at, 1, 10)) IS substr(NEW.hired_at, 1, 10)
    AND (length(NEW.hired_at) = 16 OR substr(NEW.hired_at, 17, 1) IN (':', '.', 'Z', '+', '-'))
  )
)
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

CREATE TRIGGER IF NOT EXISTS trg_employees_hired_update
BEFORE UPDATE OF hired_at ON employees
WHEN NOT (
  (length(NEW.hired_at) = 10 AND date(NEW.hired_at) IS NEW.hired_at)
  OR (
    length(NEW.hired_at) >= 16
    AND substr(NEW.hired_at, 11, 1) = 'T'
    AND substr(NEW.hired_at, 14, 1) = ':'
    AND date(substr(NEW.hired_at, 1, 10)) IS substr(NEW.hired_at, 1, 10)
    AND (length(NEW.hired_at) = 16 OR substr(NEW.hired_at, 17, 1) IN (':', '.', 'Z', '+', '-'))
  )
)
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

CREATE TRIGGER IF NOT EXISTS trg_employees_clear_supervisor_sites
AFTER DELETE ON employees
BEGIN
  DELETE FROM site_supervisors WHERE employee_id = OLD.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_employees_pii_pair_insert
BEFORE INSERT ON employees
WHEN (NEW.mobile_enc IS NULL) <> (NEW.mobile_hash IS NULL)
   OR (NEW.national_id_enc IS NULL) <> (NEW.national_id_hash IS NULL)
BEGIN SELECT RAISE(ABORT, 'pii pair incomplete'); END;

CREATE TRIGGER IF NOT EXISTS trg_employees_pii_pair_update
BEFORE UPDATE OF mobile_enc, mobile_hash, national_id_enc, national_id_hash ON employees
WHEN (NEW.mobile_enc IS NULL) <> (NEW.mobile_hash IS NULL)
   OR (NEW.national_id_enc IS NULL) <> (NEW.national_id_hash IS NULL)
BEGIN SELECT RAISE(ABORT, 'pii pair incomplete'); END;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0056', 'employee-shift-optional', 'migration');

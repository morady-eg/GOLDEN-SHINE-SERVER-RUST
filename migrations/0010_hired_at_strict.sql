-- 0010_hired_at_strict.sql — من جولة التحقق التالتة على v5.
--
-- الـtrigger القديم كان بيتأكد إن أول ١٠ حروف تاريخ صحيح بس، فـ`2026-12-31x` كان بيعدي.
-- الجديد بيقبل شكلين بس: تاريخ لوحده (YYYY-MM-DD)، أو تاريخ + وقت كامل (YYYY-MM-DDTHH:MM…).
-- والكود بيوحّد تاريخ التعيين لصيغة ISO كاملة قبل التخزين.

DROP TRIGGER IF EXISTS trg_employees_hired_insert;
CREATE TRIGGER trg_employees_hired_insert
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

DROP TRIGGER IF EXISTS trg_employees_hired_update;
CREATE TRIGGER trg_employees_hired_update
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

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0010', 'hired-at-strict', 'migration');

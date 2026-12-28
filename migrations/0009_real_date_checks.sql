-- 0009_real_date_checks.sql — من جولة التحقق التانية على v4.
--
-- ١) فحوص التواريخ بقت حقيقية: SQLite بيقول `date('2026-02-31')` = '2026-03-03'،
--    و`date('2026-19-39')` = NULL. فمقارنة `date(x) IS NOT x` بترفض التواريخ المستحيلة
--    والزيادة زي `2026-12-31x`. (المقارنة بـIS NOT مش != عشان NULL تتحسب رفض.)
-- ٢) ربط المشرف بيتمسح لما الموظف يتمسح (وإلا حذف مشرف مرتبط بموقع بيفشل).

-- ============ تواريخ حقيقية ============
DROP TRIGGER IF EXISTS trg_employee_salaries_date_insert;
CREATE TRIGGER trg_employee_salaries_date_insert
BEFORE INSERT ON employee_salaries
WHEN length(NEW.effective_from) <> 10 OR date(NEW.effective_from) IS NOT NEW.effective_from
BEGIN
  SELECT RAISE(ABORT, 'BAD_EFFECTIVE_FROM');
END;

DROP TRIGGER IF EXISTS trg_employee_salaries_date_update;
CREATE TRIGGER trg_employee_salaries_date_update
BEFORE UPDATE OF effective_from ON employee_salaries
WHEN length(NEW.effective_from) <> 10 OR date(NEW.effective_from) IS NOT NEW.effective_from
BEGIN
  SELECT RAISE(ABORT, 'BAD_EFFECTIVE_FROM');
END;

DROP TRIGGER IF EXISTS trg_employees_hired_insert;
CREATE TRIGGER trg_employees_hired_insert
BEFORE INSERT ON employees
WHEN length(NEW.hired_at) < 10 OR date(substr(NEW.hired_at, 1, 10)) IS NOT substr(NEW.hired_at, 1, 10)
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

DROP TRIGGER IF EXISTS trg_employees_hired_update;
CREATE TRIGGER trg_employees_hired_update
BEFORE UPDATE OF hired_at ON employees
WHEN length(NEW.hired_at) < 10 OR date(substr(NEW.hired_at, 1, 10)) IS NOT substr(NEW.hired_at, 1, 10)
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

-- ============ حذف الموظف ينضّف ربط المشرف ============
DROP TRIGGER IF EXISTS trg_employees_clear_supervisor_sites;
CREATE TRIGGER trg_employees_clear_supervisor_sites
AFTER DELETE ON employees
BEGIN
  DELETE FROM site_supervisors WHERE employee_id = OLD.id;
END;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0009', 'real-date-checks', 'migration');

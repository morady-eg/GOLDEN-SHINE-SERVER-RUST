-- 0006_salary_effective_date_guard.sql
--
-- من المراجعة التانية للجزء ٢: `employee_salaries.effective_from` كان عليه فحص طول بس
-- (١٠ حروف) بعد ما استبدلت GLOB الطويل بسبب حد SQLite. القاعدة نفسها لازم ترفض أي تاريخ
-- مش بصيغة YYYY-MM-DD، مش الكود بس. SQLite مش بتضيف CHECK لجدول موجود، فالحل trigger.
--
-- الغلط بيتوقف بـABORT: الصف ما بيتكتبش، والكود بيرجع ٥٠٠ مسجل في error_log.

CREATE TRIGGER IF NOT EXISTS trg_employee_salaries_date_insert
BEFORE INSERT ON employee_salaries
WHEN NEW.effective_from NOT GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
BEGIN
  SELECT RAISE(ABORT, 'BAD_EFFECTIVE_FROM');
END;

CREATE TRIGGER IF NOT EXISTS trg_employee_salaries_date_update
BEFORE UPDATE OF effective_from ON employee_salaries
WHEN NEW.effective_from NOT GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
BEGIN
  SELECT RAISE(ABORT, 'BAD_EFFECTIVE_FROM');
END;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0006', 'salary-effective-date-guard', 'migration');

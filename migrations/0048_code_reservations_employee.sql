-- 0048_code_reservations_employee.sql — ربط الحجز بالموظف اللي أخد الكود.
--
-- ليه: عمود `employee_id` في `employee_code_reservations` كان موجود وفاضي دايمًا،
-- فمفيش ربط تاريخي بين الكود والموظف (خصوصًا بعد حذف الموظف). الحجز بيفضل للأبد،
-- والربط ده بيثبت مين أخد الكود.
--
-- الأكواد اللي موظفينها اتحذفوا بيفضل `employee_id` بتاعهم NULL — ده صح: الحجز قائم والموظف مش موجود.

UPDATE employee_code_reservations
   SET employee_id = (SELECT e.id FROM employees e WHERE e.code = employee_code_reservations.code)
 WHERE employee_id IS NULL
   AND EXISTS (SELECT 1 FROM employees e WHERE e.code = employee_code_reservations.code);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0048', 'code-reservations-employee', 'migration');

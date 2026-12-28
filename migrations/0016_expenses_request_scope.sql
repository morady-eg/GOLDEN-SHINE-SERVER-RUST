-- 0016_expenses_request_scope.sql — طلب المصاريف لغير الموظف للمشرف العام بس.
--
-- قرار صاحب النظام (٢٨ ديسمبر ٢٠٢٦): مدير التشغيل مايعملش طلبات مصاريف لغيره —
-- الطلب بيجي من الموظف لنفسه أو من المشرف العام لموظفينه، والاعتماد النهائي لمدير التشغيل.

DELETE FROM role_permissions
 WHERE role_id = 'role-ops' AND permission_key = 'expenses.request.for_employee';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0016', 'expenses-request-scope', 'migration');

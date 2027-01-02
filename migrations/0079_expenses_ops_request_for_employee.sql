-- 0079_expenses_ops_request_for_employee.sql — ٢ يناير ٢٠٢٧
-- قرار صاحب النظام: مدير التشغيل يرجع له طلب المصاريف لأي موظف يختاره.
--
-- الخلفية: الترحيل `0016` شال `expenses.request.for_employee` من `role-ops` بقرار ٢٨ ديسمبر ٢٠٢٦
-- (المشرف العام بس اللي يطلب لغيره). القرار الجديد بيرجّع الصلاحية لدور التشغيل، وبيفضل
-- المشرف العام زي ما هو: موظفينه بس (`gs_owns`). الفحص بقى في الكود على دور `gs` وحده.
--
-- اللي **مش** بيتغير: كل قواعد المصروف نفسه (طلب واحد في اليوم، السقف، الوصف الثابت،
-- الحالة `pending`، منع التاريخ المستقبلي) — التغيير في **مين** يقدر يعمل الطلب بس.
INSERT OR IGNORE INTO role_permissions (role_id, permission_key)
VALUES ('role-ops', 'expenses.request.for_employee');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0079', 'expenses-ops-request-for-employee', 'migration');

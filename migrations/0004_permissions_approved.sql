-- اعتماد قائمة الصلاحيات النهائية — ٢٨ ديسمبر ٢٠٢٦.
-- المدير اعتمد الأقسام واحد واحد. النتيجة ٥٥ مفتاح في ١٢ قسم.
-- القائمة الكاملة بمين معاه كل مفتاح في docs/permissions.md.

-- ١) مفيش خطوة تأكيد استلام من الموظف: طلب المصاريف بيخلص عند الاعتماد النهائي.
DELETE FROM user_permissions WHERE permission_key = 'expenses.confirm_receipt';
DELETE FROM role_permissions WHERE permission_key = 'expenses.confirm_receipt';
DELETE FROM permissions      WHERE key            = 'expenses.confirm_receipt';

-- ٢) قفل الشهر: مدير التشغيل والمدير العام.
INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-gm', 'payroll.lock');

-- ٣) سجل التدقيق لمدير التشغيل بس.
DELETE FROM role_permissions WHERE role_id = 'role-gm' AND permission_key = 'audit.view';
DELETE FROM user_permissions WHERE user_id IN (SELECT id FROM users WHERE role_id = 'role-gm')
  AND permission_key = 'audit.view';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0004', 'permissions-approved-20261228', 'migration');

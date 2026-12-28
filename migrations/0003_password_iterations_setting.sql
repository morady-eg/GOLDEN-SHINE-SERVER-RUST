-- 0003_password_iterations_setting.sql
-- عدد تكرارات PBKDF2 يتسجل في settings بدل ما يكون رقم مخبّي في الكود.
--
-- السقف ١٠٠٠٠٠ مش اختيار: WebCrypto في Workers بيرفض أي رقم أكبر
-- (`NotSupportedError: Pbkdf2 failed: iteration counts above 100000 are not supported`)
-- وده اتأكد عليه على staging قبل كتابة الملف ده.

INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by)
VALUES ('security.password_iterations', '100000', 'int', 'security', 'عدد تكرارات تشفير كلمة المرور', 'ops');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0003', 'password_iterations_setting', 'migration');

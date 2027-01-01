-- 0077_password_iterations_live.sql — ١ يناير ٢٠٢٧
-- الإعداد `security.password_iterations` كان ميت: الصف موجود في الكتالوج، ومسار الهاش
-- بيستخدم ثابت `hash::ITERATIONS` ومش بيقرا الإعداد خالص (اتسجّل في 0069 كملغي).
-- القرار: الإعداد يتوصّل بالتنفيذ بدل ما يتشال — الرقم بيتحكم في تكلفة الهاش على الخطة
-- المجانية، ولازم يتغيّر من غير نشر كود.
--
-- التفاصيل:
-- - كل هاش **جديد** بياخد الرقم من الإعداد (`password_iterations()` في 01_security/routes.rs).
-- - الرقم بيتخزن مع كل مستخدم في `users.password_iterations`، والتحقق بيفضل يستخدم رقم
--   المستخدم نفسه، فتغيير الإعداد مابيكسرش كلمات السر القديمة.
-- - الحد الأدنى ١٠٠٠ (نفس CHECK على `users.password_iterations`)، والأقصى مليون.
-- - القيمة الحالية ٥٠٠٠ زي ما هي — البند ده توصيل، مش تغيير في الرقم.
UPDATE settings
   SET deprecated = 0,
       min_value  = '1000',
       max_value  = '1000000',
       label_ar   = 'عدد تكرارات تشفير كلمة المرور (بيتطبق على كلمات السر الجديدة)'
 WHERE key = 'security.password_iterations';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0077', 'password_iterations_live', 'migration');

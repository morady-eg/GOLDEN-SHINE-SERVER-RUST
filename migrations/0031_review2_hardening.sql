-- 0031_review2_hardening.sql — ٢٩ ديسمبر ٢٠٢٦ (ملاحظات المراجعة التانية)
--
-- ١) التأسيس بقى عملية واحدة: بيانات أول مستخدم بتتكتب على صف `system_bootstrap`
--    نفسه، وtrigger هو اللي بيعمل المستخدم. لو الإدخال فشل مفيش حجز ومفيش مستخدم،
--    ولو نجح الاتنين موجودين. مفيش «حجز يتيم» ولا حذف استعادة غير مضمون.
-- ٢) الصلاحيات ليها `min_rank`: أقل رتبة مسموح لها تحمل الصلاحية. الحساسة
--    (is_sensitive = 1) بتبدأ من رتبة deputy (2)، فمينفعش تمنحها لموظف.

ALTER TABLE system_bootstrap ADD COLUMN mobile TEXT;
ALTER TABLE system_bootstrap ADD COLUMN password_hash TEXT;
ALTER TABLE system_bootstrap ADD COLUMN password_salt TEXT;
ALTER TABLE system_bootstrap ADD COLUMN iterations INTEGER;

CREATE TRIGGER IF NOT EXISTS system_bootstrap_create_user
AFTER INSERT ON system_bootstrap
BEGIN
  INSERT INTO users (id, mobile, role_id, employee_id, password_hash, password_salt,
                     password_algo, password_iterations, must_change, status)
  VALUES (NEW.user_id, NEW.mobile, 'role-ops', NULL, NEW.password_hash, NEW.password_salt,
          'pbkdf2-sha256', NEW.iterations, 0, 'active');
END;

ALTER TABLE permissions ADD COLUMN min_rank INTEGER NOT NULL DEFAULT 0;
UPDATE permissions SET min_rank = 2 WHERE is_sensitive = 1;

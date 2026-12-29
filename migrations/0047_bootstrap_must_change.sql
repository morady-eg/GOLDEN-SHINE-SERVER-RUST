-- 0047_bootstrap_must_change.sql — ٢٩ ديسمبر ٢٠٢٦
-- أول حساب (مدير التشغيل) بيتعمل بكلمة سر مؤقتة، ولازم يغيّرها قبل أي شغل.
-- الـtrigger القديم كان بيكتب must_change = 0، فالكلمة المؤقتة كانت بتفضل شغالة.

DROP TRIGGER IF EXISTS system_bootstrap_create_user;
CREATE TRIGGER system_bootstrap_create_user
AFTER INSERT ON system_bootstrap
BEGIN
  INSERT INTO users (id, role_id, employee_id, password_hash, password_salt,
                     password_algo, password_iterations, must_change, status)
  VALUES (NEW.user_id, 'role-ops', NULL, NEW.password_hash, NEW.password_salt,
          'pbkdf2-sha256', NEW.iterations, 1, 'active');
END;

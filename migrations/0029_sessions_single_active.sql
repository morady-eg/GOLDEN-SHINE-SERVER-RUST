-- 0029_sessions_single_active.sql — جلسة واحدة شغالة لكل حساب، مفروضة من القاعدة.
--
-- قاعدة ٢٣ ديسمبر: جهاز واحد وجلسة واحدة. الكود كان بيلغي الجلسات القديمة
-- بـUPDATE قبل الإدخال، وده كان فيه سباق: تسجيلين متزامنين ممكن يخلّوا جلستين شغالين.
-- الحل: trigger بيشتغل جوه نفس الجملة اللي بتضيف الجلسة، فالإلغاء والإدخال بقوا
-- خطوة واحدة بالنسبة لأي طلب تاني. والفهرس الفريد بيمنع التكرار لو حصل أي مسار جديد.

CREATE UNIQUE INDEX IF NOT EXISTS sessions_one_active_per_user
  ON sessions(user_id) WHERE revoked_at IS NULL;

CREATE TRIGGER IF NOT EXISTS sessions_revoke_previous
BEFORE INSERT ON sessions
WHEN NEW.revoked_at IS NULL
BEGIN
  UPDATE sessions
     SET revoked_at = COALESCE(NEW.created_at, strftime('%Y-%m-%dT%H:%M:%fZ','now')),
         revoked_reason = 'new_login'
   WHERE user_id = NEW.user_id
     AND revoked_at IS NULL;
END;

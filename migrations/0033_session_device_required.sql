-- 0033_session_device_required.sql — ٢٩ ديسمبر ٢٠٢٦ (مراجعة رابعة، بند ٤)
-- ممنوع جلسة من غير جهاز: الربط بـdevice_id إلزامي، والقاعدة بترفض الصف.

CREATE TRIGGER IF NOT EXISTS sessions_require_device
BEFORE INSERT ON sessions
WHEN NEW.device_id IS NULL
BEGIN
  SELECT RAISE(ABORT, 'session requires device_id');
END;

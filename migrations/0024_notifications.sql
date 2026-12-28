-- 0024_notifications.sql — الإشعارات وتوكنات الإرسال (الجزء ٨).
--
-- notifications: كل إشعار بيتسجل الأول في القاعدة (in-app) وبعدها بيتحاول يتدفع push.
-- dedupe_key فريد: نفس الإشعار ما يتكررش لنفس السبب.
-- push_tokens: توكن الجهاز لكل مستخدم (Firebase لسه عند المالك — التسجيل شغال، الإرسال بيستنى المفتاح).

CREATE TABLE IF NOT EXISTS notifications (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES users(id),
  employee_id   TEXT REFERENCES employees(id),
  kind          TEXT NOT NULL
                  CHECK (kind IN ('expense_approved','expense_rejected','expense_receipt_reminder',
                                  'checkin_reminder','month_ready_to_close')),
  title_ar      TEXT NOT NULL,
  body_ar       TEXT NOT NULL,
  data_json     TEXT NOT NULL DEFAULT '{}',
  dedupe_key    TEXT NOT NULL UNIQUE,
  status        TEXT NOT NULL DEFAULT 'queued'
                  CHECK (status IN ('queued','sent','failed','no_device')),
  attempts      INTEGER NOT NULL DEFAULT 0,
  last_error    TEXT,
  read_at       TEXT,
  sent_at       TEXT,
  created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE INDEX IF NOT EXISTS idx_notifications_user ON notifications(user_id, created_at);
CREATE INDEX IF NOT EXISTS idx_notifications_status ON notifications(status, created_at);

CREATE TABLE IF NOT EXISTS push_tokens (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES users(id),
  token         TEXT NOT NULL UNIQUE,
  platform      TEXT NOT NULL DEFAULT 'android' CHECK (platform IN ('android','ios','web')),
  app_version   TEXT,
  active        INTEGER NOT NULL DEFAULT 1,
  created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  last_seen_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE INDEX IF NOT EXISTS idx_push_tokens_user ON push_tokens(user_id, active);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0024', 'notifications', 'migration');

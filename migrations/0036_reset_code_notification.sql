-- 0036_reset_code_notification.sql — ٢٩ ديسمبر ٢٠٢٦
-- نوع إشعار جديد: كود إعادة تعيين كلمة المرور (بيتعرض للموظف جوه التطبيق).

CREATE TABLE notifications_v3 (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES users(id),
  employee_id   TEXT REFERENCES employees(id),
  kind          TEXT NOT NULL
                  CHECK (kind IN ('expense_approved','expense_rejected','expense_receipt_reminder',
                                  'checkin_reminder','month_ready_to_close','device_new_login',
                                  'reset_code')),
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

INSERT INTO notifications_v3 (id, user_id, employee_id, kind, title_ar, body_ar, data_json,
                              dedupe_key, status, attempts, last_error, read_at, sent_at, created_at)
SELECT id, user_id, employee_id, kind, title_ar, body_ar, data_json,
       dedupe_key, status, attempts, last_error, read_at, sent_at, created_at
FROM notifications;

DROP TABLE notifications;
ALTER TABLE notifications_v3 RENAME TO notifications;

CREATE INDEX IF NOT EXISTS idx_notifications_user ON notifications(user_id, created_at);
CREATE INDEX IF NOT EXISTS idx_notifications_status ON notifications(status, created_at);

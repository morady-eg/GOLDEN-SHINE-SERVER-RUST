-- 0059_rule_limits.sql — المانع ٦ (ب) من مراجعة الإغلاق (٣٠ ديسمبر ٢٠٢٦).
--
-- حدود قواعد الحضور كانت مكتوبة في الكود (`rules::limits`)، وده بيخالف قاعدة
-- «مفيش رقم أو قاعدة في الكود». الحدود بقت صفوف في القاعدة، وأي حد ناقص = ٥٠٠.

CREATE TABLE rule_limits (
  field       TEXT PRIMARY KEY,
  min_value   INTEGER NOT NULL,
  max_value   INTEGER NOT NULL,
  updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT INTO rule_limits (field, min_value, max_value) VALUES
  ('grace_minutes', 0, 120),
  ('window_open_minutes', 0, 240),
  ('window_close_minutes', 30, 720),
  ('late_deduction_enabled', 0, 1),
  ('rest_days_per_month', 0, 8),
  ('late_minute_rate_piasters', 0, 100000);

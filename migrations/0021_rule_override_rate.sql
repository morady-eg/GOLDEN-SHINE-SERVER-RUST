-- 0021_rule_override_rate.sql — معدل خصم دقيقة التأخير بيبقى قابل للتحديد لكل موقع/مجموعة.
--
-- ليه: قرار صاحب النظام (٢٨ ديسمبر ٢٠٢٦) إن معدل التأخير إعداد من التشغيل، والجزء ٣ بيقول
-- إن القواعد بتتحدد لموقع أو مجموعة (الأخص بيغلب). العمود `value_int` كان بيقبل ٥ حقول بس
-- (CHECK من 0012)، فبنعيد بناء الجدول بقيد موسّع يشمل `late_minute_rate_piasters`.

CREATE TABLE rule_overrides_new (
  scope_type          TEXT NOT NULL CHECK (scope_type IN ('site','group')),
  scope_id            TEXT NOT NULL,
  field               TEXT NOT NULL
                        CHECK (field IN ('grace_minutes','window_open_minutes','window_close_minutes',
                                         'late_deduction_enabled','rest_days_per_month','late_minute_rate_piasters')),
  value_int           INTEGER NOT NULL,
  updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_by_user_id  TEXT REFERENCES users(id),
  PRIMARY KEY (scope_type, scope_id, field)
);

INSERT INTO rule_overrides_new(scope_type, scope_id, field, value_int, updated_at, updated_by_user_id)
SELECT scope_type, scope_id, field, value_int, updated_at, updated_by_user_id FROM rule_overrides;

DROP TABLE rule_overrides;

ALTER TABLE rule_overrides_new RENAME TO rule_overrides;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0021', 'rule-override-rate', 'migration');

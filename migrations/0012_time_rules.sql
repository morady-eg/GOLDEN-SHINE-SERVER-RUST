-- 0012_time_rules.sql — الجزء ٣: قواعد الوقت (بقرار المستخدم، الخيار أ).
--
-- القرار المؤكد (٢٨ ديسمبر ٢٠٢٦):
-- - البصمة مقبولة من ١٥ دقيقة قبل بداية الوردية لحد ٣ ساعات بعدها، واليوم محسوب.
-- - بصمة بعد ٣ ساعات = غياب.
-- - التأخير بالدقايق، وبيتعرض للموظف دايمًا، والخصم بس لما السويتش يتفتح.
-- - الغياب للعرض بس (اليوم ما بيتحسبش مدفوع)، مش خصم إضافي.
-- - السماحية ١٥ دقيقة قابلة للتعديل، لموقع واحد أو مجموعة مواقع أو الكل.
-- - الإذن بيحوّل الغياب ليوم غير مدفوع بدون جزاء.
-- - الراحة الأسبوعية ٤ في الشهر، يوم ثابت في ملف الموظف أو طلب، والاعتماد بتدفق الموافقات.
--
-- كل القواعد دي على السيرفر، ومدير التشغيل بس اللي يعدّلها (attendance.rules.edit)، وكل تعديل في سجل التدقيق.

-- ============ القاعدة العامة ============
-- صف واحد بس (id = 'global'). القيم الافتراضية = قرار المستخدم.
CREATE TABLE IF NOT EXISTS attendance_rules (
  id                       TEXT PRIMARY KEY CHECK (id = 'global'),
  grace_minutes            INTEGER NOT NULL DEFAULT 15  CHECK (grace_minutes BETWEEN 0 AND 120),
  window_open_minutes      INTEGER NOT NULL DEFAULT 15  CHECK (window_open_minutes BETWEEN 0 AND 240),
  window_close_minutes     INTEGER NOT NULL DEFAULT 180 CHECK (window_close_minutes BETWEEN 30 AND 720),
  late_deduction_enabled   INTEGER NOT NULL DEFAULT 0   CHECK (late_deduction_enabled IN (0,1)),
  rest_days_per_month      INTEGER NOT NULL DEFAULT 4   CHECK (rest_days_per_month BETWEEN 0 AND 8),
  updated_at               TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_by_user_id       TEXT REFERENCES users(id)
);

INSERT OR IGNORE INTO attendance_rules(id) VALUES ('global');

-- ============ مجموعات المواقع ============
-- «مجموعة» = مجموعة مواقع بتتشارك نفس القواعد.
CREATE TABLE IF NOT EXISTS site_groups (
  id         TEXT PRIMARY KEY,
  name_ar    TEXT NOT NULL UNIQUE CHECK (length(name_ar) BETWEEN 2 AND 60),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  created_by_user_id TEXT REFERENCES users(id)
);

CREATE TABLE IF NOT EXISTS site_group_members (
  group_id TEXT NOT NULL REFERENCES site_groups(id) ON DELETE CASCADE,
  site_id  TEXT NOT NULL REFERENCES sites(id),
  added_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (group_id, site_id)
);

-- ============ استثناءات القواعد ============
-- استثناء لموقع أو لمجموعة، حقل بحقل. الأخص بيغلب: الموقع ← المجموعة ← العام.
CREATE TABLE IF NOT EXISTS rule_overrides (
  scope_type TEXT NOT NULL CHECK (scope_type IN ('site','group')),
  scope_id   TEXT NOT NULL,
  field      TEXT NOT NULL CHECK (field IN (
               'grace_minutes','window_open_minutes','window_close_minutes',
               'late_deduction_enabled','rest_days_per_month')),
  value_int  INTEGER NOT NULL,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_by_user_id TEXT REFERENCES users(id),
  PRIMARY KEY (scope_type, scope_id, field)
);

-- ============ الإذن ============
-- إذن ليوم واحد: بيحوّل الغياب ليوم غير مدفوع بدون جزاء (مش بيخليه مدفوع).
CREATE TABLE IF NOT EXISTS permits (
  id                  TEXT PRIMARY KEY,
  employee_id         TEXT NOT NULL REFERENCES employees(id) ON DELETE CASCADE,
  work_date           TEXT NOT NULL CHECK (length(work_date) = 10 AND date(work_date) IS work_date),
  reason              TEXT NOT NULL CHECK (length(reason) BETWEEN 3 AND 300),
  status              TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','rejected')),
  requested_by_user_id TEXT REFERENCES users(id),
  decided_by_user_id  TEXT REFERENCES users(id),
  decided_at          TEXT,
  decision_reason     TEXT,
  created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, work_date)
);
CREATE INDEX IF NOT EXISTS idx_permits_employee ON permits(employee_id, work_date);
CREATE INDEX IF NOT EXISTS idx_permits_status ON permits(status);

-- ============ طلبات تغيير يوم الراحة ============
CREATE TABLE IF NOT EXISTS rest_day_requests (
  id                  TEXT PRIMARY KEY,
  employee_id         TEXT NOT NULL REFERENCES employees(id) ON DELETE CASCADE,
  day_of_week         INTEGER NOT NULL CHECK (day_of_week BETWEEN 0 AND 6),
  effective_from      TEXT NOT NULL CHECK (length(effective_from) = 10 AND date(effective_from) IS effective_from),
  status              TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','rejected')),
  requested_by_user_id TEXT REFERENCES users(id),
  decided_by_user_id  TEXT REFERENCES users(id),
  decided_at          TEXT,
  decision_reason     TEXT,
  created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_rest_day_requests_employee ON rest_day_requests(employee_id, effective_from);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0012', 'time-rules', 'migration');

-- 0044_pii_pairs_and_profile_events.sql — ٢٩ ديسمبر ٢٠٢٦
-- ١) زوج التشفير/البصمة لازم يبقى موجود مع بعض أو الاتنين NULL — في `users`
--    (mobile) و`employees` (mobile + national_id). القيد اتحط كـtrigger مش كـCHECK
--    لأن إضافة CHECK لجدول موجود محتاجة إعادة بناء، وإعادة بناء `users`/`employees`
--    مستحيلة على قاعدة فيها صفوف أطفال (D1 بيفعّل المفاتيح الأجنبية دايماً).
-- ٢) سجل تغييرات ملف الموظف: قايمة حقول مسموح بيها بس — الموبايل والرقم القومي
--    مش منهم، فمستحيل يتسجلوا فيه.

CREATE TRIGGER IF NOT EXISTS trg_users_pii_pair_insert
BEFORE INSERT ON users
WHEN (NEW.mobile_enc IS NULL) <> (NEW.mobile_hash IS NULL)
BEGIN SELECT RAISE(ABORT, 'pii pair incomplete'); END;

CREATE TRIGGER IF NOT EXISTS trg_users_pii_pair_update
BEFORE UPDATE OF mobile_enc, mobile_hash ON users
WHEN (NEW.mobile_enc IS NULL) <> (NEW.mobile_hash IS NULL)
BEGIN SELECT RAISE(ABORT, 'pii pair incomplete'); END;

CREATE TRIGGER IF NOT EXISTS trg_employees_pii_pair_insert
BEFORE INSERT ON employees
WHEN (NEW.mobile_enc IS NULL) <> (NEW.mobile_hash IS NULL)
   OR (NEW.national_id_enc IS NULL) <> (NEW.national_id_hash IS NULL)
BEGIN SELECT RAISE(ABORT, 'pii pair incomplete'); END;

CREATE TRIGGER IF NOT EXISTS trg_employees_pii_pair_update
BEFORE UPDATE OF mobile_enc, mobile_hash, national_id_enc, national_id_hash ON employees
WHEN (NEW.mobile_enc IS NULL) <> (NEW.mobile_hash IS NULL)
   OR (NEW.national_id_enc IS NULL) <> (NEW.national_id_hash IS NULL)
BEGIN SELECT RAISE(ABORT, 'pii pair incomplete'); END;

DROP TABLE IF EXISTS employee_profile_events_new;
CREATE TABLE employee_profile_events_new (
  id            TEXT PRIMARY KEY,
  employee_id   TEXT NOT NULL REFERENCES employees(id),
  field         TEXT NOT NULL CHECK (field IN (
                  'name_ar', 'job_id', 'department', 'site_id', 'shift_id',
                  'supervisor_id', 'weekly_off_day', 'status', 'hired_at',
                  'left_at', 'photo_key')),
  old_value     TEXT,
  new_value     TEXT,
  actor_user_id TEXT REFERENCES users(id),
  at            TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT INTO employee_profile_events_new (id, employee_id, field, old_value, new_value, actor_user_id, at)
SELECT id, employee_id, field, old_value, new_value, actor_user_id, at
FROM employee_profile_events;

DROP TABLE employee_profile_events;
ALTER TABLE employee_profile_events_new RENAME TO employee_profile_events;

CREATE INDEX IF NOT EXISTS idx_employee_profile_events_emp
  ON employee_profile_events(employee_id, at);

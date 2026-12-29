-- 0044_profile_events_allowlist.sql — ٢٩ ديسمبر ٢٠٢٦
-- سجل تغييرات ملف الموظف كان بياخد أي اسم حقل (`field`) وأي قيمة نصية، فممكن
-- يتسجل فيه موبايل أو رقم قومي. القيد هنا بيحدد الحقول المسموح تسجيلها بس،
-- والموبايل والرقم القومي مش منهم (بيتغيروا عن طريق مساراتهم المشفّرة).
--
-- إعادة بناء بسيطة: الجدول مالوش صفوف أطفال، ومحتوى قديم بيتنقل زي ما هو.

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

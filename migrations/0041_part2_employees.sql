-- 0041_part2_employees.sql — ٢٩ ديسمبر ٢٠٢٦ (الجزء ٢، بند ١)
-- جداول ملف الموظف: صورة واحدة لكل موظف، وسجل تغييرات الملف، وأعمدة تشفير الموبايل
-- (بصمة + مشفّر) زي الرقم القومي في 0035. مفيش أي عمود نصّي جديد للحقول الحساسة.

CREATE TABLE IF NOT EXISTS employee_photos (
  employee_id         TEXT PRIMARY KEY REFERENCES employees(id),
  mime_type           TEXT NOT NULL CHECK (mime_type IN ('image/webp','image/jpeg','image/png')),
  byte_size           INTEGER NOT NULL CHECK (byte_size BETWEEN 1 AND 262144),
  sha256              TEXT NOT NULL CHECK (length(sha256) = 64),
  image               BLOB NOT NULL,
  uploaded_by_user_id TEXT REFERENCES users(id),
  uploaded_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE IF NOT EXISTS employee_profile_events (
  id            TEXT PRIMARY KEY,
  employee_id   TEXT NOT NULL REFERENCES employees(id),
  field         TEXT NOT NULL,
  old_value     TEXT,
  new_value     TEXT,
  actor_user_id TEXT REFERENCES users(id),
  at            TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_employee_profile_events_emp
  ON employee_profile_events(employee_id, at);

-- الموبايل: مشفّر + فهرس أعمى للبحث وفحص التكرار (مش نص صريح).
ALTER TABLE employees ADD COLUMN mobile_enc TEXT;
ALTER TABLE employees ADD COLUMN mobile_hash TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_mobile_hash ON employees(mobile_hash);

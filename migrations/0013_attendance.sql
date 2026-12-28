-- 0013_attendance.sql — البصمة والمراجعة (الجزء ٤).
--
-- قواعد صاحب النظام (٢٨ ديسمبر ٢٠٢٦):
-- - البصمة بتتسجل على السيرفر بكل بياناتها: الموظف، الموقع، الوقت، الإحداثيات والدقة، الجهاز.
-- - رفض: بره كل المواقع، دقة GPS أسوأ من ١٠٠ متر، قراءة أقدم من دقيقتين، بصمة تانية في نفس اليوم.
-- - التصنيف حسب قواعد الجزء ٣، واللي محتاج مراجعة بيتحول للمراجعة.
-- - البصمة اللي بعد نص الليل بتتحسب على يوم بداية الوردية (work_date).
-- - المراجعة: اعتماد / تعديل (الأصل محفوظ) / رفض (يبقى غياب)، وكلها في سجل التدقيق.

CREATE TABLE IF NOT EXISTS attendance (
  id                  TEXT PRIMARY KEY,
  employee_id         TEXT NOT NULL REFERENCES employees(id) ON DELETE CASCADE,
  site_id             TEXT REFERENCES sites(id),
  shift_id            TEXT REFERENCES shifts(id),
  work_date           TEXT NOT NULL,
  check_in_at         TEXT NOT NULL,
  captured_at         TEXT NOT NULL,
  lat                 REAL NOT NULL,
  lng                 REAL NOT NULL,
  accuracy_m          REAL NOT NULL,
  device_id           TEXT,
  distance_m          INTEGER,
  status              TEXT NOT NULL CHECK (status IN ('present','late','absent','excused','needs_review')),
  late_minutes        INTEGER NOT NULL DEFAULT 0,
  counts_as_paid_day  INTEGER NOT NULL DEFAULT 1,
  review_status       TEXT NOT NULL DEFAULT 'auto'
                        CHECK (review_status IN ('auto','pending','approved','edited','rejected')),
  review_reason       TEXT,
  original_json       TEXT,
  reviewed_by_user_id TEXT REFERENCES users(id),
  reviewed_at         TEXT,
  review_note         TEXT,
  client_uuid         TEXT UNIQUE,
  created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, work_date)
);

CREATE INDEX IF NOT EXISTS idx_attendance_work_date ON attendance(work_date);
CREATE INDEX IF NOT EXISTS idx_attendance_employee ON attendance(employee_id, work_date);
CREATE INDEX IF NOT EXISTS idx_attendance_review ON attendance(review_status, work_date);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0013', 'attendance-part4', 'migration');

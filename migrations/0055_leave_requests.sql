-- 0055_leave_requests.sql — الجزء ٤ بند ٢: طلبات الراحة الأسبوعية.
--
-- القاعدة (٢٣–٢٤ ديسمبر ٢٠٢٦، ومؤكدة في نطاق الجزء ٤):
-- - نوع واحد بس: يوم الراحة الأسبوعي، مدفوع.
-- - موظف ملفه فيه يوم راحة ثابت: مفيش طلب. موظف ملفه مفيش فيه يوم: بيطلب.
-- - المشرف العام يقدر يغيّر اليوم، وops يعتمد (اعتماد المشرف مبدئي لحد اعتماد ops إلا لو
--   معاه مفتاح `final.weekly_leave`).
-- - الحد أسبوعيًا ١ وشهريًا ٤ — القيمتين إعدادات في `settings` مش أرقام في الكود.
-- - اليوم المعتمد بيظهر في التقويم، ومدفوع إلا لو ops لغاه بسبب.
-- - الطلب من الموظف لنفسه بس.

-- طلب واحد لكل تاريخ لكل موظف (المرفوض مايمنعش طلب جديد، فالفهرس على غير المرفوض).
CREATE UNIQUE INDEX IF NOT EXISTS ux_rest_day_requests_active
  ON rest_day_requests(employee_id, effective_from)
  WHERE status IN ('pending','approved');

CREATE INDEX IF NOT EXISTS idx_rest_day_requests_status
  ON rest_day_requests(status, effective_from);

-- المشرف العام اللي غيّر اليوم بيتسجل (مين، امتى) — الطلب نفسه لصاحبه.
ALTER TABLE rest_day_requests ADD COLUMN changed_by_user_id TEXT REFERENCES users(id);
ALTER TABLE rest_day_requests ADD COLUMN changed_at TEXT;

-- مفتاح طلب الراحة لنفسه (زي `expenses.request.own`)، ومفتاح الاعتماد موجود من 0053.
INSERT OR IGNORE INTO permissions(key, section, label_ar, is_sensitive)
VALUES ('leaves.request.own', 'leaves', 'يطلب راحة أسبوعية لنفسه', 0);

INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-ops', 'leaves.request.own'),
  ('role-employee', 'leaves.request.own');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0055', 'leave-requests', 'migration');

-- 0051_approval_requests.sql — طلبات موافقة مدير التشغيل (الجزء ٤).
--
-- القاعدة (مواصفة الأدوار، ١٩ ديسمبر ٢٠٢٦): كل فعل يعمله المشرف العام بيروح لـops للموافقة
-- ويظهر له «جاري المراجعة». ops يقدر يفتح للمشرف مفتاح تجاوز **لكل نوع لوحده**، والأنواع
-- الستة بالتحديد: مصاريف، راحة أسبوعية، بصمات تحت المراجعة، ورديات إضافية، تغيير وقت العمل،
-- نقل بين المواقع. اعتماد ops وحده كافي ونهائي، وممنوع حد يعتمد طلبه هو، والمرفوض يفضل مرفوض.
--
-- الطلبات في جدول منفصل عن `audit_log` (اللي بيسجل الأحداث مش حالات الطلبات).

CREATE TABLE IF NOT EXISTS approval_requests (
  id                   TEXT PRIMARY KEY,
  kind                 TEXT NOT NULL CHECK (kind IN (
                         'expenses','weekly_leave','attendance_review','extra_shifts',
                         'work_time_change','site_transfer')),
  status               TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','rejected')),
  requested_by_user_id TEXT NOT NULL REFERENCES users(id),
  requested_by_role    TEXT NOT NULL,
  target_employee_id   TEXT REFERENCES employees(id),
  payload_json         TEXT NOT NULL,
  decided_by_user_id   TEXT REFERENCES users(id),
  decided_at           TEXT,
  decision_reason      TEXT,
  applied              INTEGER NOT NULL DEFAULT 0 CHECK (applied IN (0,1)),
  created_at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK (status = 'pending' OR decided_by_user_id IS NOT NULL)
);
CREATE INDEX IF NOT EXISTS idx_approval_requests_status ON approval_requests(status, kind);
CREATE INDEX IF NOT EXISTS idx_approval_requests_requester ON approval_requests(requested_by_user_id, created_at);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0051', 'approval-requests', 'migration');

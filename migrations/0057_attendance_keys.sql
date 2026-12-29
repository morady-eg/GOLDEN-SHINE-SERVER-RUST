-- 0057_attendance_keys.sql — الجزء ٤ بند ٣: مفاتيح البصمة وقراءة الحضور الشخصي.
--
-- القاعدة المكتوبة: الموظف بيبصم مرة واحدة في اليوم ويشوف حضوره هو (roles.md، «مفاهيمه
-- الثابتة»). المفتاحان تنفيذ للقاعدة دي، مش قرار جديد.

INSERT OR IGNORE INTO permissions(key, section, label_ar, is_sensitive) VALUES
  ('attendance.checkin', 'attendance', 'يسجل بصمة لنفسه', 0),
  ('attendance.view.own', 'attendance', 'يشوف حضوره هو', 0);

INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-ops', 'attendance.checkin'),
  ('role-ops', 'attendance.view.own'),
  ('role-employee', 'attendance.checkin'),
  ('role-employee', 'attendance.view.own');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0057', 'attendance-keys', 'migration');

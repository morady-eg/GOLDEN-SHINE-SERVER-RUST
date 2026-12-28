-- 0028_roles_deputy_and_hash_floor.sql — ٢٨ ديسمبر ٢٠٢٦
-- ١) الأدوار النهائية أربعة: ops, deputy, gs, employee — والدور gm بيتشال (قرار ١٤–١٦ و٣٠).
-- ٢) أرضية تكرارات الهاش بقت ١٠٠٠ بدل ١٠٠٠٠، لأن الخطة المجانية حدها ١٠ مللي CPU
--    والقياس اختار ٥٠٠٠ تكرار (docs/decisions/2026-12-28-password-hashing.md).
-- البداية نضيفة ومفيش مستخدمين، فإعادة بناء الجدولين آمنة.

CREATE TABLE roles_v2 (
  id        TEXT PRIMARY KEY,
  code      TEXT NOT NULL UNIQUE CHECK (code IN ('ops','deputy','gs','employee')),
  label_ar  TEXT NOT NULL,
  rank      INTEGER NOT NULL UNIQUE,
  is_system INTEGER NOT NULL DEFAULT 1 CHECK (is_system IN (0,1))
);

INSERT INTO roles_v2 (id, code, label_ar, rank, is_system)
SELECT id,
       CASE code WHEN 'gm' THEN 'deputy' ELSE code END,
       CASE code WHEN 'gm' THEN 'نائب المدير العام (مدير الحسابات)' ELSE label_ar END,
       rank,
       is_system
FROM roles;

CREATE TABLE role_permissions_v2 (
  role_id        TEXT NOT NULL REFERENCES roles_v2(id),
  permission_key TEXT NOT NULL REFERENCES permissions(key),
  PRIMARY KEY (role_id, permission_key)
);

INSERT INTO role_permissions_v2 (role_id, permission_key)
SELECT role_id, permission_key FROM role_permissions;

DROP TABLE role_permissions;

DROP TABLE roles;

ALTER TABLE roles_v2 RENAME TO roles;

ALTER TABLE role_permissions_v2 RENAME TO role_permissions;

CREATE INDEX IF NOT EXISTS idx_role_permissions_role ON role_permissions(role_id);

CREATE TABLE users_v2 (
  id                  TEXT PRIMARY KEY CHECK (length(id) = 36),
  mobile              TEXT NOT NULL UNIQUE CHECK (mobile GLOB '[0-9]*' AND length(mobile) BETWEEN 9 AND 15),
  role_id             TEXT NOT NULL REFERENCES roles(id),
  employee_id         TEXT,
  password_hash       TEXT NOT NULL CHECK (length(password_hash) >= 32),
  password_salt       TEXT NOT NULL CHECK (length(password_salt) >= 16),
  password_algo       TEXT NOT NULL DEFAULT 'pbkdf2-sha256',
  password_iterations INTEGER NOT NULL CHECK (password_iterations >= 1000),
  must_change         INTEGER NOT NULL DEFAULT 1 CHECK (must_change IN (0,1)),
  status              TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','blocked','disabled')),
  blocked_at          TEXT,
  blocked_reason      TEXT,
  blocked_by_user_id  TEXT,
  last_login_at       TEXT,
  created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT INTO users_v2 (id, mobile, role_id, employee_id, password_hash, password_salt,
                      password_algo, password_iterations, must_change, status,
                      blocked_at, blocked_reason, blocked_by_user_id, last_login_at,
                      created_at, updated_at)
SELECT id, mobile, role_id, employee_id, password_hash, password_salt,
       password_algo, password_iterations, must_change, status,
       blocked_at, blocked_reason, blocked_by_user_id, last_login_at,
       created_at, updated_at
FROM users;

DROP TABLE users;

ALTER TABLE users_v2 RENAME TO users;

CREATE INDEX IF NOT EXISTS idx_users_role ON users(role_id);
CREATE INDEX IF NOT EXISTS idx_users_employee ON users(employee_id);

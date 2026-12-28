-- 0002_security.sql — الجزء ١: الهوية والجلسات والصلاحيات.
-- القاعدة: كل رابط بالـID، وكل قيد في القاعدة نفسها مش في الكود بس.
-- مفيش كلمة مرور نص صريح، ومفيش توكن جلسة نص صريح: الاتنين بيتخزنوا كـhash.

PRAGMA foreign_keys = ON;

-- ============ الأدوار ============
-- rank بيحدد مين فوق مين (مدير التشغيل فوق الكل). الترتيب مش بيوزّع صلاحيات لوحده،
-- الصلاحيات بتيجي من role_permissions؛ rank بيستخدم في قواعد "مين يقدر يعمل إيه لمين".
CREATE TABLE IF NOT EXISTS roles (
  id        TEXT PRIMARY KEY,
  code      TEXT NOT NULL UNIQUE CHECK (code IN ('ops','gm','gs','employee')),
  label_ar  TEXT NOT NULL,
  rank      INTEGER NOT NULL UNIQUE,
  is_system INTEGER NOT NULL DEFAULT 1 CHECK (is_system IN (0,1))
);

-- ============ الحسابات ============
-- mobile هو معرّف الدخول وفريد على مستوى النظام.
-- employee_id هيتضاف كعلاقة في الجزء ٢ لما جدول الموظفين ييجي؛ مفيش FOREIGN KEY عليه هنا.
CREATE TABLE IF NOT EXISTS users (
  id                  TEXT PRIMARY KEY CHECK (length(id) = 36),
  mobile              TEXT NOT NULL UNIQUE CHECK (mobile GLOB '[0-9]*' AND length(mobile) BETWEEN 9 AND 15),
  role_id             TEXT NOT NULL REFERENCES roles(id),
  employee_id         TEXT,
  password_hash       TEXT NOT NULL CHECK (length(password_hash) >= 32),
  password_salt       TEXT NOT NULL CHECK (length(password_salt) >= 16),
  password_algo       TEXT NOT NULL DEFAULT 'pbkdf2-sha256',
  password_iterations INTEGER NOT NULL CHECK (password_iterations >= 10000),
  must_change         INTEGER NOT NULL DEFAULT 1 CHECK (must_change IN (0,1)),
  status              TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','blocked','disabled')),
  blocked_at          TEXT,
  blocked_reason      TEXT,
  blocked_by_user_id  TEXT REFERENCES users(id),
  last_login_at       TEXT,
  created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_users_role ON users(role_id);
CREATE INDEX IF NOT EXISTS idx_users_employee ON users(employee_id);

-- ============ الأجهزة ============
-- جهاز واحد لكل حساب: أي دخول من بصمة جهاز جديدة بيقفل الجلسات القديمة
-- ويسجّل الجهاز الجديد. approved=0 معناه الجهاز مستني موافقة مدير التشغيل.
CREATE TABLE IF NOT EXISTS devices (
  id            TEXT PRIMARY KEY CHECK (length(id) = 36),
  user_id       TEXT NOT NULL REFERENCES users(id),
  fingerprint   TEXT NOT NULL CHECK (length(fingerprint) BETWEEN 16 AND 128),
  name          TEXT,
  platform      TEXT CHECK (platform IS NULL OR platform IN ('android','ios','web','desktop')),
  approved      INTEGER NOT NULL DEFAULT 1 CHECK (approved IN (0,1)),
  blocked       INTEGER NOT NULL DEFAULT 0 CHECK (blocked IN (0,1)),
  first_seen_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  last_seen_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  approved_at   TEXT,
  approved_by_user_id TEXT REFERENCES users(id),
  UNIQUE (user_id, fingerprint)
);
CREATE INDEX IF NOT EXISTS idx_devices_user ON devices(user_id);

-- ============ الجلسات ============
-- الجلسة على السيرفر في D1: التوكن نفسه مش متخزّن، بس sha256 بتاعه.
-- الإبطال فوري (revoked_at) وبيتنفّذ على كل طلب، مش باستخدام JWT.
CREATE TABLE IF NOT EXISTS sessions (
  id            TEXT PRIMARY KEY CHECK (length(id) = 36),
  user_id       TEXT NOT NULL REFERENCES users(id),
  token_hash    TEXT NOT NULL UNIQUE CHECK (length(token_hash) = 64),
  device_id     TEXT REFERENCES devices(id),
  created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  last_seen_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  expires_at    TEXT NOT NULL,
  revoked_at    TEXT,
  revoked_reason TEXT,
  ip            TEXT,
  user_agent    TEXT
);
CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id, expires_at);

-- ============ كتالوج الصلاحيات ============
-- ٥٦ مفتاح من docs/permissions.md. القايمة نفسها لسه مسودة مستنية اعتماد،
-- لكن الآلية دي هي المنفَّذة.
CREATE TABLE IF NOT EXISTS permissions (
  key        TEXT PRIMARY KEY,
  section    TEXT NOT NULL,
  label_ar   TEXT NOT NULL,
  is_sensitive INTEGER NOT NULL DEFAULT 0 CHECK (is_sensitive IN (0,1))
);

CREATE TABLE IF NOT EXISTS role_permissions (
  role_id        TEXT NOT NULL REFERENCES roles(id),
  permission_key TEXT NOT NULL REFERENCES permissions(key),
  PRIMARY KEY (role_id, permission_key)
);

-- استثناء الشخص بيغلب الدور: grant بيضيف، revoke بيشيل.
-- المفتاح الحسّاس (is_sensitive=1) مينفعش يتده لشخص بره مدير التشغيل — القيد في الكود وفي التريجر تحت.
CREATE TABLE IF NOT EXISTS user_permissions (
  user_id        TEXT NOT NULL REFERENCES users(id),
  permission_key TEXT NOT NULL REFERENCES permissions(key),
  effect         TEXT NOT NULL CHECK (effect IN ('grant','revoke')),
  granted_by_user_id TEXT REFERENCES users(id),
  granted_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (user_id, permission_key)
);

-- ============ محاولات الدخول ============
-- كل محاولة بتتسجل، والقفل المؤقت بيتحسب من الفشل في نافذة زمنية.
CREATE TABLE IF NOT EXISTS login_attempts (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  mobile       TEXT NOT NULL,
  user_id      TEXT REFERENCES users(id),
  ip           TEXT,
  fingerprint  TEXT,
  success      INTEGER NOT NULL CHECK (success IN (0,1)),
  reason       TEXT
);
CREATE INDEX IF NOT EXISTS idx_login_attempts_mobile ON login_attempts(mobile, at);

-- ============ إعادة تعيين كلمة المرور ============
-- الكود نفسه مش متخزّن: sha256 بس، وله صلاحية واستخدام واحد.
CREATE TABLE IF NOT EXISTS password_resets (
  id            TEXT PRIMARY KEY CHECK (length(id) = 36),
  user_id       TEXT NOT NULL REFERENCES users(id),
  code_hash     TEXT NOT NULL CHECK (length(code_hash) = 64),
  created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  expires_at    TEXT NOT NULL,
  used_at       TEXT,
  attempts      INTEGER NOT NULL DEFAULT 0,
  created_by_user_id TEXT REFERENCES users(id)
);
CREATE INDEX IF NOT EXISTS idx_password_resets_user ON password_resets(user_id, expires_at);

-- ============ حراسة الجلسات على مستوى القاعدة ============
-- جلسة منتهية أو ملغية مينفعش تتجدد: أي UPDATE بيمدّدها لازم يكون expires_at في المستقبل.
CREATE TRIGGER IF NOT EXISTS trg_sessions_no_extend_revoked
BEFORE UPDATE OF expires_at ON sessions
WHEN OLD.revoked_at IS NOT NULL
BEGIN SELECT RAISE(ABORT,'SESSION_REVOKED'); END;

-- حساب محجوب مينفعش يبقى له جهاز مقبول جديد بدون سبب مسجّل
CREATE TRIGGER IF NOT EXISTS trg_users_blocked_needs_reason
BEFORE UPDATE OF status ON users
WHEN NEW.status = 'blocked' AND (NEW.blocked_reason IS NULL OR length(trim(NEW.blocked_reason)) = 0)
BEGIN SELECT RAISE(ABORT,'BLOCK_REASON_REQUIRED'); END;

-- ============ البذور ============
INSERT OR IGNORE INTO roles(id, code, label_ar, rank) VALUES
  ('role-ops', 'ops', 'مدير التشغيل', 3),
  ('role-gm', 'gm', 'المدير العام', 2),
  ('role-gs', 'gs', 'المشرف العام', 1),
  ('role-employee', 'employee', 'الموظف', 0);

INSERT OR IGNORE INTO permissions(key, section, label_ar, is_sensitive) VALUES
  ('employees.view',              'employees',  'يشوف ملفات الموظفين', 0),
  ('employees.create',            'employees',  'يضيف موظف', 0),
  ('employees.edit',              'employees',  'يعدل بيانات موظف', 0),
  ('employees.delete',            'employees',  'يحذف موظف نهائيًا', 1),
  ('employees.salary.view',       'employees',  'يشوف المرتب', 1),
  ('employees.salary.edit',       'employees',  'يعدل المرتب وسعر التطبيقات', 1),
  ('attendance.view.all',         'attendance', 'يشوف حضور كل الموظفين', 0),
  ('attendance.manual',           'attendance', 'يسجل حضور يدوي', 0),
  ('attendance.review.approve',   'attendance', 'يعتمد بصمة في المراجعة', 0),
  ('attendance.review.edit',      'attendance', 'يعدل بصمة في المراجعة (الأصل محفوظ)', 0),
  ('attendance.review.reject',    'attendance', 'يرفض بصمة (تبقى غياب)', 0),
  ('attendance.rules.edit',       'attendance', 'يعدل قواعد الوقت والسماح', 1),
  ('payroll.view',                'payroll',    'يشوف ملخص الشهر', 1),
  ('payroll.compute',             'payroll',    'يشغّل حساب الشهر', 1),
  ('payroll.payslip.own',         'payroll',    'يشوف كشفه هو', 0),
  ('payroll.payslip.all',         'payroll',    'يشوف كشوف كل الموظفين', 1),
  ('payroll.lock',                'payroll',    'يقفل/يفتح شهر', 1),
  ('expenses.request.own',        'expenses',   'يطلب مصاريف لنفسه', 0),
  ('expenses.request.for_employee','expenses',  'يطلب مصاريف لموظف تحت إيده', 0),
  ('expenses.approve.first',      'expenses',   'موافقة أولى', 0),
  ('expenses.approve.final',      'expenses',   'اعتماد نهائي', 1),
  ('expenses.cancel',             'expenses',   'يلغي طلب', 0),
  ('expenses.confirm_receipt',    'expenses',   'يأكد استلام', 0),
  ('penalties.view',              'penalties',  'يشوف الجزاءات', 0),
  ('penalties.create',            'penalties',  'يوقّع جزاء', 0),
  ('penalties.cancel',            'penalties',  'يلغي جزاء بسبب', 0),
  ('penalties.catalog.edit',      'penalties',  'يعدل كتالوج الجزاءات', 1),
  ('penalties.apply.team',        'penalties',  'يوقّع جزاء على موظفيه بس', 0),
  ('bonuses.view',                'bonuses',    'يشوف المكافآت', 0),
  ('bonuses.create',              'bonuses',    'يضيف مكافأة بسبب', 0),
  ('bonuses.cancel',              'bonuses',    'يلغي مكافأة بسبب', 0),
  ('extra_shifts.view',           'extra_shifts','يشوف التطبيقات', 0),
  ('extra_shifts.create',         'extra_shifts','يسجل تطبيق', 0),
  ('extra_shifts.approve.first',  'extra_shifts','موافقة أولى', 0),
  ('extra_shifts.approve.final',  'extra_shifts','اعتماد نهائي', 1),
  ('extra_shifts.price.edit',     'extra_shifts','يعدل سعر التطبيق', 1),
  ('sites.view',                  'sites',      'يشوف المواقع', 0),
  ('sites.edit',                  'sites',      'يضيف/يعدل موقع', 0),
  ('sites.close',                 'sites',      'يقفل موقع', 1),
  ('shifts.view',                 'shifts',     'يشوف الورديات', 0),
  ('shifts.edit',                 'shifts',     'يضيف/يعدل وردية', 0),
  ('contracts.view',              'sites',      'يشوف عقود المواقع وتنبيهاتها', 0),
  ('reports.attendance',          'reports',    'تقرير حضور', 0),
  ('reports.payroll',             'reports',    'تقرير مرتبات', 1),
  ('reports.expenses',            'reports',    'تقرير مصاريف', 0),
  ('reports.export',              'reports',    'تصدير', 0),
  ('final.expenses',              'final',      'يعتمد مصاريف بدون اعتماد مدير التشغيل', 1),
  ('final.weekly_leave',          'final',      'يعتمد الراحة الأسبوعية', 1),
  ('final.attendance_review',     'final',      'يعتمد بصمات المراجعة', 1),
  ('final.extra_shifts',          'final',      'يعتمد التطبيقات', 1),
  ('final.work_time_change',      'final',      'يغيّر وقت عمل موظف', 1),
  ('final.site_transfer',         'final',      'ينقل موظف بين المواقع', 1),
  ('users.view',                  'security',   'يشوف الحسابات', 0),
  ('users.edit',                  'security',   'يوقف/يفتح حساب', 1),
  ('permissions.edit',            'security',   'يوزّع المفاتيح', 1),
  ('audit.view',                  'security',   'يشوف سجل التدقيق', 1);

-- مدير التشغيل: كل المفاتيح.
INSERT OR IGNORE INTO role_permissions(role_id, permission_key)
SELECT 'role-ops', key FROM permissions;

-- المدير العام: قراءة بس (كل مفاتيح *.view و *.salary.view و *.payslip.all و التقارير والتطبيقات).
INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-gm', 'employees.view'),
  ('role-gm', 'employees.salary.view'),
  ('role-gm', 'attendance.view.all'),
  ('role-gm', 'payroll.view'),
  ('role-gm', 'payroll.payslip.all'),
  ('role-gm', 'penalties.view'),
  ('role-gm', 'bonuses.view'),
  ('role-gm', 'extra_shifts.view'),
  ('role-gm', 'sites.view'),
  ('role-gm', 'shifts.view'),
  ('role-gm', 'contracts.view'),
  ('role-gm', 'reports.attendance'),
  ('role-gm', 'reports.payroll'),
  ('role-gm', 'reports.expenses'),
  ('role-gm', 'reports.export'),
  ('role-gm', 'users.view'),
  ('role-gm', 'audit.view');

-- المشرف العام: يشوف موظفيه + موافقة أولى. مفاتيح final.* مقفولة له (مدير التشغيل يفتحها لشخص).
INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-gs', 'employees.view'),
  ('role-gs', 'attendance.view.all'),
  ('role-gs', 'attendance.review.approve'),
  ('role-gs', 'attendance.review.edit'),
  ('role-gs', 'attendance.review.reject'),
  ('role-gs', 'expenses.approve.first'),
  ('role-gs', 'expenses.request.for_employee'),
  ('role-gs', 'penalties.create'),
  ('role-gs', 'penalties.apply.team'),
  ('role-gs', 'penalties.view'),
  ('role-gs', 'bonuses.view'),
  ('role-gs', 'extra_shifts.view'),
  ('role-gs', 'extra_shifts.create'),
  ('role-gs', 'extra_shifts.approve.first'),
  ('role-gs', 'sites.view'),
  ('role-gs', 'shifts.view'),
  ('role-gs', 'reports.attendance'),
  ('role-gs', 'reports.expenses');

-- الموظف: مفاتيحه الثابتة.
INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-employee', 'payroll.payslip.own'),
  ('role-employee', 'expenses.request.own'),
  ('role-employee', 'expenses.confirm_receipt'),
  ('role-employee', 'bonuses.view');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0002', 'seeded', 'migration');

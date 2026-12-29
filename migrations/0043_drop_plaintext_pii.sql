-- 0043_drop_plaintext_pii.sql — ٢٩ ديسمبر ٢٠٢٦
-- شيل الأعمدة النصّية نهائيًا: `users.mobile`، `employees.mobile`، `employees.national_id`،
-- `system_bootstrap.mobile`. بعد كده مفيش PII نص عادي في القاعدة خالص.
--
-- الأعمدة التلاتة الأولى عليها قيد UNIQUE، وD1 بيرفض `ALTER TABLE … DROP COLUMN` عليهم
-- («cannot drop UNIQUE column»)، فالشيل محتاج إعادة بناء الجدول. وإعادة البناء مستحيلة
-- على قاعدة فيها صفوف في الجداول اللي بتشاور على `users`/`employees`: D1 بيفعّل المفاتيح
-- الأجنبية دايماً، و`DROP TABLE` بيفشل بـFOREIGN KEY constraint failed — اتجرّب
-- بـ`defer_foreign_keys`، وجوه `db.batch()`، وبـ`PRAGMA foreign_keys = off`؛
-- و`PRAGMA writable_schema` مرفوض (`not authorized`).
--
-- فالملف ده بيشتغل على **قاعدة جديدة** (اللي الترحيلات بتتبني عليها من الأول، ومفيش
-- صفوف أطفال بعد). أما قاعدة فيها بيانات فبتتعالج بنافذة صيانة بسكربت
-- `scripts/rebuild-pii-columns.py`: بيصدّر، بيعيد بناء نفس الجداول بنفس الشكل،
-- بيسجّل الترحيل ده، وبعدين بيستورد. الخطوات ووقت الوقفة في docs/review/part-02-packet.md.

-- ١) حارس: مفيش صف لسه من غير تشفير/بصمة. لو فيه، الترحيل بيقف هنا قبل أي تغيير.
CREATE TABLE IF NOT EXISTS migration_guards (
  name  TEXT PRIMARY KEY,
  value INTEGER NOT NULL CHECK (value = 0)
);
INSERT INTO migration_guards (name, value)
SELECT 'users_without_pii_encryption', count(*) FROM users
 WHERE mobile_enc IS NULL OR mobile_hash IS NULL;
INSERT INTO migration_guards (name, value)
SELECT 'employees_without_pii_encryption', count(*) FROM employees
 WHERE mobile_enc IS NULL OR mobile_hash IS NULL
    OR national_id_enc IS NULL OR national_id_hash IS NULL;
DROP TABLE migration_guards;

-- ٢) إعادة بناء `users` بدون `mobile`.
-- الـtrigger بتاع التأسيس بيقرأ `users`، فلازم يتشال قبل حذف الجدول ويتعاد بعدين.
DROP TRIGGER IF EXISTS system_bootstrap_create_user;
DROP TABLE IF EXISTS users_new;
CREATE TABLE users_new (
  id                  TEXT PRIMARY KEY CHECK (length(id) = 36),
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
  updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  mobile_enc          TEXT,
  mobile_hash         TEXT,
  status_op_id        TEXT,
  -- التشفير والبصمة بيتبعتوا مع بعض دايمًا: صف فيه واحد منهم بس = صف ناقص.
  CHECK ((mobile_enc IS NULL) = (mobile_hash IS NULL))
);

INSERT INTO users_new (id, role_id, employee_id, password_hash, password_salt, password_algo,
                       password_iterations, must_change, status, blocked_at, blocked_reason,
                       blocked_by_user_id, last_login_at, created_at, updated_at,
                       mobile_enc, mobile_hash, status_op_id)
SELECT id, role_id, employee_id, password_hash, password_salt, password_algo,
       password_iterations, must_change, status, blocked_at, blocked_reason,
       blocked_by_user_id, last_login_at, created_at, updated_at,
       mobile_enc, mobile_hash, status_op_id
FROM users;

DROP TABLE users;
ALTER TABLE users_new RENAME TO users;

CREATE INDEX IF NOT EXISTS idx_users_role ON users(role_id);
CREATE INDEX IF NOT EXISTS idx_users_employee ON users(employee_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_users_mobile_hash ON users(mobile_hash);

CREATE TRIGGER IF NOT EXISTS trg_users_blocked_needs_reason
BEFORE UPDATE OF status ON users
WHEN NEW.status = 'blocked' AND (NEW.blocked_reason IS NULL OR length(trim(NEW.blocked_reason)) = 0)
BEGIN SELECT RAISE(ABORT,'BLOCK_REASON_REQUIRED'); END;

-- ٣) إعادة بناء `employees` بدون `mobile` و`national_id`.
DROP TABLE IF EXISTS employees_new;
CREATE TABLE employees_new (
  id               TEXT PRIMARY KEY,
  code             TEXT NOT NULL UNIQUE CHECK (length(code) = 4 AND code NOT GLOB '*[^0-9]*'),
  name_ar          TEXT NOT NULL CHECK (length(name_ar) BETWEEN 3 AND 80),
  job_id           TEXT NOT NULL REFERENCES job_titles(id),
  department       TEXT NOT NULL,
  site_id          TEXT REFERENCES sites(id),
  shift_id         TEXT NOT NULL REFERENCES shifts(id),
  supervisor_id    TEXT REFERENCES employees(id),
  weekly_off_day   INTEGER CHECK (weekly_off_day IS NULL OR weekly_off_day BETWEEN 0 AND 6),
  photo_key        TEXT,
  status           TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','suspended','left')),
  hired_at         TEXT NOT NULL,
  left_at          TEXT,
  created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  national_id_enc  TEXT,
  national_id_hash TEXT,
  mobile_enc       TEXT,
  mobile_hash      TEXT,
  CHECK ((mobile_enc IS NULL) = (mobile_hash IS NULL)),
  CHECK ((national_id_enc IS NULL) = (national_id_hash IS NULL)),
  CHECK (supervisor_id IS NULL OR supervisor_id <> id),
  CHECK (status <> 'left' OR left_at IS NOT NULL)
);

INSERT INTO employees_new (id, code, name_ar, job_id, department, site_id, shift_id,
                           supervisor_id, weekly_off_day, photo_key, status, hired_at, left_at,
                           created_at, updated_at, national_id_enc, national_id_hash,
                           mobile_enc, mobile_hash)
SELECT id, code, name_ar, job_id, department, site_id, shift_id,
       supervisor_id, weekly_off_day, photo_key, status, hired_at, left_at,
       created_at, updated_at, national_id_enc, national_id_hash,
       mobile_enc, mobile_hash
FROM employees;

DROP TABLE employees;
ALTER TABLE employees_new RENAME TO employees;

CREATE INDEX IF NOT EXISTS idx_employees_site ON employees(site_id);
CREATE INDEX IF NOT EXISTS idx_employees_shift ON employees(shift_id);
CREATE INDEX IF NOT EXISTS idx_employees_status ON employees(status);
CREATE INDEX IF NOT EXISTS idx_employees_supervisor ON employees(supervisor_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_national_id_hash ON employees(national_id_hash);
CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_mobile_hash ON employees(mobile_hash);

CREATE TRIGGER IF NOT EXISTS trg_employees_hired_insert
BEFORE INSERT ON employees
WHEN NOT (
  (length(NEW.hired_at) = 10 AND date(NEW.hired_at) IS NEW.hired_at)
  OR (
    length(NEW.hired_at) >= 16
    AND substr(NEW.hired_at, 11, 1) = 'T'
    AND substr(NEW.hired_at, 14, 1) = ':'
    AND date(substr(NEW.hired_at, 1, 10)) IS substr(NEW.hired_at, 1, 10)
    AND (length(NEW.hired_at) = 16 OR substr(NEW.hired_at, 17, 1) IN (':', '.', 'Z', '+', '-'))
  )
)
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

CREATE TRIGGER IF NOT EXISTS trg_employees_hired_update
BEFORE UPDATE OF hired_at ON employees
WHEN NOT (
  (length(NEW.hired_at) = 10 AND date(NEW.hired_at) IS NEW.hired_at)
  OR (
    length(NEW.hired_at) >= 16
    AND substr(NEW.hired_at, 11, 1) = 'T'
    AND substr(NEW.hired_at, 14, 1) = ':'
    AND date(substr(NEW.hired_at, 1, 10)) IS substr(NEW.hired_at, 1, 10)
    AND (length(NEW.hired_at) = 16 OR substr(NEW.hired_at, 17, 1) IN (':', '.', 'Z', '+', '-'))
  )
)
BEGIN
  SELECT RAISE(ABORT, 'BAD_HIRED_AT');
END;

CREATE TRIGGER IF NOT EXISTS trg_employees_clear_supervisor_sites
AFTER DELETE ON employees
BEGIN
  DELETE FROM site_supervisors WHERE employee_id = OLD.id;
END;

-- ٤) `system_bootstrap.mobile` مش عليه UNIQUE ولا بيشاور عليه حد، فبيتشال مباشرة.
ALTER TABLE system_bootstrap DROP COLUMN mobile;

-- والـtrigger بيعمل المستخدم من غير الرقم: الرقم الحقيقي بيتشفّر في `mobile_enc`
-- وبيتكتب في نفس المعاملة (كود التأسيس).
DROP TRIGGER IF EXISTS system_bootstrap_create_user;
CREATE TRIGGER system_bootstrap_create_user
AFTER INSERT ON system_bootstrap
BEGIN
  INSERT INTO users (id, role_id, employee_id, password_hash, password_salt,
                     password_algo, password_iterations, must_change, status)
  VALUES (NEW.user_id, 'role-ops', NULL, NEW.password_hash, NEW.password_salt,
          'pbkdf2-sha256', NEW.iterations, 0, 'active');
END;

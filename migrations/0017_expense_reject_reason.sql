-- 0017_expense_reject_reason.sql — الرفض مايقفلش اليوم، وسبب الرفض على الصف نفسه.
--
-- قرار صاحب النظام (٢٨ ديسمبر ٢٠٢٦):
-- - الموظف اللي طلبه اترفض أو اتلغى يقدر يعيد الطلب نفس اليوم.
-- - سبب الرفض بيتخزن في عمود reject_reason، والإلغاء مايمسحوش.

ALTER TABLE expenses ADD COLUMN reject_reason TEXT;
ALTER TABLE extra_shifts ADD COLUMN reject_reason TEXT;

-- إعادة بناء الجدولين من غير القيد الفريد القديم، وبعدها قيد جزئي بيستثني المرفوض والملغي
PRAGMA defer_foreign_keys = on;

CREATE TABLE expenses_new (
  id              TEXT PRIMARY KEY,
  employee_id     TEXT NOT NULL REFERENCES employees(id),
  amount_piasters INTEGER NOT NULL CHECK (amount_piasters > 0),
  description     TEXT NOT NULL,
  work_date       TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending','first_approved','approved','rejected','cancelled')),
  first_approved_by_user_id TEXT REFERENCES users(id),
  first_approved_at TEXT,
  approved_by_user_id TEXT REFERENCES users(id),
  approved_at     TEXT,
  cancelled_by_user_id TEXT REFERENCES users(id),
  cancelled_at    TEXT,
  cancel_reason   TEXT,
  reject_reason   TEXT,
  requested_by_user_id TEXT REFERENCES users(id),
  created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT INTO expenses_new (id, employee_id, amount_piasters, description, work_date, status,
                          first_approved_by_user_id, first_approved_at, approved_by_user_id, approved_at,
                          cancelled_by_user_id, cancelled_at, cancel_reason, reject_reason,
                          requested_by_user_id, created_at)
SELECT id, employee_id, amount_piasters, description, work_date, status,
       first_approved_by_user_id, first_approved_at, approved_by_user_id, approved_at,
       cancelled_by_user_id, cancelled_at, cancel_reason, reject_reason,
       requested_by_user_id, created_at
  FROM expenses;

DROP TABLE expenses;
ALTER TABLE expenses_new RENAME TO expenses;

CREATE UNIQUE INDEX IF NOT EXISTS ux_expenses_active_day
  ON expenses(employee_id, work_date) WHERE status NOT IN ('rejected','cancelled');
CREATE INDEX IF NOT EXISTS idx_expenses_employee ON expenses(employee_id, work_date);
CREATE INDEX IF NOT EXISTS idx_expenses_status ON expenses(status, work_date);

CREATE TABLE extra_shifts_new (
  id              TEXT PRIMARY KEY,
  employee_id     TEXT NOT NULL REFERENCES employees(id),
  site_id         TEXT REFERENCES sites(id),
  work_date       TEXT NOT NULL,
  price_piasters  INTEGER NOT NULL CHECK (price_piasters >= 0),
  status          TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending','first_approved','approved','rejected','cancelled')),
  first_approved_by_user_id TEXT REFERENCES users(id),
  first_approved_at TEXT,
  approved_by_user_id TEXT REFERENCES users(id),
  approved_at     TEXT,
  price_updated_by_user_id TEXT REFERENCES users(id),
  price_updated_at TEXT,
  reject_reason   TEXT,
  created_by_user_id TEXT REFERENCES users(id),
  created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT INTO extra_shifts_new (id, employee_id, site_id, work_date, price_piasters, status,
                              first_approved_by_user_id, first_approved_at, approved_by_user_id, approved_at,
                              price_updated_by_user_id, price_updated_at, reject_reason,
                              created_by_user_id, created_at)
SELECT id, employee_id, site_id, work_date, price_piasters, status,
       first_approved_by_user_id, first_approved_at, approved_by_user_id, approved_at,
       price_updated_by_user_id, price_updated_at, reject_reason,
       created_by_user_id, created_at
  FROM extra_shifts;

DROP TABLE extra_shifts;
ALTER TABLE extra_shifts_new RENAME TO extra_shifts;

CREATE UNIQUE INDEX IF NOT EXISTS ux_extra_shifts_active_day
  ON extra_shifts(employee_id, work_date) WHERE status NOT IN ('rejected','cancelled');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0017', 'expense-reject-reason', 'migration');

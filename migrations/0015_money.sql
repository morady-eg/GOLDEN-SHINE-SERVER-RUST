-- 0015_money.sql — الحركات المالية (الجزء ٥): مصاريف، جزاءات، مكافآت، تطبيقات.
--
-- قواعد صاحب النظام (٢٨ ديسمبر ٢٠٢٦):
-- - كل الفلوس بالقروش (عدد صحيح)، ومربوطة بالموظف مش بالموقع.
-- - مفيش صف بيتحذف: الإلغاء بحالة وسبب، والمكافأة ما بتتمسحش أبدًا.
-- - المصاريف: الموظف يطلب، المشرف موافقة أولى، مدير التشغيل اعتماد نهائي، بدون تأكيد استلام.
--   السقف = الأساسي، وبيتحسب على كل اللي اتعمد في نفس الشهر. طلب واحد في اليوم.
-- - الجزاءات: كتالوج، توقيع، منع نفس النوع مرتين لنفس الموظف في نفس اليوم.
-- - التطبيقات: بموقع وسعر، موافقة أولى واعتماد نهائي، وتعديل السعر.

CREATE TABLE IF NOT EXISTS penalty_catalog (
  id             TEXT PRIMARY KEY,
  name_ar        TEXT NOT NULL UNIQUE,
  amount_piasters INTEGER NOT NULL CHECK (amount_piasters >= 0),
  active         INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)),
  created_by_user_id TEXT REFERENCES users(id),
  created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_by_user_id TEXT REFERENCES users(id)
);

CREATE TABLE IF NOT EXISTS penalties (
  id              TEXT PRIMARY KEY,
  employee_id     TEXT NOT NULL REFERENCES employees(id),
  catalog_id      TEXT NOT NULL REFERENCES penalty_catalog(id),
  amount_piasters INTEGER NOT NULL CHECK (amount_piasters >= 0),
  work_date       TEXT NOT NULL,
  reason          TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','cancelled')),
  cancelled_by_user_id TEXT REFERENCES users(id),
  cancelled_at    TEXT,
  cancel_reason   TEXT,
  created_by_user_id TEXT REFERENCES users(id),
  created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, catalog_id, work_date)
);
CREATE INDEX IF NOT EXISTS idx_penalties_employee ON penalties(employee_id, work_date);

CREATE TABLE IF NOT EXISTS bonuses (
  id              TEXT PRIMARY KEY,
  employee_id     TEXT NOT NULL REFERENCES employees(id),
  amount_piasters INTEGER NOT NULL CHECK (amount_piasters > 0),
  work_date       TEXT NOT NULL,
  reason          TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','cancelled')),
  cancelled_by_user_id TEXT REFERENCES users(id),
  cancelled_at    TEXT,
  cancel_reason   TEXT,
  created_by_user_id TEXT REFERENCES users(id),
  created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_bonuses_employee ON bonuses(employee_id, work_date);

CREATE TABLE IF NOT EXISTS expenses (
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
  requested_by_user_id TEXT REFERENCES users(id),
  created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, work_date)
);
CREATE INDEX IF NOT EXISTS idx_expenses_employee ON expenses(employee_id, work_date);
CREATE INDEX IF NOT EXISTS idx_expenses_status ON expenses(status, work_date);

CREATE TABLE IF NOT EXISTS extra_shifts (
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
  created_by_user_id TEXT REFERENCES users(id),
  created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, work_date)
);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0015', 'money-part5', 'migration');

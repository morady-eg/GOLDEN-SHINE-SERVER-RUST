-- 0018_payroll.sql — المرتب وكشف الشهر (الجزء ٦).
--
-- قرارات صاحب النظام (٢٨ ديسمبر ٢٠٢٦): الشهر ٣٠ يوم، اليومية = الأساسي ÷ ٣٠،
-- الصافي ما ينزلش تحت الصفر، الخصومات ما تتجاوزش الأساسي، سقف المصاريف = الأساسي،
-- وممنوع قفل الشهر قبل أول الشهر اللي بعده أو وفيه طلب معلّق، وممنوع تعديل شهر مقفول.

CREATE TABLE IF NOT EXISTS payroll_months (
  month        TEXT PRIMARY KEY,                 -- YYYY-MM
  status       TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','locked')),
  locked_at    TEXT,
  locked_by_user_id TEXT REFERENCES users(id),
  unlocked_at  TEXT,
  unlocked_by_user_id TEXT REFERENCES users(id),
  created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE IF NOT EXISTS payslips (
  id                 TEXT PRIMARY KEY,
  employee_id        TEXT NOT NULL REFERENCES employees(id),
  month              TEXT NOT NULL,
  basic_piasters     INTEGER NOT NULL,
  daily_rate_piasters INTEGER NOT NULL,
  paid_days          INTEGER NOT NULL,
  earned_piasters    INTEGER NOT NULL,
  late_minutes       INTEGER NOT NULL DEFAULT 0,
  late_deduction_piasters INTEGER NOT NULL DEFAULT 0,
  deductions_piasters INTEGER NOT NULL DEFAULT 0,
  additions_piasters INTEGER NOT NULL DEFAULT 0,
  gross_piasters     INTEGER NOT NULL DEFAULT 0,
  net_piasters       INTEGER NOT NULL CHECK (net_piasters >= 0),
  notes_json         TEXT,
  computed_by_user_id TEXT REFERENCES users(id),
  computed_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, month)
);
CREATE INDEX IF NOT EXISTS idx_payslips_month ON payslips(month);

CREATE TABLE IF NOT EXISTS payslip_lines (
  id            TEXT PRIMARY KEY,
  payslip_id    TEXT NOT NULL REFERENCES payslips(id) ON DELETE CASCADE,
  kind          TEXT NOT NULL
                  CHECK (kind IN ('basic_day','late','expense','penalty','bonus','extra_shift','absence','excuse')),
  ref_id        TEXT,
  work_date     TEXT,
  description   TEXT NOT NULL,
  amount_piasters INTEGER NOT NULL,
  direction     TEXT NOT NULL CHECK (direction IN ('addition','deduction'))
);
CREATE INDEX IF NOT EXISTS idx_payslip_lines_payslip ON payslip_lines(payslip_id);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0018', 'payroll-part6', 'migration');

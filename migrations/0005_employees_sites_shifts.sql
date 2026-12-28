-- 0005_employees_sites_shifts.sql — الجزء ٢: الموظفون والمواقع والورديات.
--
-- المصدر: docs/schema.md (الجداول) + docs/rules.md (القواعد المؤكدة) + قواعد صاحب النظام
-- في ملف الموظف والمواقع. مفيش حقل مخترع: أي حقل هنا له قاعدة مكتوبة في docs/rules.md.
--
-- المال بالقرش. الوقت UTC بصيغة ISO-8601. كل ربط بالـID.
-- مؤجل بقرار: العقود (scope.md) — فمفيش أعمدة عقد في sites. ومستندات الموظف مؤجلة
-- (schema.md) — فمفيش جدول مستندات هنا.

-- ============ الوظائف ============
-- الوظيفة بتحدد القسم تلقائيًا (قاعدة ٢١ ديسمبر). القايمة بيانات مش كود،
-- عشان تتعدل من الأدمن بعد ما صاحب النظام يأكدها.
CREATE TABLE IF NOT EXISTS job_titles (
  id         TEXT PRIMARY KEY,
  name_ar    TEXT NOT NULL UNIQUE CHECK (length(name_ar) BETWEEN 2 AND 60),
  department TEXT NOT NULL CHECK (length(department) BETWEEN 2 AND 60),
  active     INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

-- ============ المواقع ============
-- الموقع بيتقفل وما بيتمسحش (قاعدة ٢٠ ديسمبر): مفيش DELETE على الجدول ده في أي مسار.
-- نقطتين على الخريطة كحد أقصى (قاعدة ٢٩ نوفمبر): الأساسية إجبارية والتانية اختيارية.
CREATE TABLE IF NOT EXISTS sites (
  id          TEXT PRIMARY KEY,
  name_ar     TEXT NOT NULL UNIQUE CHECK (length(name_ar) BETWEEN 2 AND 80),
  lat         REAL NOT NULL CHECK (lat BETWEEN -90 AND 90),
  lng         REAL NOT NULL CHECK (lng BETWEEN -180 AND 180),
  second_lat  REAL CHECK (second_lat IS NULL OR second_lat BETWEEN -90 AND 90),
  second_lng  REAL CHECK (second_lng IS NULL OR second_lng BETWEEN -180 AND 180),
  radius_m    INTEGER NOT NULL DEFAULT 150 CHECK (radius_m BETWEEN 50 AND 1000),
  status      TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','closed')),
  closed_at   TEXT,
  closed_reason TEXT,
  created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK ((second_lat IS NULL) = (second_lng IS NULL)),
  CHECK (status = 'active' OR closed_at IS NOT NULL)
);
CREATE INDEX IF NOT EXISTS idx_sites_status ON sites(status);

-- ============ الورديات ============
-- الوردية اسمها ووقت بدايتها ومدتها. البصمة بتتحسب على يوم بداية الوردية (قاعدة ٢٣ ديسمبر)،
-- والوردية اللي بتعدي نص الليل مدتها بتوضح كده.
CREATE TABLE IF NOT EXISTS shifts (
  id           TEXT PRIMARY KEY,
  name_ar      TEXT NOT NULL UNIQUE CHECK (length(name_ar) BETWEEN 2 AND 60),
  start_time   TEXT NOT NULL CHECK (start_time GLOB '[0-2][0-9]:[0-5][0-9]'),
  duration_min INTEGER NOT NULL CHECK (duration_min BETWEEN 60 AND 1440),
  active       INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)),
  created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

-- ربط الموقع بوردياته: الوردية الأولى هي الأساسية لو الموقع له ورديتين (قاعدة ١٥ ديسمبر).
CREATE TABLE IF NOT EXISTS site_shifts (
  site_id    TEXT NOT NULL REFERENCES sites(id),
  shift_id   TEXT NOT NULL REFERENCES shifts(id),
  is_primary INTEGER NOT NULL DEFAULT 0 CHECK (is_primary IN (0,1)),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (site_id, shift_id)
);
CREATE UNIQUE INDEX IF NOT EXISTS ux_site_shifts_primary ON site_shifts(site_id) WHERE is_primary = 1;

-- ============ الموظفون ============
-- كود الموظف ٤ أرقام عشوائي فريد وما بيتغيرش (قاعدة ٢١ ديسمبر).
-- الموبايل والرقم القومي فريدين — مفيش شخص مرتين (قاعدة ملف الموظف).
-- الإدخال اليدوي الإجباري: الاسم، الرقم القومي، الموبايل، الموقع، الوردية. الباقي اختياري.
-- site_id بيبقى NULL لما الموقع يتقفل (قاعدة ٢٠ ديسمبر: موظفينه بيبقوا «بدون موقع»).
CREATE TABLE IF NOT EXISTS employees (
  id             TEXT PRIMARY KEY,
  code           TEXT NOT NULL UNIQUE CHECK (length(code) = 4 AND code NOT GLOB '*[^0-9]*'),
  name_ar        TEXT NOT NULL CHECK (length(name_ar) BETWEEN 3 AND 80),
  national_id    TEXT NOT NULL UNIQUE CHECK (length(national_id) = 14 AND national_id NOT GLOB '*[^0-9]*'),
  mobile         TEXT NOT NULL UNIQUE CHECK (mobile NOT GLOB '*[^0-9]*' AND length(mobile) BETWEEN 9 AND 15),
  job_id         TEXT NOT NULL REFERENCES job_titles(id),
  department     TEXT NOT NULL,
  site_id        TEXT REFERENCES sites(id),
  shift_id       TEXT NOT NULL REFERENCES shifts(id),
  supervisor_id  TEXT REFERENCES employees(id),
  weekly_off_day INTEGER CHECK (weekly_off_day IS NULL OR weekly_off_day BETWEEN 0 AND 6),
  photo_key      TEXT,
  status         TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','suspended','left')),
  hired_at       TEXT NOT NULL,
  left_at        TEXT,
  created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK (supervisor_id IS NULL OR supervisor_id <> id),
  CHECK (status <> 'left' OR left_at IS NOT NULL)
);
CREATE INDEX IF NOT EXISTS idx_employees_site ON employees(site_id);
CREATE INDEX IF NOT EXISTS idx_employees_shift ON employees(shift_id);
CREATE INDEX IF NOT EXISTS idx_employees_status ON employees(status);
CREATE INDEX IF NOT EXISTS idx_employees_supervisor ON employees(supervisor_id);

-- المرتب بتاريخ سريان: تعديل الأساسي أو سعر التطبيقات بيسري من أول الشهر اللي بعده
-- (قاعدة ٢٠ ديسمبر). الصفوف ما بتتعدلش — بنضيف صف جديد بتاريخ سريان جديد.
CREATE TABLE IF NOT EXISTS employee_salaries (
  id                          TEXT PRIMARY KEY,
  employee_id                 TEXT NOT NULL REFERENCES employees(id),
  basic_piasters              INTEGER NOT NULL CHECK (basic_piasters >= 0),
  extra_shift_price_piasters  INTEGER NOT NULL DEFAULT 0 CHECK (extra_shift_price_piasters >= 0),
  effective_from              TEXT NOT NULL CHECK (length(effective_from) = 10),
  created_by_user_id          TEXT REFERENCES users(id),
  created_at                  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, effective_from)
);
CREATE INDEX IF NOT EXISTS idx_employee_salaries_employee ON employee_salaries(employee_id, effective_from);

-- كل تغيير حالة بتاريخه ومين عمله (قاعدة ٢٠ ديسمبر: الإيقاف والرجوع بيسريا من تاريخهم).
CREATE TABLE IF NOT EXISTS employee_status_history (
  id                  TEXT PRIMARY KEY,
  employee_id         TEXT NOT NULL REFERENCES employees(id),
  status              TEXT NOT NULL CHECK (status IN ('active','suspended','left')),
  effective_at        TEXT NOT NULL,
  reason              TEXT,
  changed_by_user_id  TEXT REFERENCES users(id),
  created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_emp_status_history ON employee_status_history(employee_id, effective_at);

-- الوظائف المؤكدة (قاعدة ٢١ ديسمبر). القايمة لسه محتاجة تأكيد نهائي من صاحب النظام،
-- وبتتعدل من الأدمن من غير نشر.
INSERT OR IGNORE INTO job_titles(id, name_ar, department) VALUES
  ('job-gs',      'مشرف عام',          'الإشراف'),
  ('job-marble',  'موظف تلميع رخام',   'التلميع'),
  ('job-glass',   'موظف تنظيف زجاج',   'تنظيف الزجاج');

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0005', 'employees-sites-shifts', 'migration');

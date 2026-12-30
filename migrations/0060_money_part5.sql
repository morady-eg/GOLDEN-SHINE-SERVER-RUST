-- 0060_money_part5.sql — الجزء ٥: المصاريف والتطبيقات والجزاءات والمكافآت والاعتراضات.
--
-- قواعد صاحب النظام (٢٨ ديسمبر ٢٠٢٦، ونطاق الجزء ٥ اللي حسمه في ٣٠ ديسمبر):
-- - كل رقم أو حد بيتعدل من الأدمن = صف في `settings`، ومفيش قيمة ثابتة في الكود.
-- - المصاريف: الموظف لنفسه أو المشرف العام لموظفينه، اعتماد أول للمشرف ونهائي لمدير التشغيل،
--   والمتاح للطلب = الأساسي − أرضية الصافي − الخصومات التانية اللي عليه في الشهر.
-- - الجزاء اللي المشرف بيسجله بيتسجل نشط بس **ما بيتخصمش** غير لما مدير التشغيل يعتمده.
-- - مفيش حذف: كل حركة ليها رقم مرجعي، والإلغاء بسبب، وسطر موافقة لكل خطوة.
-- - الاعتراضات: الموظف يعترض على حركة معتمدة، ومدير التشغيل يقرر.

-- ============ ١) الأرقام اللي بتتحكم في الجزء ٥ ============
INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by, min_value, max_value) VALUES
  ('expenses.daily_limit',             '1',     'int', 'expenses',     'عدد طلبات المصاريف المسموحة للموظف في اليوم',              'ops', '1', '5'),
  ('expenses.edit_window_minutes',     '5',     'int', 'expenses',     'دقايق تعديل أو إلغاء طلب المصاريف قبل أول موافقة',          'ops', '0', '120'),
  ('extra_shift.default_price_piasters','15000','int', 'extra_shifts', 'سعر التطبيق الافتراضي لو سعر ملف الموظف صفر',               'ops', '0', '1000000'),
  ('penalties.max_same_type_per_day',  '1',     'int', 'penalties',    'أقصى عدد جزاءات من نفس النوع لنفس الموظف في نفس اليوم',      'ops', '1', '3');

-- ============ ٢) صلاحيات الاعتراضات ============
INSERT OR IGNORE INTO permissions(key, section, label_ar, is_sensitive) VALUES
  ('objections.create', 'objections', 'يعترض على حركة معتمدة', 0),
  ('objections.view',   'objections', 'يشوف الاعتراضات',        0),
  ('objections.decide', 'objections', 'يقرر في الاعتراض',       1);

INSERT OR IGNORE INTO role_permissions(role_id, permission_key) VALUES
  ('role-employee', 'objections.create'),
  ('role-employee', 'objections.view'),
  ('role-gs',       'objections.view'),
  ('role-ops',      'objections.view'),
  ('role-ops',      'objections.decide'),
  ('role-gm',       'objections.view'); -- نائب المدير العام (الكود deputy والمعرّف role-gm)

-- ============ ٣) الأرقام المرجعية: كل حركة ليها رقم فريد ============
ALTER TABLE expenses ADD COLUMN reference TEXT;
ALTER TABLE extra_shifts ADD COLUMN reference TEXT;
ALTER TABLE penalties ADD COLUMN reference TEXT;
ALTER TABLE bonuses ADD COLUMN reference TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS ux_expenses_reference ON expenses(reference) WHERE reference IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_extra_shifts_reference ON extra_shifts(reference) WHERE reference IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_penalties_reference ON penalties(reference) WHERE reference IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_bonuses_reference ON bonuses(reference) WHERE reference IS NOT NULL;

-- ============ ٤) جزاء المشرف العام: مسجل ونشط، وما بيتخصمش غير باعتماد مدير التشغيل ============
ALTER TABLE penalties ADD COLUMN ops_approval_status TEXT NOT NULL DEFAULT 'not_required'
  CHECK (ops_approval_status IN ('not_required','pending','approved','rejected'));
ALTER TABLE penalties ADD COLUMN ops_approved_by_user_id TEXT REFERENCES users(id);
ALTER TABLE penalties ADD COLUMN ops_approved_at TEXT;
ALTER TABLE penalties ADD COLUMN cancel_requested_by_user_id TEXT REFERENCES users(id);
ALTER TABLE penalties ADD COLUMN cancel_requested_at TEXT;
ALTER TABLE penalties ADD COLUMN cancel_request_reason TEXT;

CREATE INDEX IF NOT EXISTS idx_penalties_ops_approval ON penalties(ops_approval_status, work_date);

-- ============ ٥) كتالوج الجزاءات بالأيام (قرار ٣١: أيام × اليومية وقت التوقيع) ============
-- العمود القديم `amount_piasters` كان مبلغ ثابت، وقرار ٣١ بيثبت المبلغ وقت التوقيع محسوبًا
-- من الأيام. فالمصدر بقى `days_milli` (ألف من اليوم: نص يوم = ٥٠٠)، والمبلغ المحسوب
-- بيتخزن على صف الجزاء نفسه (`penalties.amount_piasters`) وما بيتعادش حسابه.
CREATE TABLE penalty_catalog_v2 (
  id             TEXT PRIMARY KEY,
  name_ar        TEXT NOT NULL UNIQUE,
  days_milli     INTEGER NOT NULL CHECK (days_milli > 0),
  active         INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)),
  created_by_user_id TEXT REFERENCES users(id),
  created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_by_user_id TEXT REFERENCES users(id)
);

-- تحويل البنود القديمة (لو موجودة) من مبلغ لأيام: بنقسم على أعلى أساسي مسجل في الملفات،
-- ولو مفيش أي أساسي بنستخدم ٦٠٠٠ جنيه (الافتراضي اللي اتسجل في ٨ ديسمبر). التحويل محفوظ
-- في ملف مراجعة الجزء ٥.
INSERT INTO penalty_catalog_v2 (id, name_ar, days_milli, active, created_by_user_id, created_at, updated_at, updated_by_user_id)
SELECT id, name_ar,
       MAX(1, CAST(ROUND(amount_piasters * 30000.0 /
         COALESCE(NULLIF((SELECT MAX(basic_piasters) FROM employee_salaries), 0), 600000)) AS INTEGER)),
       active, created_by_user_id, created_at, updated_at, updated_by_user_id
  FROM penalty_catalog;

DROP TABLE penalty_catalog;
ALTER TABLE penalty_catalog_v2 RENAME TO penalty_catalog;

-- تاريخ تعديل قيم الكتالوج: تعديل القيمة بيفتح سطر جديد بتاريخه (قاعدة ٢٨ ديسمبر).
CREATE TABLE IF NOT EXISTS penalty_catalog_history (
  id          TEXT PRIMARY KEY,
  catalog_id  TEXT NOT NULL REFERENCES penalty_catalog(id),
  days_milli  INTEGER NOT NULL CHECK (days_milli > 0),
  effective_from TEXT NOT NULL CHECK (length(effective_from) = 10),
  changed_by_user_id TEXT REFERENCES users(id),
  created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_penalty_catalog_history ON penalty_catalog_history(catalog_id, effective_from);

INSERT INTO penalty_catalog_history (id, catalog_id, days_milli, effective_from, changed_by_user_id)
SELECT lower(hex(randomblob(16))), id, days_milli, substr(created_at, 1, 10), created_by_user_id FROM penalty_catalog;

-- ============ ٦) الاعتراضات ============
CREATE TABLE IF NOT EXISTS objections (
  id                  TEXT PRIMARY KEY,
  employee_id         TEXT NOT NULL REFERENCES employees(id),
  target_type         TEXT NOT NULL CHECK (target_type IN ('expense','penalty','bonus','extra_shift')),
  target_id           TEXT NOT NULL,
  text                TEXT NOT NULL,
  status              TEXT NOT NULL DEFAULT 'pending'
                        CHECK (status IN ('pending','kept','amount_changed','cancelled_target','rejected')),
  reference           TEXT,
  decided_by_user_id  TEXT REFERENCES users(id),
  decided_at          TEXT,
  decision_reason     TEXT,
  new_amount_piasters INTEGER,
  created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE (employee_id, target_type, target_id)
);
CREATE INDEX IF NOT EXISTS idx_objections_employee ON objections(employee_id, created_at);
CREATE INDEX IF NOT EXISTS idx_objections_status ON objections(status, created_at);
CREATE UNIQUE INDEX IF NOT EXISTS ux_objections_reference ON objections(reference) WHERE reference IS NOT NULL;

-- ============ ٧) سطر لكل خطوة موافقة: مين وامتى والترتيب ============
CREATE TABLE IF NOT EXISTS approvals (
  id             TEXT PRIMARY KEY,
  entity_type    TEXT NOT NULL CHECK (entity_type IN ('expense','extra_shift','penalty','bonus','objection')),
  entity_id      TEXT NOT NULL,
  step           TEXT NOT NULL
                   CHECK (step IN ('requested','first_approved','approved','rejected','cancelled','decided')),
  decision       TEXT NOT NULL CHECK (decision IN ('open','approved','rejected','cancelled','kept','changed')),
  actor_user_id  TEXT REFERENCES users(id),
  actor_role     TEXT,
  reason         TEXT,
  reference      TEXT NOT NULL,
  created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_approvals_entity ON approvals(entity_type, entity_id, created_at);
CREATE UNIQUE INDEX IF NOT EXISTS ux_approvals_reference ON approvals(reference);

-- ============ ٨) أنواع إشعارات الحركات المالية ============
-- الجزء ٨ هو اللي بيوصّل الإشعار، والجزء ٥ بيسجّله في القاعدة بس.
CREATE TABLE notifications_v4 (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES users(id),
  employee_id   TEXT REFERENCES employees(id),
  kind          TEXT NOT NULL
                  CHECK (kind IN ('expense_approved','expense_rejected','expense_receipt_reminder',
                                  'checkin_reminder','month_ready_to_close','device_new_login',
                                  'reset_code',
                                  'expense_requested','expense_first_approved','expense_cancelled',
                                  'extra_shift_requested','extra_shift_approved','extra_shift_rejected',
                                  'extra_shift_cancelled',
                                  'penalty_signed','penalty_pending_approval','penalty_approved',
                                  'penalty_cancelled','penalty_cancel_requested',
                                  'bonus_added','bonus_cancelled',
                                  'objection_created','objection_decided')),
  title_ar      TEXT NOT NULL,
  body_ar       TEXT NOT NULL,
  data_json     TEXT NOT NULL DEFAULT '{}',
  dedupe_key    TEXT NOT NULL UNIQUE,
  status        TEXT NOT NULL DEFAULT 'queued'
                  CHECK (status IN ('queued','sent','failed','no_device')),
  attempts      INTEGER NOT NULL DEFAULT 0,
  last_error    TEXT,
  read_at       TEXT,
  sent_at       TEXT,
  created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

INSERT INTO notifications_v4 (id, user_id, employee_id, kind, title_ar, body_ar, data_json,
                              dedupe_key, status, attempts, last_error, read_at, sent_at, created_at)
SELECT id, user_id, employee_id, kind, title_ar, body_ar, data_json,
       dedupe_key, status, attempts, last_error, read_at, sent_at, created_at
FROM notifications;

DROP TABLE notifications;
ALTER TABLE notifications_v4 RENAME TO notifications;

CREATE INDEX IF NOT EXISTS idx_notifications_user ON notifications(user_id, created_at);
CREATE INDEX IF NOT EXISTS idx_notifications_status ON notifications(status, created_at);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0060', 'money-part5', 'migration');

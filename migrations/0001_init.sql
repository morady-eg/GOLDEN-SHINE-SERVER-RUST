-- 0001_init.sql — الجزء ٠: الأرضية
-- القاعدة: كل تغيير في القاعدة بترحيل مرقّم. مفيش تعديل يدوي على الإنتاج.
-- المال كله بالقرش (أعداد صحيحة). الوقت كله UTC بصيغة ISO-8601.

PRAGMA foreign_keys = ON;

-- سجل الترحيلات المطبّقة (مرجع سريع؛ wrangler بيحتفظ بجدول d1_migrations كمان)
CREATE TABLE IF NOT EXISTS schema_migrations (
  version    TEXT PRIMARY KEY,
  applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  checksum   TEXT NOT NULL,
  applied_by TEXT
);

-- إعدادات السيرفر: كل رقم أو قاعدة بتتحكم من تطبيق الأدمن بدون نشر نسخة.
-- value نص JSON عشان يشيل أرقام ونصوص وقوائم بنفس الجدول.
CREATE TABLE IF NOT EXISTS settings (
  key         TEXT PRIMARY KEY,
  value       TEXT NOT NULL,
  value_type  TEXT NOT NULL CHECK (value_type IN ('int','text','bool','json')),
  section     TEXT NOT NULL,
  label_ar    TEXT NOT NULL,
  editable_by TEXT NOT NULL DEFAULT 'ops',
  updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_by  TEXT
);
CREATE INDEX IF NOT EXISTS idx_settings_section ON settings(section);

-- سجل التدقيق: كل عملية تغيّر بيانات أو فلوس بتتسجل هنا (١٢ شهر ويوم احتفاظ).
CREATE TABLE IF NOT EXISTS audit_log (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  at            TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  actor_user_id TEXT,
  actor_role    TEXT,
  action        TEXT NOT NULL,
  entity_type   TEXT NOT NULL,
  entity_id     TEXT,
  before_json   TEXT,
  after_json    TEXT,
  request_id    TEXT,
  ip            TEXT
);
CREATE INDEX IF NOT EXISTS idx_audit_entity ON audit_log(entity_type, entity_id);
CREATE INDEX IF NOT EXISTS idx_audit_at ON audit_log(at);

-- طابور المهام (بديل الطوابير المدفوعة): cron بياخد الصف ويشغله.
-- dedupe_key بيمنع تنفيذ نفس المهمة مرتين.
CREATE TABLE IF NOT EXISTS jobs (
  id           TEXT PRIMARY KEY,
  kind         TEXT NOT NULL,
  payload_json TEXT NOT NULL DEFAULT '{}',
  dedupe_key   TEXT UNIQUE,
  status       TEXT NOT NULL DEFAULT 'pending'
               CHECK (status IN ('pending','running','done','failed','dead')),
  attempts     INTEGER NOT NULL DEFAULT 0,
  max_attempts INTEGER NOT NULL DEFAULT 3,
  run_after    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  locked_until TEXT,
  last_error   TEXT,
  created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_jobs_due ON jobs(status, run_after);

-- سجل الأخطاء: أي خطأ 500 بيتكتب هنا ويتقرأ في المراقبة.
CREATE TABLE IF NOT EXISTS error_log (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  environment TEXT,
  path        TEXT,
  method      TEXT,
  message     TEXT NOT NULL,
  stack       TEXT,
  request_id  TEXT
);
CREATE INDEX IF NOT EXISTS idx_error_at ON error_log(at);

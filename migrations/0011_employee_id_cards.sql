-- 0011_employee_id_cards.sql — بطاقة الرقم القومي (وش وضهر) — اختيارية.
--
-- قرار المستخدم (٢٨ ديسمبر): الصور اختيارية، مش شرط لإضافة الموظف ولا لفتح ملفه،
-- و«الملف الناقص» مش بيتحسب دلوقتي.
--
-- التخزين: D1 كـBLOB مضغوط. السبب: R2 محتاج بطاقة دفع (شرط المستخدم: مجاني بدون كارت)،
-- وD1 موجود ومجاني أصلًا. الحجم المتوقع: WebP بعرض ١٦٠٠ بكسل وجودة ٧٠ ≈ ٨٠–١٤٠ كيلوبايت للصورة (الحد ٢٥٦ كيلوبايت)،
-- يعني ١٠٠٠ موظف × صورتين ≈ ١٦٠–٢٨٠ ميجابايت — جوه حدود D1 (١٠ جيجا للحساب).
-- الضغط نفسه بيحصل في التطبيق قبل الرفع؛ السيرفر بيرفض أي صورة أكبر من ٢٥٦ كيلوبايت.

CREATE TABLE IF NOT EXISTS employee_id_cards (
  employee_id        TEXT NOT NULL REFERENCES employees(id) ON DELETE CASCADE,
  side               TEXT NOT NULL CHECK (side IN ('front','back')),
  mime_type          TEXT NOT NULL CHECK (mime_type IN ('image/webp','image/jpeg','image/png')),
  byte_size          INTEGER NOT NULL CHECK (byte_size BETWEEN 1 AND 262144),
  sha256             TEXT NOT NULL CHECK (length(sha256) = 64),
  image              BLOB NOT NULL,
  uploaded_by_user_id TEXT REFERENCES users(id),
  uploaded_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (employee_id, side)
);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0011', 'employee-id-cards', 'migration');

-- 0035_pii_encryption.sql — ٢٩ ديسمبر ٢٠٢٦ (قرار ٥٧: كل حاجة مشفّرة قدر الإمكان)
--
-- كل بيانات شخصية ليها عمودين: قيمة مشفّرة (AES-256-GCM) + فهرس أعمى (HMAC) للبحث.
-- الاسم بيفضل نص عادي لأنه لازم للبحث والترتيب والعرض (مسجّل كقرار صريح).

ALTER TABLE users ADD COLUMN mobile_enc TEXT;
ALTER TABLE users ADD COLUMN mobile_hash TEXT;

ALTER TABLE employees ADD COLUMN national_id_enc TEXT;
ALTER TABLE employees ADD COLUMN national_id_hash TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS idx_users_mobile_hash ON users(mobile_hash);
CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_national_id_hash ON employees(national_id_hash);

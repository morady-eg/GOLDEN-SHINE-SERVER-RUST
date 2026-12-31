-- 0071_push_tokens_device.sql
-- توكن الإشعارات بيتقيد بالجهاز اللي سجّله (مراجعة شاملة، بند ١٣ — ٣١ ديسمبر ٢٠٢٦).
--
-- قبل كده الجدول كان مربوط بالمستخدم بس، فحظر جهاز ما كانش بيوقف استقبال إشعاراته،
-- وتعطيل الحساب ما كانش بيمنع الإرسال لتوكناته القديمة.
--
-- التوكنات القديمة (`device_id` = NULL) بتفضل شغالة لو الحساب نشط وفيه جهاز معتمد،
-- عشان مفيش تعطيل جماعي للإشعارات؛ وأول ما التطبيق يسجل توكن تاني بيتقيد بجهازه.
ALTER TABLE push_tokens ADD COLUMN device_id TEXT;

CREATE INDEX IF NOT EXISTS idx_push_tokens_device ON push_tokens(device_id);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0071', 'push_tokens_device', 'migration');

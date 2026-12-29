-- 0040_device_op_id.sql — ٢٩ ديسمبر ٢٠٢٦ (مراجعة ١١، مانع ١)
-- علامة انتقال الجهاز بقت UUID مستقل لكل عملية (مش وقت + مستخدم): طلبان متزامنان
-- على نفس الجهاز ما يقدروش يتشاركوا نفس العلامة، فالتدقيق ما يتكررش.

ALTER TABLE devices ADD COLUMN blocked_op_id TEXT;
ALTER TABLE devices ADD COLUMN approved_op_id TEXT;

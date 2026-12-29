-- 0039_device_blocked_by.sql — ٢٩ ديسمبر ٢٠٢٦ (مراجعة ١٠، مانع ١)
-- علامة انتقال الحظر على الجهاز: التدقيق بيتربط بالانتقال نفسه (مين حظره وامتى)
-- مش بالحالة النهائية، فتكرار العملية ما بيسجّلش حدث ولا بيرجّع نجاح.

ALTER TABLE devices ADD COLUMN blocked_at TEXT;
ALTER TABLE devices ADD COLUMN blocked_by_user_id TEXT REFERENCES users(id);

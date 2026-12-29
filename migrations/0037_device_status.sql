-- 0037_device_status.sql — ٢٩ ديسمبر ٢٠٢٦ (مراجعة ٦، بند ٦)
-- حالة الجهاز بقت عمود صريح: created → pending → approved (والحظر عمود مستقل).
-- مفيش أي استنتاج من التوقيت.

ALTER TABLE devices ADD COLUMN status TEXT NOT NULL DEFAULT 'approved'
  CHECK (status IN ('created','pending','approved'));

UPDATE devices SET status = CASE
  WHEN blocked = 1 THEN 'pending'
  WHEN approved = 1 THEN 'approved'
  ELSE 'pending'
END;

CREATE INDEX IF NOT EXISTS idx_devices_status ON devices(status);

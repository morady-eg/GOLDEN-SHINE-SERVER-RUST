-- 0068_notification_send_lease.sql — الجزء ٨ (جولة المراجعة ٣).
--
-- حجز الإرسال بقى له **مالك**: `sending_lease`. كل تحديث لحالة الإشعار بعد الإرسال لازم يطابق
-- المالك ده، فعامل قديم عدّى عليه القفل ما يقدرش يغيّر الحالة ولا يمسح حجز عامل تاني.

ALTER TABLE notifications ADD COLUMN sending_lease TEXT;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0068', 'notification-send-lease', 'migration');

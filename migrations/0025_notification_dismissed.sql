-- 0025_notification_dismissed.sql — الإشعارات المرفوضة (الجزء ٨، تصحيح المراجعة).
--
-- لما جهاز ينتقل لحساب تاني، إشعارات صاحب القديم اللي ما اتبعتتش **بتتعلّم dismissed**
-- بدل ما تتمسح: تاريخه ما بيتكتبش من جديد، وبتختفي من صندوقه.

ALTER TABLE notifications ADD COLUMN dismissed_at TEXT;

CREATE INDEX IF NOT EXISTS idx_notifications_dismissed ON notifications(user_id, dismissed_at);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0025', 'notification-dismissed', 'migration');

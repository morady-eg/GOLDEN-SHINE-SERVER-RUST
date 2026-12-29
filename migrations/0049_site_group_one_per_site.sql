-- 0049_site_group_one_per_site.sql — الموقع في مجموعة واحدة (قيد على مستوى القاعدة).
--
-- ليه: المسار بيرفض الموقع اللي في مجموعة تانية، لكن ده فحص في الكود بس — طلبين متزامنين
-- يقدروا يدخلوا نفس الموقع في مجموعتين. القيد الفريد ده بيقفل الباب من القاعدة نفسها.
-- (الجدول فاضي/نضيف في الإنتاج، فمفيش صفوف متعارضة.)

CREATE UNIQUE INDEX IF NOT EXISTS ux_site_group_members_site ON site_group_members(site_id);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0049', 'site-group-one-per-site', 'migration');

-- 0049_site_group_one_per_site.sql — الموقع في مجموعة واحدة (قيد على مستوى القاعدة).
--
-- ليه: المسار بيرفض الموقع اللي في مجموعة تانية، لكن ده فحص في الكود بس — طلبين متزامنين
-- يقدروا يدخلوا نفس الموقع في مجموعتين. القيد الفريد ده بيقفل الباب من القاعدة نفسها.
-- (الجدول فاضي/نضيف في الإنتاج، فمفيش صفوف متعارضة.)

-- لو فيه موقع في أكتر من مجموعة (بيانات قديمة أو سباق)، بنحتفظ بأول عضوية (أقدم صف)
-- ونشيل الباقي — قبل إنشاء القيد، عشان الترحيل مايفشلش عند النشر.
DELETE FROM site_group_members
 WHERE rowid NOT IN (
   SELECT min(rowid) FROM site_group_members GROUP BY site_id
 );

CREATE UNIQUE INDEX IF NOT EXISTS ux_site_group_members_site ON site_group_members(site_id);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0049', 'site-group-one-per-site', 'migration');

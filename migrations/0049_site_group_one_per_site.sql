-- 0049_site_group_one_per_site.sql — الموقع في مجموعة واحدة (قيد على مستوى القاعدة).
--
-- ليه: المسار بيرفض الموقع اللي في مجموعة تانية، لكن ده فحص في الكود بس — طلبين متزامنين
-- يقدروا يدخلوا نفس الموقع في مجموعتين. القيد الفريد ده بيقفل الباب من القاعدة نفسها.
-- (الجدول فاضي/نضيف في الإنتاج، فمفيش صفوف متعارضة.)

-- لو فيه موقع في أكتر من مجموعة (بيانات قديمة أو سباق)، بنحتفظ بأول عضوية (أقدم صف)
-- ونشيل الباقي — قبل إنشاء القيد، عشان الترحيل مايفشلش عند النشر.
-- بنحتفظ بالعضوية اللي فعليًا بتغلب دلوقتي: المجموعة اللي استثناءاتها **الأحدث تعديلًا**
-- (نفس ترتيب `resolve_rules`)، ولو مفيش استثناءات لأي مجموعة، الأحدث إدخالًا.
DELETE FROM site_group_members
 WHERE rowid NOT IN (
   SELECT (
     SELECT m2.rowid
       FROM site_group_members m2
      WHERE m2.site_id = m1.site_id
      ORDER BY (SELECT max(o.updated_at) FROM rule_overrides o
                 WHERE o.scope_type = 'group' AND o.scope_id = m2.group_id) DESC NULLS LAST,
               m2.rowid DESC
      LIMIT 1
   )
   FROM site_group_members m1
   GROUP BY m1.site_id
 );

CREATE UNIQUE INDEX IF NOT EXISTS ux_site_group_members_site ON site_group_members(site_id);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0049', 'site-group-one-per-site', 'migration');

-- 0049_site_group_one_per_site.sql — الموقع في مجموعة واحدة (قيد على مستوى القاعدة)،
-- مع الحفاظ على **القيم الفعلية** للقواعد لكل حقل.
--
-- ليه: المسار بيرفض الموقع اللي في مجموعة تانية، لكن ده فحص في الكود بس — طلبين متزامنين
-- يقدروا يدخلوا نفس الموقع في مجموعتين. القيد الفريد ده بيقفل الباب من القاعدة نفسها.
--
-- مهم: `resolve_rules` بياخد لكل حقل **أحدث استثناء** بين كل مجموعات الموقع، مش مجموعة واحدة.
-- فلو سيبنا مجموعة واحدة بس من غير ما ننقل القيم، القواعد السارية ممكن تتغيّر بعد الترحيل.
-- عشان كده بنحسب القيمة الفعلية لكل حقل من الستة قبل الحذف، وبنكتبها على المجموعة اللي هتفضل.

-- ١) المجموعة اللي هتفضل لكل موقع: اللي استثناءاتها الأحدث تعديلًا (ولو مفيش، الأحدث إدخالًا).
CREATE TABLE IF NOT EXISTS _migration_0049_kept (
  site_id  TEXT PRIMARY KEY,
  group_id TEXT NOT NULL
);
DELETE FROM _migration_0049_kept;
INSERT INTO _migration_0049_kept(site_id, group_id)
SELECT m1.site_id, (
  SELECT m2.group_id
    FROM site_group_members m2
   WHERE m2.site_id = m1.site_id
   ORDER BY (SELECT max(o.updated_at) FROM rule_overrides o
              WHERE o.scope_type = 'group' AND o.scope_id = m2.group_id) DESC NULLS LAST,
            m2.rowid DESC
   LIMIT 1
)
  FROM site_group_members m1
 GROUP BY m1.site_id;

-- ٢) القيمة الفعلية لكل حقل لكل موقع = أحدث استثناء بين كل مجموعاته، بتتكتب على المجموعة الباقية.
INSERT INTO rule_overrides(scope_type, scope_id, field, value_int, updated_at, updated_by_user_id)
SELECT 'group', k.group_id, v.field, v.value_int, v.updated_at, v.updated_by_user_id
  FROM _migration_0049_kept k
  JOIN (
    SELECT m.site_id, o.field, o.value_int, o.updated_at, o.updated_by_user_id,
           ROW_NUMBER() OVER (
             PARTITION BY m.site_id, o.field
             ORDER BY o.updated_at DESC, o.rowid DESC
           ) AS rn
      FROM rule_overrides o
      JOIN site_group_members m ON m.group_id = o.scope_id
     WHERE o.scope_type = 'group'
  ) v ON v.site_id = k.site_id AND v.rn = 1
ON CONFLICT(scope_type, scope_id, field) DO UPDATE SET
  value_int = excluded.value_int,
  updated_at = excluded.updated_at,
  updated_by_user_id = excluded.updated_by_user_id;

-- ٣) نشيل العضويات الزيادة، وبعدها القيد الفريد.
DELETE FROM site_group_members
 WHERE rowid NOT IN (SELECT rowid FROM site_group_members WHERE (site_id, group_id) IN (SELECT site_id, group_id FROM _migration_0049_kept));

CREATE UNIQUE INDEX IF NOT EXISTS ux_site_group_members_site ON site_group_members(site_id);

DROP TABLE IF EXISTS _migration_0049_kept;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0049', 'site-group-one-per-site', 'migration');

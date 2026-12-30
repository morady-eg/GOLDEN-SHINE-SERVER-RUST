-- 0062_late_backfill_effective.sql — جولة المراجعة ٢، المانع ٢.
--
-- التعبئة الأولى في `0061` حسبت الصفوف القديمة بمعدل الدقيقة من الصف العام بس. الصح إن
-- التعبئة تعيد بناء القواعد الفعلية لكل صف: استثناء الموقع، وإلا استثناء المجموعة (الأحدث
-- تعديلًا)، وإلا العام — ونفس الترتيب في `late_deduction_enabled` و`late_minute_rate_piasters`،
-- والشرائح من `late_deduction_tiers_json` (الشرائح مش قابلة للاستثناء لكل موقع، لأن
-- `rule_overrides` بيخزن أعداد صحيحة بس).
--
-- الصفوف اللي بتتعاد كلها: `status = 'late'` و`late_minutes > 0` ومراجعة محسومة.
-- الصفوف اللي مش ممكن إعادة بنائها: مفيش (كل صف ليه موقع، ولو مفيش استثناء بيرجع للعام).

UPDATE attendance AS a
   SET late_deduction_piasters = CASE
         WHEN COALESCE(
                (SELECT ro.value_int FROM rule_overrides ro
                  WHERE ro.scope_type = 'site' AND ro.scope_id = a.site_id
                    AND ro.field = 'late_deduction_enabled'),
                (SELECT ro.value_int FROM rule_overrides ro
                  WHERE ro.scope_type = 'group' AND ro.field = 'late_deduction_enabled'
                    AND ro.scope_id IN (SELECT m.group_id FROM site_group_members m WHERE m.site_id = a.site_id)
                  ORDER BY ro.updated_at DESC, ro.rowid DESC LIMIT 1),
                (SELECT r.late_deduction_enabled FROM attendance_rules r WHERE r.id = 'global'),
                0) = 1
         THEN COALESCE(
                (SELECT CAST(json_extract(j.value, '$.amount_piasters') AS INTEGER)
                   FROM json_each((SELECT r.late_deduction_tiers_json FROM attendance_rules r WHERE r.id = 'global')) j
                  WHERE CAST(json_extract(j.value, '$.up_to_minutes') AS INTEGER) >= a.late_minutes
                  ORDER BY CAST(json_extract(j.value, '$.up_to_minutes') AS INTEGER) ASC
                  LIMIT 1),
                a.late_minutes * COALESCE(
                  (SELECT ro.value_int FROM rule_overrides ro
                    WHERE ro.scope_type = 'site' AND ro.scope_id = a.site_id
                      AND ro.field = 'late_minute_rate_piasters'),
                  (SELECT ro.value_int FROM rule_overrides ro
                    WHERE ro.scope_type = 'group' AND ro.field = 'late_minute_rate_piasters'
                      AND ro.scope_id IN (SELECT m.group_id FROM site_group_members m WHERE m.site_id = a.site_id)
                    ORDER BY ro.updated_at DESC, ro.rowid DESC LIMIT 1),
                  (SELECT r.late_minute_rate_piasters FROM attendance_rules r WHERE r.id = 'global'),
                  0))
         ELSE 0
       END
 WHERE a.status = 'late'
   AND a.late_minutes > 0
   AND a.review_status IN ('auto', 'approved', 'edited');

-- سبب قرار طلب إلغاء الجزاء بيتحفظ (جولة المراجعة ٢، المانع ٥).
ALTER TABLE penalties ADD COLUMN cancel_decision_reason TEXT;

-- حد المصاريف اليومي: القاعدة المكتوبة «طلب واحد في اليوم»، والفهرس الفريد في `0017` هو
-- الحارس الفعلي. فالقيمة تتقفل على ١ عشان الإعداد ما يوعدش بشيء القاعدة ما بتسمحش بيه.
UPDATE settings SET min_value = '1', max_value = '1' WHERE key = 'expenses.daily_limit';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0062', 'late-backfill-effective', 'migration');

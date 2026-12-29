-- الجزء ٤ — بند ١ (تكملة): مفتاح التجاوز بيتفتح للمشرف العام نفسه.
--
-- المواصفة (roles.md ٣١–٣٢): مدير التشغيل بيدي للمشرف العام مفتاح تجاوز الاعتماد
-- «يتجاوز اعتمادي»، لكل نوع لوحده، ويتدي للدور كله أو لشخص.
-- المفاتيح الستة كانت متسجلة `min_rank = 2` (نائب مدير وأعلى) من `0031`، فالمشرف
-- العام (رتبته ١) ما كانش يقدر ياخدها لا بدور ولا بشخص. هنا بننزّل الحد لرتبته.
UPDATE permissions SET min_rank = 1
 WHERE key IN (
   'final.expenses',
   'final.weekly_leave',
   'final.attendance_review',
   'final.extra_shifts',
   'final.work_time_change',
   'final.site_transfer'
 );

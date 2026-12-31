-- 0072_payroll_fixed_month.sql
-- قرار محمد (٣١ ديسمبر ٢٠٢٦): الشهر ٣٠ يوم دايمًا، واليومية = الأساسي ÷ ٣٠،
-- وشهر ٣١ يوم ما يدفعش أكتر من ٣٠ يوم، وفبراير من غير غياب يدفع الأساسي كامل.
-- (المراجعة الشاملة، البندان ٥٧ و٦١.)
--
-- `payroll.month_days` اتشال من مسار الحساب خالص: المعادلة بقت ثابت ٣٠ في الكود
-- (`src/parts/06_payroll/compute.rs`)، والصف هنا بيتقفل (deprecated + مثبّت على ٣٠)
-- عشان محدش يقدر يغيّر عدد أيام الشهر من الإعدادات. الصف بيفضل موجود للتوافق،
-- وأي محاولة تعديل أو إعادة تعيين بترجع ٤٢٢ لأن الإعداد الملغي مابيتحكمش في حاجة.
--
-- `payroll.paid_days_cap` بيفضل إعداد (أقصى أيام مدفوعة)، بس بحد أقصى ٣٠:
-- ممكن يقلّل السقف، وعمره ما يزوّده فوق ٣٠. القيمة الحالية بتتقصّ لـ٣٠ لو كانت أعلى.

UPDATE settings
   SET deprecated = 1,
       value = '30',
       default_value = '30',
       min_value = '30',
       max_value = '30'
 WHERE key = 'payroll.month_days';

UPDATE settings
   SET max_value = '30',
       value = CASE WHEN CAST(value AS INTEGER) > 30 THEN '30' ELSE value END
 WHERE key = 'payroll.paid_days_cap';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0072', 'payroll_fixed_month', 'migration');

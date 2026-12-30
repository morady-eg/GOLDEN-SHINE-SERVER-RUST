-- 0063_payroll_part6.sql — الجزء ٦: تفصيل كشف المرتب وحساب المسودة.
--
-- الجداول الأساسية موجودة من التصميم القديم (`0018` و`0020` و`0022` و`0023`)، والترحيل ده
-- بيوسّع الكشف عشان يبقى كامل لوحده ويطابق قرارات ٢٨ ديسمبر ٢٠٢٦:
--   - الإضافات مفصولة: المكافآت والتطبيقات (كانوا مدموجين في `additions_piasters`).
--   - الكسر الدقيق محفوظ: بسط ومقام المستحق (`الأساسي × الأيام` ÷ `أيام الشهر`)، فالتقريب
--     بيحصل مرة واحدة على الصافي ومكانه واحد.
--   - الخصومات المطبقة فعلًا مفصولة عن المطلوبة، عشان لما الخصم يتعدى السقف يبان
--     المطلوب والمطبّق (قاعدة التوزيع نفسها لسه مستنية قرار صاحب النظام).
--   - `is_final` بيفرّق مسودة الجزء ٦ عن لقطة الشهر المقفول في الجزء ٧.
--   - إعداد `payroll.rest_cap_per_month` (سقف أيام الراحة) من الكتالوج.

ALTER TABLE payslips ADD COLUMN bonuses_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN extra_shifts_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN earned_numerator_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN earned_denominator INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN deductions_applied_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN expenses_applied_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN late_applied_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN is_final INTEGER NOT NULL DEFAULT 0 CHECK (is_final IN (0, 1));
ALTER TABLE payslip_lines ADD COLUMN original_amount_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslip_lines ADD COLUMN applied INTEGER NOT NULL DEFAULT 1 CHECK (applied IN (0, 1));

-- المسودات القايمة (لو فيه) بتتعبّى من الأعمدة القديمة.
-- قاعدة الفصل (موثقة، ومفيش مضاعفة):
--   • لو الكشف عنده سطور إضافات (`bonus` أو `extra_shift`) ⇒ المكافآت والتطبيقات **من السطور
--     بس** (الناقص = صفر)، ومش بنلمس `additions_piasters` خالص.
--   • لو مفيش سطور إضافات خالص ⇒ كل `additions_piasters` بتروح **مكافآت**، والتطبيقات صفر —
--     لأن المبلغ المدموج في العمود القديم مش قابل للفصل، فمينفعش يتحسب مرتين.
-- المطبّق = المطلوب (السلوك القديم ما كانش بيفصل)، والمقام من إعداد أيام الشهر.
UPDATE payslips SET
  bonuses_piasters = CASE
    WHEN EXISTS (SELECT 1 FROM payslip_lines l WHERE l.payslip_id = payslips.id
                   AND l.kind IN ('bonus','extra_shift'))
      THEN COALESCE((SELECT SUM(l.amount_piasters) FROM payslip_lines l
                      WHERE l.payslip_id = payslips.id AND l.kind = 'bonus'), 0)
    ELSE additions_piasters END,
  extra_shifts_piasters = CASE
    WHEN EXISTS (SELECT 1 FROM payslip_lines l WHERE l.payslip_id = payslips.id
                   AND l.kind IN ('bonus','extra_shift'))
      THEN COALESCE((SELECT SUM(l.amount_piasters) FROM payslip_lines l
                      WHERE l.payslip_id = payslips.id AND l.kind = 'extra_shift'), 0)
    ELSE 0 END,
  deductions_applied_piasters = deductions_piasters,
  earned_numerator_piasters = basic_piasters * paid_days,
  earned_denominator = COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'payroll.month_days'), 30)
WHERE is_final = 0;

-- السطور القديمة: المبلغ الأصلي = المبلغ (ما كانش فيه تطبيق جزئي قبل الجزء ٦).
UPDATE payslip_lines SET original_amount_piasters = amount_piasters WHERE original_amount_piasters = 0;

-- إعادة حساب المستحق بالكسر الجديد (الأساسي × الأيام ÷ أيام الشهر، تقريب نصف لأعلى مرة واحدة).
-- الصفوف اللي مالهاش أساسي أو أيام (basic = 0 أو paid_days = 0) ما بتتقدرش تتعاد، وبتفضل زي
-- ما هي بعددها — الفحص في scripts/migration-on-data-check.py بيتأكد من العدد ده.
UPDATE payslips SET
  earned_piasters = (basic_piasters * paid_days * 2 + earned_denominator) / (2 * earned_denominator)
WHERE is_final = 0 AND earned_denominator > 0 AND basic_piasters > 0 AND paid_days > 0;

-- الإجمالي والصافي بيتعاد حسابهم من القيم الجديدة (المستحق بالكسر الجديد + الإضافات المفصولة
-- − المطبّق). من غير كده الكشوف القديمة تفضل بـgross صفر وnet قديم.
-- ملاحظة موثقة: سطور الكشوف القديمة مش كاملة (مفيش سطور أيام)، فمجموع السطور مش بيساوي الصافي
-- فيها؛ اللي بيتأكد منه الفحص هو إجمالي والصافي، ومجموع سطور الإضافات = المكافآت + التطبيقات.
UPDATE payslips SET
  gross_piasters = earned_piasters + bonuses_piasters + extra_shifts_piasters,
  net_piasters = MAX(0, earned_piasters + bonuses_piasters + extra_shifts_piasters - deductions_applied_piasters)
WHERE is_final = 0;

-- أرضية الصافي في مكان واحد: العمود ده بيتقرا منه الحساب، وقيمته من الإعداد.
ALTER TABLE payslips ADD COLUMN net_floor_piasters INTEGER NOT NULL DEFAULT 0;
UPDATE payslips SET net_floor_piasters = COALESCE((SELECT CAST(value AS INTEGER) FROM settings
                                                    WHERE key = 'payroll.net_floor_piasters'), 0)
WHERE is_final = 0;

-- أيام الراحة المسجلة اللي اتخصمت في الكشف (من جدول أيام الراحة، مش من الأيام الفاضية).
ALTER TABLE payslips ADD COLUMN recorded_rest_days INTEGER NOT NULL DEFAULT 0;
-- أيام الراحة اللي جت من رصيد اليوم البديل (مستهلكة من `rest_day_substitutes`).
ALTER TABLE payslips ADD COLUMN substitute_rest_days INTEGER NOT NULL DEFAULT 0;
-- ربط كل استهلاك للرصيد بالكشف اللي استهلكه، فإعادة حساب نفس الشهر بترجّع الرصيد الأول
-- وبعدين بتستهلكه من جديد — نفس الأرقام بالظبط، والرصيد الزيادة ما بيتاكلش.
ALTER TABLE rest_day_substitutes ADD COLUMN used_by_payslip_id TEXT;

INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by)
VALUES ('payroll.rest_cap_per_month', '4', 'int', 'payroll', 'سقف أيام الراحة الأسبوعية المدفوعة في الشهر', 'ops');

-- ترتيب تطبيق الخصم على المستحق: قيمة إعداد (مش ثابت في الكود) عشان يتغير من الأدمن
-- من غير نشر نسخة. القيمة الافتراضية = الترتيب اللي وافق عليه صاحب النظام ٣٠ ديسمبر.
INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by)
VALUES ('payroll.deduction_order', 'penalties,expenses,late', 'text', 'payroll',
        'ترتيب تطبيق الخصم على المستحق (penalties,expenses,late)', 'ops');

UPDATE settings SET min_value = '0', max_value = '8' WHERE key = 'payroll.rest_cap_per_month';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0063', 'payroll-part6', 'migration');

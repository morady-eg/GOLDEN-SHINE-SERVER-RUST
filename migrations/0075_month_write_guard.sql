-- بند ٤٩: حارس ذري على الشهر المقفول.
--
-- الفحص المسبق (`ensure_month_open`) بيفضل مكانه عشان يرجّع ٤٠٩ مفهوم، لكنه لوحده
-- مايمنعش السباق: طلب بيقرا الشهر مفتوح، طلب تاني يقفله، وبعدين الطلب الأول بيكتب.
-- التريجرز دي بترفض أي كتابة في شهر حالته مش `open` جوه المعاملة نفسها — لكل الجداول
-- اللي بتحمل `work_date` (بصمة، جزاء، مكافأة، مصروف، وردية إضافية، تصريح، راحة).
--
-- الشهر اللي مالوش صف في `payroll_months` بيبقى مفتوح (زي `ensure_month_open`).
-- رسالة الرفض `month_closed` — الطبقة فوق بتحوّلها ٤٠٩.


-- استثناء مقصود وموثّق: صيانة/زرع بيانات مباشر في القاعدة (اختبارات، ترحيلات، تصحيح يدوي)
-- بيعلّم الصف الوحيد في `month_guard_bypass`، والتريجرز بتحترمه. مسارات التطبيق ما بتكتبش
-- الجدول ده أبدًا، ومفيش أي endpoint بيوصله — نفس حد التصميم المعروف في بند ٦٦.
CREATE TABLE IF NOT EXISTS month_guard_bypass (id INTEGER PRIMARY KEY CHECK (id = 1));

CREATE TRIGGER IF NOT EXISTS trg_month_guard_attendance_insert
BEFORE INSERT ON attendance
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open'
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_attendance_update
BEFORE UPDATE ON attendance
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (((SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open')
   OR ((SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) IS NOT NULL
       AND (SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) <> 'open'))
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_penalties_insert
BEFORE INSERT ON penalties
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open'
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_penalties_update
BEFORE UPDATE ON penalties
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (((SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open')
   OR ((SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) IS NOT NULL
       AND (SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) <> 'open'))
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_bonuses_insert
BEFORE INSERT ON bonuses
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open'
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_bonuses_update
BEFORE UPDATE ON bonuses
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (((SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open')
   OR ((SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) IS NOT NULL
       AND (SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) <> 'open'))
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_expenses_insert
BEFORE INSERT ON expenses
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open'
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_expenses_update
BEFORE UPDATE ON expenses
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (((SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open')
   OR ((SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) IS NOT NULL
       AND (SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) <> 'open'))
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_extra_shifts_insert
BEFORE INSERT ON extra_shifts
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open'
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_extra_shifts_update
BEFORE UPDATE ON extra_shifts
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (((SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open')
   OR ((SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) IS NOT NULL
       AND (SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) <> 'open'))
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_permits_insert
BEFORE INSERT ON permits
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open'
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_permits_update
BEFORE UPDATE ON permits
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (((SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open')
   OR ((SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) IS NOT NULL
       AND (SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) <> 'open'))
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_rest_days_insert
BEFORE INSERT ON rest_days
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL
 AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open'
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

CREATE TRIGGER IF NOT EXISTS trg_month_guard_rest_days_update
BEFORE UPDATE ON rest_days
WHEN NOT EXISTS (SELECT 1 FROM month_guard_bypass)
 AND (((SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) IS NOT NULL AND (SELECT status FROM payroll_months WHERE month = substr(NEW.work_date, 1, 7)) <> 'open')
   OR ((SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) IS NOT NULL
       AND (SELECT status FROM payroll_months WHERE month = substr(OLD.work_date, 1, 7)) <> 'open'))
BEGIN
  SELECT RAISE(ABORT, 'month_closed');
END;

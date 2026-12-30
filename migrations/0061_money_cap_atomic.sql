-- 0061_money_cap_atomic.sql — مراجعة الجزء ٥ جولة ١: السقف كله جوه SQL.
--
-- المانع ١: خصم التأخير كان بيتحسب في Rust قبل المعاملة، فالسقف ما كانش محمي بالكامل.
-- الحل: خصم التأخير بيتخزن على صف الحضور وقت ما التأخير بيتحدد (وقت البصمة أو قرار
-- المراجعة)، والسقف بقى شرط SQL واحد بيجمع المصاريف المعتمدة + الجزاءات النشطة المعتمدة
-- + خصم التأخير المخزّن، ومفيش أي حساب سقف في Rust.

ALTER TABLE attendance ADD COLUMN late_deduction_piasters INTEGER NOT NULL DEFAULT 0;

-- تعبئة الصفوف القديمة بقواعد **الجمل العام** (الاستثناءات لكل موقع مش ممكن تتعبى في SQL،
-- فالصفوف دي بتتحسب بقواعد الافتراضي، وأي قرار مراجعة جديد على الصف بيحسبها بقواعد موقعه).
UPDATE attendance
   SET late_deduction_piasters = CASE
         WHEN status = 'late' AND late_minutes > 0
              AND review_status IN ('auto', 'approved', 'edited')
              AND COALESCE((SELECT late_deduction_enabled FROM attendance_rules WHERE id = 'global'), 0) = 1
         THEN late_minutes * COALESCE((SELECT late_minute_rate_piasters FROM attendance_rules WHERE id = 'global'), 0)
         ELSE 0
       END;

CREATE INDEX IF NOT EXISTS idx_attendance_late_month
  ON attendance(employee_id, work_date, status, review_status);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0061', 'money-cap-atomic', 'migration');

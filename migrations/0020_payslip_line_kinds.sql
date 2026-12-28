-- 0020_payslip_line_kinds.sql — أنواع سطور جديدة في كشف المرتب (الجزء ٦، مراجعة ٢٨ ديسمبر ٢٠٢٦).
--
-- ليه: الكشف لازم يبقى مفصّل ومجموع سطوره = الصافي بالظبط، فمحتاجين:
--   rest_day    سطر لكل يوم راحة أسبوعية مدفوعة (قرار: الراحة مدفوعة)
--   rounding    سطر تقريب المستحق (الأساسي × الأيام ÷ ٣٠ مش دايمًا = اليومية × الأيام)
--   adjustment  سطر تسوية لما الصافي يتظبط على صفر (المصاريف أكبر من الإجمالي)
--
-- SQLite مابيسمحش بتعديل CHECK، فبنعيد بناء الجدول: جديد → نسخ → حذف القديم → إعادة تسمية.

CREATE TABLE payslip_lines_new (
  id            TEXT PRIMARY KEY,
  payslip_id    TEXT NOT NULL REFERENCES payslips(id) ON DELETE CASCADE,
  kind          TEXT NOT NULL
                  CHECK (kind IN ('basic_day','rest_day','rounding','adjustment','late','expense','penalty','bonus','extra_shift','absence','excuse')),
  ref_id        TEXT,
  work_date     TEXT,
  description   TEXT NOT NULL,
  amount_piasters INTEGER NOT NULL,
  direction     TEXT NOT NULL CHECK (direction IN ('addition','deduction'))
);

INSERT INTO payslip_lines_new(id, payslip_id, kind, ref_id, work_date, description, amount_piasters, direction)
SELECT id, payslip_id, kind, ref_id, work_date, description, amount_piasters, direction FROM payslip_lines;

DROP TABLE payslip_lines;

ALTER TABLE payslip_lines_new RENAME TO payslip_lines;

CREATE INDEX IF NOT EXISTS idx_payslip_lines_payslip ON payslip_lines(payslip_id);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0020', 'payslip-line-kinds', 'migration');

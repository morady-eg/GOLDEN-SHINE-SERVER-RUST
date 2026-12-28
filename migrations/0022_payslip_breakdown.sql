-- 0022_payslip_breakdown.sql — تفصيل الكشف محفوظ مع الكشف (مراجعة الجزء ٦، ٢٨ ديسمبر ٢٠٢٦).
--
-- ليه: الكشف المخزّن لازم يبقى كامل لوحده — أيام الراحة، والجزاءات (الكلي والمخصوم والباقي)،
-- والمصاريف — عشان المراجعة والأرقام الثابتة بعد قفل الشهر ما تحتاجش إعادة حساب.

ALTER TABLE payslips ADD COLUMN rest_days INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN penalties_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN penalties_applied_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN penalties_unapplied_piasters INTEGER NOT NULL DEFAULT 0;
ALTER TABLE payslips ADD COLUMN expenses_piasters INTEGER NOT NULL DEFAULT 0;

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0022', 'payslip-breakdown', 'migration');

-- 0032_audit_values.sql — ٢٩ ديسمبر ٢٠٢٦ (مراجعة تالتة، بند ٣)
-- كل تغيير حساس بيسجل القيمة القديمة والجديدة، والتدقيق بيتكتب في نفس معاملة التغيير.

ALTER TABLE audit_log ADD COLUMN old_value TEXT;
ALTER TABLE audit_log ADD COLUMN new_value TEXT;

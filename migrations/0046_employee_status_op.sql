-- 0046_employee_status_op.sql — ٢٩ ديسمبر ٢٠٢٦
-- علامة الانتقال لحالة الموظف: نفس العلامة مرتين = نفس الطلب، مش انتقال جديد.
-- زي الأجهزة والمستخدمين: العلامة بتتسجل في سجل الحالة والتدقيق، والقيد الفريد
-- بيمنع أي تكرار حتى لو الطلبين وصلوا في نفس اللحظة.

ALTER TABLE employee_status_history ADD COLUMN op_id TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_employee_status_op
  ON employee_status_history(op_id) WHERE op_id IS NOT NULL;

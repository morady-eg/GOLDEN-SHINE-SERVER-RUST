-- بند ٣٨: الربط بين المستخدم والموظف فريد.
-- الموظف الواحد ليه حساب واحد بس: أي محاولة تربط حساب تاني بنفس الموظف بترفض على مستوى القاعدة.
-- (الـindex جزئي: الحسابات الإدارية من غير موظف — زي ops — مالهاش employee_id، فمش داخلة في القيد.)
CREATE UNIQUE INDEX IF NOT EXISTS idx_users_employee_unique
    ON users(employee_id)
 WHERE employee_id IS NOT NULL;

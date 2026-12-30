-- 0064_expense_window_five.sql — نافذة تعديل/إلغاء المصاريف الافتراضية ٥ دقايق.
--
-- قرار صاحب النظام ٢٤ ديسمبر ٢٠٢٦ («بدل ٣ هتبقي ٥») وأكده ٣٠ ديسمبر. القيمة إعداد في
-- القاعدة (مش ثابت في الكود)، فالتعديل هنا بيمس الافتراضي بس — أي قيمة اتغيرت من الأدمن
-- بتفضل زي ما هي لأننا بنحدّث الصف لو لسه على القديم (٣) بس.

UPDATE settings
   SET value = '5'
 WHERE key = 'expenses.edit_window_minutes'
   AND value = '3';

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0064', 'expense-window-five', 'migration');

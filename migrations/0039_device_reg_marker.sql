-- علامة الطلب اللي أنشأ صف الجهاز: بتحدد «جهاز جديد» بدقة (UUID الطلب) بدل
-- مقارنة الطوابع الزمنية.
ALTER TABLE devices ADD COLUMN reg_marker TEXT;

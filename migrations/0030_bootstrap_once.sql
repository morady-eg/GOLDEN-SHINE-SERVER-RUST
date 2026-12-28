-- 0030_bootstrap_once.sql — التأسيس بيحصل مرة واحدة، والقاعدة هي اللي بتحسم السباق.
--
-- `INSERT ... WHERE NOT EXISTS (SELECT 1 FROM users)` مكانش كافي: طلبين متزامنين
-- على قاعدة D1 قدروا يعدّوا الاتنين ويكتبوا مستخدمين. الجدول ده صف واحد بس
-- (CHECK id = 1)، فالإدخال فيه بيبقى نقطة حسم واحدة: اللي يسبق بيكسب، والتاني
-- بياخد خطأ قيد ويرجّع 409.

CREATE TABLE IF NOT EXISTS system_bootstrap (
  id         INTEGER PRIMARY KEY CHECK (id = 1),
  user_id    TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

-- بند ٦٦: عدّاد كتابة عبر الـAPI.
-- كل batch كتابة بيرفع العدّاد من نقطة واحدة مركزية (`run_batch_n`)، والتشغيل بيقارن
-- قيمته في بداية النسخة الاحتياطية وبينها وبين الاعتماد في جملة واحدة.
-- حد التصميم المعروف: أي تعديل يدوي على القاعدة من بره الـAPI مش بيعدّي على العدّاد.
CREATE TABLE IF NOT EXISTS write_counter (
  id    INTEGER PRIMARY KEY CHECK (id = 1),
  value INTEGER NOT NULL DEFAULT 0
);
INSERT OR IGNORE INTO write_counter (id, value) VALUES (1, 0);

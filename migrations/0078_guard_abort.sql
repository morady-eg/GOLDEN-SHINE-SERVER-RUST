-- 0078_guard_abort.sql — ١ يناير ٢٠٢٧
-- حراس المعاملات (atomic guards) كانت بتفشّل الـbatch بصف تدقيق بلا `action`
-- (`INSERT INTO audit_log (actor_user_id) SELECT NULL WHERE ...`). العمود `action` عليه
-- NOT NULL، فالفشل كان بيطلع «transaction failed» ٥٠٠ بدل سبب مفهوم، وكان بيتلخبط مع
-- الأعطال المحقونة في الاختبار (اللي بتستخدم نفس الحيلة عمدًا وتتوقع ٥٠٠).
--
-- الحل: جدول حارس مخصص، والقيد CHECK بيضمن إن أي إدخال فيه **دايمًا** بيفشل، ورسالة الخطأ
-- بتبقى `CHECK constraint failed: guard_abort` — نمط مميز يتحوّل لـ٤٠٩ بسبب واضح،
-- والأعطال المحقونة تفضل زي ما هي.
CREATE TABLE IF NOT EXISTS guard_abort (
  marker TEXT PRIMARY KEY CHECK (marker = 'never')
);

INSERT OR IGNORE INTO schema_migrations(version, checksum, applied_by)
VALUES ('0078', 'guard_abort', 'migration');

-- 0058_leave_approval_snapshot.sql — المانع ٣ من مراجعة الإغلاق (٣٠ ديسمبر ٢٠٢٦).
--
-- المشكلة: طلب موافقة الراحة كان مربوط بمحتوى `payload_json` بس، فالمشرف يقدر يغيّر تاريخ
-- طلب الراحة بعد ما اتعمل طلب الموافقة، وops يعتمد التاريخ القديم. وكمان كان ممكن يتعمل
-- أكتر من طلب موافقة معلّق لنفس طلب الراحة.
--
-- الحل: عمود `entity_id` بيربط طلب الموافقة بالكيان اللي بيوافق عليه، وفهرس فريد جزئي
-- بيمنع وجود أكتر من طلب معلّق واحد لنفس النوع ونفس الكيان.

ALTER TABLE approval_requests ADD COLUMN entity_id TEXT;

CREATE UNIQUE INDEX idx_approval_requests_pending_entity
  ON approval_requests(kind, entity_id)
  WHERE status = 'pending' AND entity_id IS NOT NULL;

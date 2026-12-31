# قائمة التسليم النهائية — الجزء ١٠ (٣١ ديسمبر ٢٠٢٦)

## الكود

| البند | الحالة |
|---|---|
| `error_log` بيتكتب فعلاً لكل ٥٠٠ | ✅ (`lib.rs` + `monitoring::errors::record`) |
| تقرير أخطاء لمدير التشغيل | ✅ `GET /v1/admin/error-report` |
| جدول `backup_runs` | ✅ ترحيل `0070_monitoring` |
| تصدير يومي مجدول لكل الجداول | ✅ `monitoring::backups` + `maybe_run_daily` في الـcron (٠٢:٠٠ UTC) |
| توقيع SigV4 (Tigris) | ✅ `monitoring::sigv4` (HMAC-SHA256 من `hmac`/`sha2`) |
| manifest + تحقق بعد الرفع | ✅ `verified_at` + `status = verified` |
| تشغيل فوري + سجل تشغيلات | ✅ `POST /v1/admin/backup-run` · `GET /v1/admin/backup-runs` |
| وضع اختبار بدون شبكة | ✅ `TIGRIS_TEST = "ok"` → `_test_backup_objects` |
| مفيش مفتاح في الريبو | ✅ الأسرار على الـWorker بس، والـvars للـbucket/endpoint/region |

## الإثبات

| البند | الملف |
|---|---|
| اختبارات الجزء ١٠ (٥) | `tests/monitoring_part10.test.mjs` |
| تشغيل كامل (٢ ورا بعض على نفس الكوميت) | `docs/review/test-report.md` + `test-runs.jsonl` |
| تدريب استعادة حقيقي بنتيجة | `docs/review/restore-drill.md` (٥٣ جدول · ٢٤١ صف · ٠ اختلاف) |
| قائمة OWASP | `docs/review/security-checklist.md` |
| اختبار حمل بسيط | `docs/review/load-test.md` (٥٠/ث × ٦٠ث · ٠ أخطاء · p99 ١٨ مللي) |

## النشر (مسؤولية وكيل النشر — مش الكود)

| البند | مين |
|---|---|
| `wrangler secret put TIGRIS_ACCESS_KEY_ID` / `TIGRIS_SECRET_ACCESS_KEY` | وكيل النشر (اتعمل في الإنتاج) |
| `TIGRIS_BUCKET` / `TIGRIS_ENDPOINT` / `TIGRIS_REGION` vars | موجودة في `wrangler.prod.toml` |
| ترحيل `0070_monitoring` | بيتطبق مع النشر |
| أول تشغيل تصدير على الإنتاج | `POST /v1/admin/backup-run` بتوكن الترحيل، ثم التأكد من `GET /v1/admin/backup-runs` إن الحالة `verified` |

## المتبقي (مسجل، مش في نطاق الجزء)

- ضغط الملفات قبل الرفع (gzip) — بيترفع JSONL خام دلوقتي؛ الإضافة محتاجة `CompressionStream`
  أو مكتبة ضغط، ومسجلة كبند لاحق.
- تنبيه تلقائي لما معدل الأخطاء يعلى.
- نقل الصور (`employee_photos` / `employee_id_cards`) من D1 لـTigris — **finding مسجل** (محمد قرر
  إنها تفضل في D1 في الجزء ده).

# تشغيل الاختبارات على مراحل — بنفس ترتيب `scripts/test-all.sh`

السبب: كل أمر في بيئة البناء مسقوف بـ١٢٠ ثانية، والسويت الكاملة أطول من كده. المراحل تحت
**بنفس ترقيم وترتيب `scripts/test-all.sh`** حرفيًا، وكل مرحلة محتاجة قاعدة نضيفة بتاخدها.

## وضع التشغيل المقطوع (`TEST_ALL_LINES`)

السكربت فيه خيار موثّق: `TEST_ALL_LINES="start,end"` بيشغّل **نفس سطور `scripts/test-all.sh`** على المدى ده
(مع سطور التهيئة قبل أول مرحلة) في ملف مؤقت جوه `scripts/`، عشان بيئات البناء اللي بتقصر كل أمر على
**١٢٠ ثانية** تقدر تشغّل نفس السكربت على قطع. **الافتراضي من غير المتغيّر = السكربت كامل من أوله لآخره.**

القطع المستخدمة (أرقام السطور على `771008c`): `157,246` — `247,284` — `285,360` — `361,394` — `395,531` — `532,554`،
والمرحلة `٧` لوحدها `555,573`. أرقام السطور بتتغيّر مع أي تعديل في السكربت — راجعها من
`grep -n 'say "' scripts/test-all.sh` قبل التشغيل.

كذلك `DATA_MIGRATIONS` (فحص الترحيل على قاعدة فيها بيانات) بقى فيه **`0058_leave_approval_snapshot`**
و**`0059_rule_limits`** — كان ناقصهم، والعدد بقى ١٤ ترحيل.

## التحضير (لكل مرحلة محتاجة سيرفر)

```bash
cd repo
rm -rf .wrangler
npx wrangler dev -c wrangler.test.toml --port 8787 --ip 127.0.0.1 &
until [ "$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8787/v1/health)" = "200" ]; do sleep 1; done
curl -s -X POST -H 'x-migrate-token: local-dev-migrate-token' -H 'content-type: application/json' -d '{}' \
  http://127.0.0.1:8787/v1/admin/migrate
curl -s -X POST -H 'x-bootstrap-token: local-dev-bootstrap-token' -H 'content-type: application/json' \
  -d '{"mobile":"01000000001","password":"Temp-Pass-2026!"}' http://127.0.0.1:8787/v1/bootstrap
# بعد تدوير كلمة السر المؤقتة:
npx wrangler d1 execute gs-payroll-local --local --file tests/fixtures/employees-base.sql
```

## المراحل (نفس الترقيم والترتيب)

| المرحلة في السكربت | الأمر | النتيجة |
|---|---|---|
| ١) قتل العمليات القديمة | `kill -9` لكل PID على 8787/8788 + انتظار خروج المنفذ | تمام |
| ١ب) حارس الترحيلات + اختباره السلبي | مقارنة `migrations/*.sql` بـ`src/migrations.rs` (٥٨ ملف) | 2 / 0 |
| ٢) بناء الاختبار | `worker-build --release --features fault-injection` + `strings build/index_bg.wasm \| grep -c x-fault` > 0 | تمام |
| ٢ب) وحدة Rust | `cargo test --lib` | 28 / 0 |
| ٢ج) ترحيلات على قاعدة فيها بيانات | `python3 scripts/migration-on-data-check.py <mig>` ×١٤ (بما فيهم ٠٠٥٨ و٠٠٥٩) | 14 / 0 |
| ٢هـ) كلمة السر المؤقتة | `node --test tests/must_change.test.mjs` | 1 / 0 |
| ٣) التأسيس المتزامن | `node --test tests/bootstrap_race.test.mjs` + `SELECT count(*) FROM users` = 1 | 1 / 0 |
| ٣ب) التزامن | `node --test tests/concurrency.test.mjs` + جلسة نشطة واحدة | 3 / 0 |
| ٤) المجموعة الأساسية | `node --test tests/foundation.test.mjs tests/security.test.mjs tests/users.test.mjs tests/users_review2.test.mjs tests/users_devices_state.test.mjs` | 60 / 0 |
| ٤أ) السكيما النضيفة | فحص `pragma_table_info` لأعمدة PII النصية = 0 | 0 مخالفة |
| ٤ب) قبول التصدير | `node --test tests/export_acceptance.test.mjs` | 1 / 0 |
| ٤د) عدّاد المحاولات | `node --test tests/attempts_key.test.mjs` + فحص المفاتيح الخام = 0 | 2 / 0 |
| ٤هـ) الموظفون → المواقع → الجزء ٤ | `employees_code`, `employees_profile`, `employees_edit`, `employees_media_delete`, `employees_import`, `sites_shifts`, `time_rules`, `permissions_part4`, `approvals_part4`, `settings_part4`, `leaves_part4`, `attendance_part4`, `gps_matrix_part4`, `blockers_part4` | 33+27+14+8+2+11 |
| ٥) بناء الإنتاج | `worker-build --release` + `strings build/index_bg.wasm \| grep -c x-fault` = 0 | 0 |
| ٦) اختبار الإنتاج | `node --test tests/fault_production.test.mjs` + سطر تدقيق اعتماد الجهاز = 1 | 3 / 0 |
| ٧) التحقق قبل التقرير | `git status --porcelain` فاضي، و`HEAD` = `main` على GitHub | يتحقق بعد الرفع |
| **الإجمالي** | | **210 / 0** |

مخرجات التشغيل الخام محفوظة عند وكيل البناء (`/tmp/ph-*.txt` لكل مرحلة).

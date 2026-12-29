# تشغيل الاختبارات على مراحل — الأوامر والنتائج الخام

السبب: كل أمر في بيئة البناء مسقوف بـ١٢٠ ثانية، والسويت الكاملة (`scripts/test-all.sh`) أطول من كده.
المراحل هنا هي **نفس** مراحل السكربت بالترتيب، وكل مرحلة على قاعدة D1 محلية نضيفة لما تحتاج كده.

## التحضير (لكل مرحلة محتاجة سيرفر)

```bash
cd repo
rm -rf .wrangler                                  # قاعدة نضيفة
npx wrangler dev -c wrangler.test.toml --port 8787 --ip 127.0.0.1 &
until curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8787/v1/health | grep -q 200; do sleep 1; done
curl -s -X POST -H 'x-migrate-token: local-dev-migrate-token' -H 'content-type: application/json' -d '{}' \
  http://127.0.0.1:8787/v1/admin/migrate
curl -s -X POST -H 'x-bootstrap-token: local-dev-bootstrap-token' -H 'content-type: application/json' \
  -d '{"mobile":"01000000001","password":"Temp-Pass-2026!"}' http://127.0.0.1:8787/v1/bootstrap
# تدوير كلمة السر المؤقتة ثم:
npx wrangler d1 execute gs-payroll-local --local --file tests/fixtures/employees-base.sql
```

## المراحل والنتائج (٣٠ ديسمبر ٢٠٢٦، على `29c5844`)

| المرحلة | الأمر | النتيجة |
|---|---|---|
| وحدة Rust | `cargo test --lib` | 28 / 0 |
| ترحيلات على قاعدة فيها بيانات | `python3 scripts/migration-on-data-check.py <mig>` ×١٢ | 12 / 0 |
| حارس الترحيلات + اختباره السلبي | مقارنة `migrations/` بـ`src/migrations.rs` (٥٦ ملف) | 2 / 0 |
| كلمة السر المؤقتة | `node --test tests/must_change.test.mjs` (قاعدة نضيفة) | 1 / 0 |
| التأسيس المتزامن | `node --test tests/bootstrap_race.test.mjs` + `SELECT count(*) FROM users` = 1 | 1 / 0 |
| التزامن | `node --test tests/concurrency.test.mjs` + جلسة نشطة واحدة | 3 / 0 |
| أساسي + أمان | `node --test tests/foundation.test.mjs tests/security.test.mjs` | 16 / 0 |
| مستخدمين | `node --test tests/users.test.mjs tests/users_review2.test.mjs tests/users_devices_state.test.mjs` | 44 / 0 |
| التصدير + أعمدة PII | `node --test tests/export_acceptance.test.mjs` + فحص `pragma_table_info` | 1 / 0 |
| عدّاد المحاولات | `node --test tests/attempts_key.test.mjs` + فحص المفاتيح الخام | 2 / 0 |
| الموظفون | `node --test tests/employees_code|profile|edit|media_delete|import.test.mjs` | 33 / 0 |
| المواقع والوقت | `node --test tests/sites_shifts.test.mjs tests/time_rules.test.mjs` | 27 / 0 |
| إعدادات/صلاحيات/موافقات | `node --test tests/settings_part4.test.mjs tests/permissions_part4.test.mjs tests/approvals_part4.test.mjs` | 14 / 0 |
| راحة + بصمة | `node --test tests/leaves_part4.test.mjs tests/attendance_part4.test.mjs` | 8 / 0 |
| موانع المراجعة | `node --test tests/blockers_part4.test.mjs` | 9 / 0 |
| مصفوفة GPS | `node --test tests/gps_matrix_part4.test.mjs` | 2 / 0 |
| الإنتاج | بناء بدون `fault-injection` + `node --test tests/fault_production.test.mjs` | 3 / 0 |
| **الإجمالي** | | **206 / 0** |

مخرجات التشغيل الخام محفوظة عند وكيل البناء (`/tmp/ph-*.txt` لكل مرحلة) ومرفقة مع تقرير التسليم.

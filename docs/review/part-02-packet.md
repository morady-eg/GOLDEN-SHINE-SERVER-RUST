# الجزء ٢ — الموظفون: ملف المراجعة

الكود المختبر: `454080b` — كوميت التقرير: `يُحدَّث بعد التشغيل`

## قرار محمد

**قاعدة جديدة نضيفة.** البيانات القديمة مش محتاجة ترحيل، والسكيما تطلع من الأول
من غير أي PII نص عادي. قاعدة الإنتاج هتتعاد من الصفر.

## السكيما النضيفة

| الجدول | الأعمدة اللي اتشالت | اللي بقى |
|---|---|---|
| `users` | `mobile` | `mobile_enc` (AES-GCM) + `mobile_hash` (HMAC، فريد) |
| `employees` | `mobile`, `national_id` | `mobile_enc`/`mobile_hash`، `national_id_enc`/`national_id_hash` |
| `system_bootstrap` | `mobile` | مفيش: الرقم بيتشفّر ويتكتب في `users` في نفس المعاملة |

الدخول وإعادة التعيين والبحث بيمشوا على `mobile_hash` بس. مفيش أي مسار بيقرا نص عادي.

## ليه مش بنشيل الأعمدة بـ`ALTER TABLE … DROP COLUMN`

الأعمدة التلاتة الأولى عليها قيد `UNIQUE`، وD1 بيرفض `DROP COLUMN` عليهم
(«cannot drop UNIQUE column»). وإعادة بناء الجدول على قاعدة فيها بيانات مستحيلة:
D1 بيفعّل المفاتيح الأجنبية دايماً، و`DROP TABLE` على جدول بيشاور عليه صفوف بيفشل
بـ`FOREIGN KEY constraint failed` — اتجرّب بأربع صور: `defer_foreign_keys`، وجوه
`db.batch()`، و`PRAGMA foreign_keys = off`، و`legacy_alter_table` + rename.
و`PRAGMA writable_schema` مرفوض (`not authorized`).

عشان كده الترحيل `0043_drop_plaintext_pii.sql` بيعيد بناء الجداول، وبيشتغل على
**قاعدة فاضية** — وده بالظبط مسار القاعدة النضيفة. وأي قاعدة فيها صفوف أطفال
بيوقفها حارس الترحيل قبل أي تغيير.

## إعادة التهيئة محليًا

```
bash scripts/reset-db.sh
```

بيمسح الحالة المحلية، بيبني الـWorker، بيشغّل سيرفر، بيطبّق كل الترحيلات من الأول،
وبيتحقق إن عدد أعمدة PII النصية = ٠ وإن الصفوف = ٠.

## إعادة تهيئة الإنتاج (جاهزة، مش متنفّذة)

الخطوات بالترتيب في `scripts/reset-production-db.sh`:

1. نسخة احتياطية كاملة: `npx wrangler d1 export golden-shine-hr-production --remote --output backups/…sql`
2. حذف القاعدة القديمة وإنشاء نضيفة.
3. تحديث `database_id` في `wrangler.prod.toml`.
4. نشر الـWorker: `npx wrangler deploy -c wrangler.prod.toml`.
5. الترحيلات من الصفر.
6. التأسيس (أول حساب مدير تشغيل).
7. التحقق: `db-check` + `verify-mobile-index`.

**الرجوع لو حصل عطل:** `npx wrangler d1 import golden-shine-hr-production --remote --file <النسخة>`.

**حصة D1:** الترحيل بيتنفّذ مرة واحدة على القاعدة الجديدة؛ مفيش حذف/إنشاء متكرر
عشان الحصة اليومية للكتابة.

## الأمر اللي وكيل النشر بينفّذه

```
curl -sS -m 120 -X POST \
  -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' \
  https://<worker-url>/v1/admin/migrate
```

بيطبّق كل الترحيلات المستنية بالترتيب، ومسجّل في `schema_migrations`.

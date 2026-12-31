# عقد الجزء ١٠ — المراقبة والنسخ والاستعادة

## سجل الأخطاء

| المسار | الطريقة | الصلاحية | التفاصيل |
|---|---|---|---|
| `/v1/admin/error-report` | GET | `settings.edit` + دور `ops` | تقرير الأخطاء. بارامترات اختيارية: `from` و`to` (`YYYY-MM-DD` أو ISO 8601، الافتراضي آخر ٢٤ ساعة) و`limit` (١–٢٠٠، افتراضي ٥٠). الرد: `{from, to, total, by_path: [{path, count}], recent: [{at, environment, path, method, message}]}`. تاريخ بصيغة غلط أو `limit` مش رقم = ٤٢٢. غير مدير التشغيل = ٤٠٣، ومن غير توكن = ٤٠١ |

**الكتابة:** كل خطأ ٥٠٠ بيتكتب صف في `error_log` من حدود الخطأ في `lib.rs` — `environment`, `path`,
`method`, `message` (منقّحة بـ`log::redact`)، `at` تلقائي. **أفضل جهد:** لو الكتابة نفسها فشلت
(القاعدة هي المشكلة) الرد ما بيتغيّرش ولا بيتأخر. مفيش أي سر ولا رقم قومي ولا تليفون في السجل.

## النسخ الاحتياطي

| المسار | الطريقة | الصلاحية | التفاصيل |
|---|---|---|---|
| `/v1/admin/backup-run` | POST | هيدر `x-migrate-token` (زي `run-jobs`) | تشغيل تصدير فورًا. الرد: `{status, day, tables, rows, bytes, verified}`. `status` = `verified` (اتقرا الـmanifest وعدد الصفوف طابق) أو `done` (مكتوب وما اتطابقش) أو `skipped` (فيه تشغيل ناجح النهاردة) |
| `/v1/admin/backup-runs` | GET | `settings.edit` + دور `ops` | آخر ٣٠ تشغيل: `{runs: [{id, at, env, file_key, bytes, row_counts, verified_at, restore_tested_at, status, note}]}` |

**الجدول:** `backup_runs` (`0070`) — `id`, `at`, `env`, `file_key`, `bytes`, `row_counts_json`,
`verified_at`, `restore_tested_at`, `status` (`pending`/`done`/`failed`/`verified`), `note`.

**التخزين:** Tigris (متوافق S3). كل جدول بيتصدّر JSONL مقسّم chunks، بيتضغط، وبيترفع بمفتاح
`backup/<YYYY-MM-DD>/<table>/<NNN>.jsonl.gz` + `manifest.json` فيه عدد صفوف كل جدول والبصمة.
**التحقق:** بعد الرفع بيُقرا الـmanifest من التخزين تاني، وعدد صفوف كل جدول بيتطابق مع القاعدة،
وبعدها بس بيتسجل `verified_at`. «نسخة ما اتأكدتش مش نسخة».

**الجداول اللي بتتصدّر:** بيانات العمل بس. أي اسم بيبدأ بـ`_` أو `d1_` مش بيانات عمل، وكمان
`sqlite_*` و`schema_migrations`. السبب إن D1 بيحط جدول داخلي `_cf_KV` (`WITHOUT ROWID`) في كل
قاعدة إنتاج، و`db-check` بيسيب `d1_check_scratch` — والاتنين مش بيانات النظام. (عطل الإنتاج
٣١ ديسمبر ٢٠٢٦: `_cf_KV` عدّى الفلتر القديم اللي كان بيستثني `_test%` بس.)

**مسار القراءة:** الجداول العادية بتتصدّر بـ`rowid` (keyset على `rowid`). أي جدول `WITHOUT ROWID`
مالوش `rowid` خالص (`SELECT rowid` عليه بيرجع `SQLITE_ERROR: no such column: rowid`)، فبيتصدّر
بـkeyset على **المفتاح الأساسي** بترتيبه، ولو مفيش مفتاح (حالة مش ممكنة عمليًا) بـ`LIMIT/OFFSET`.
الشكل بيتحدد من `sqlite_master.sql` + `pragma_table_info`، مش من افتراض.

**حد حجم الـchunk:** لما الـchunk يوصل ~١ ميجا، بيتقفل وبيتفتح واحد جديد من آخر صف اتكتب —
مش بيتوقف تصدير الجدول. (الخلط بين «الـchunk اتملى» و«الجدول خلص» كان بيقطع الجدول من غير ما
يبيّن، والتحقق كان بيمسكه بـ`verified = false`.)

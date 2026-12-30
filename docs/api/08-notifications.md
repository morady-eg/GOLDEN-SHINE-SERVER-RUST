# الجزء ٨ — الإشعارات والمهام المجدولة

كل إشعار بيتسجل الأول في `notifications` (in-app) بمفتاح فريد، وبعدها بيتحاول يتدفع push.
المهام المجدولة بتتنفذ من الـcron كل `jobs.run_interval_minutes`، وكل مهمة **آمنة التكرار**:
المفتاح الفريد هو اللي بيمنع التنفيذ المزدوج، مش التوقيت.

## ١) المسارات

| المسار | الصلاحية | بيعمل إيه |
|---|---|---|
| `POST /v1/me/push-tokens` | صاحب الحساب | يسجل توكن الجهاز أو يحدّثه (`token`, `platform`, `app_version`) |
| `DELETE /v1/me/push-tokens` | صاحب الحساب | يوقف التوكن (`active = 0`) |
| `GET /v1/me/notifications` | صاحب الحساب | قايمة الإشعارات + `unread_count` + `hide_after_read_minutes` |
| `POST /v1/me/notifications/:id/read` | صاحب الحساب | يسجل `read_at` |
| `POST /v1/admin/run-jobs` | توكن الترحيل (`x-migrate-token`) | يشغّل دورة **مفروضة** (بتتخطى فترة التشغيل) — للاختبار والمراقبة |
| `POST /v1/admin/tick` | توكن الترحيل (`x-migrate-token`) | نفس سلوك الـcron المجدول بالظبط: بيحترم `jobs.run_interval_minutes` وبيرجّع `last_run_at` |

## ٢) التوكنات
- التوكن الكامل **ما يطلعش في أي رد** — أول ٨ حروف بس (`token_prefix`).
- التوكن مسجل لحساب واحد: لو حساب تاني حاول يسجله → `409`.
- طول التوكن بين ٢٠ و٤٠٩٦ حرف، و`platform` واحد من `android`/`ios`/`web`، وإلا `422`.

## ٣) الإشعارات وأنواعها
| النوع | مين بيستلمه | إمتى | المفتاح الفريد |
|---|---|---|---|
| `expense_approved` | الموظف صاحب الطلب | عند الاعتماد النهائي (من الجزء ٥) | `expense_approved:<expense_id>` |
| `expense_rejected` | الموظف صاحب الطلب | عند الرفض (من الجزء ٥) | `expense_rejected:<expense_id>` |
| `expense_receipt_reminder` | الموظف صاحب الطلب | بعد `jobs.receipt_reminder_hours` (٣٠) من الاعتماد النهائي | `expense_receipt_reminder:<expense_id>` |
| `checkin_reminder` | الموظف | بعد بداية ورديته + `jobs.checkin_grace_minutes` (١٥) وما بصمش | `checkin_reminder:<employee>:<date>:<shift>` |
| `month_ready_to_close` | أصحاب `payroll.lock` | من أول يوم في الشهر اللي بعده، مرة كل يوم لحد ما يتقفل | `month_ready_to_close:<month>:<user>:<date>` |
| `device_new_login` | مدير التشغيل | من مسار الدخول (الجزء ١) | من الجزء ١ |

**قرارات ٣٠ ديسمبر:** تأكيد استلام المصاريف **ملغي** (`0004`) — تذكير الاستلام تذكير بس، وما بيغيّرش
حالة الطلب. `expense_autoconfirm` مش موجود. تذكير البصم مرة واحدة لكل (موظف + تاريخ + وردية).

## ٤) الحالات
- `notifications.status`: `queued` (مستني إرسال أو مفتاح Firebase) · `sent` (واحد على الأقل نجح) ·
  `failed` (كل المحاولات فشلت) · `no_device` (مفيش توكن نشط).
- `notifications.read_at`: بيتسجل لما الإشعار يتفتح. الاختفاء من القايمة بعد
  `notifications.hide_after_read_minutes` (٠ = فورًا)، والصف بيفضل في القاعدة.
- `jobs.status`: `pending` → `running` → `done`، أو `failed` (هتتعاد) لحد `max_attempts` (٣) وبعدها `dead`.
- مهمة فضلت `running` بعد ما `locked_until` خلص بترجع للطابور في الدورة اللي بعدها (قفلها اتسحب).
- **قفل المهمة (`jobs.lease`)**: الحجز بيدّي قفل جديد، و`finish_ok`/`finish_err` بيكتبوا بشرط
  `lease` لسه بتاعهم — العامل القديم اللي رجع بعد إعادة الحجز ما بيغيّرش حالة مهمة بقى مالكها غيره.
- **فترة التشغيل مؤثرة:** `cron_state` بيبدأ بصف (`1970-01-01`) من الترحيل، و`claim_slot` بيزرعه لو
  مش موجود — أول دورة على قاعدة جديدة بتشتغل من غير أي تدخل يدوي. `cron_state.last_run_at` بيتحجز ذريًا، والدورة المجدولة مش بتشتغل قبل
  `jobs.run_interval_minutes` من آخر تشغيل فعلي. `POST /v1/admin/run-jobs` بس هو اللي بيفرض دورة.
- **إشعارات `queued`/`failed` بتتعاد:** كل دورة بتحاول تدفع حتى ٥٠ إشعار (`queued` أو `failed`
  بمحاولات أقل من ٥)، بحجز ذري على `notifications.sending_until` — طلبان متزامنان ما بيبعتوش نفس
  الإشعار مرتين. فاللي اتسجل قبل ما مفتاح الإرسال يتوفر (أو فشل مرة) بيتبعت بعدين.
- **تذكير الاستلام بيتجدول جوه معاملة الاعتماد:** اعتماد المصروف بيكتب الإشعار **و**مهمة
  `expense_receipt_reminder` في نفس المعاملة؛ لو الإعداد ناقص (٥٠٠) أو الإدخال فشل، الاعتماد كله
  بيرجع — مفيش اعتماد من غير مهمة تذكير مسجلة.

## ٥) الدفع (FCM HTTP v1)
- بيدفع لكل التوكنات النشطة للمستخدم؛ فشل واحد ما يمنعش الباقي، والصف `sent` لو واحد نجح.
- سر `FCM_SERVICE_ACCOUNT` (JSON حساب خدمة) بيطلع access token (JWT موقّع RS256) ويبعت عبر
  `fcm.googleapis.com/v1`. **من غير السر**: مفيش إرسال، والإشعار بيفضل `queued` في القايمة.

## ٦) الإعدادات (كلها في `settings`، والقيمة الناقصة = ٥٠٠)
| المفتاح | القيمة | بتحكم في إيه |
|---|---|---|
| `jobs.run_interval_minutes` | ٥ | كل كام دقيقة الـcron بيشغّل دورة |
| `jobs.checkin_grace_minutes` | ١٥ | فترة السماح بعد بداية الوردية قبل تذكير البصم |
| `jobs.receipt_reminder_hours` | ٣٠ | ساعات بعد الاعتماد قبل تذكير الاستلام |
| `notifications.hide_after_read_minutes` | ٠ | دقايق بعد القراءة قبل الاختفاء من القايمة |

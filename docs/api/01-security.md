# عقد الـAPI — الجزء ١ (الأمان)

مكمل لعقد الجزء ٠ (`api/00-foundation.md`): نفس الرؤوس ونفس شكل الخطأ.

## قواعد المصادقة

- التوكن في `Authorization: Bearer <token>` بس. مفيش كوكيز، ومفيش توكن في URL.
- التوكن ٦٤ حرف hex (٣٢ بايت عشوائية)، بيتخزن في القاعدة كـSHA-256 بس.
- **جلسة واحدة لكل حساب**: أي دخول جديد بيلغي كل الجلسات السابقة (401 على القديمة).
- مدة الجلسة من الإعداد `security.session_ttl_hours` (١٢ ساعة افتراضيًا).
- **إعادة المحاولة من التطبيق:** لو الرد 5xx، التطبيق يعيد المحاولة **مرة واحدة** تلقائيًا قبل ما يعرض أي رسالة للموظف.

## POST /v1/bootstrap

تأسيس أول مدير تشغيل. محتاج هيدر `x-bootstrap-token` = السر `BOOTSTRAP_TOKEN`. مقفول تمامًا لو السر مش مضبوط.

**الطلب**
```json
{"mobile":"01000000001","password":"…","full_name":"اختياري"}
```

**201**
```json
{"user_id":"<uuid>","mobile":"01000000001","role":"ops"}
```

| الحالة | متى |
|---|---|
| 403 `forbidden` | التوكن غلط أو التأسيس مقفول |
| 409 `conflict` | فيه مستخدمين بالفعل |
| 422 `validation` | كلمة المرور أقصر من `security.password_min_length` |

## POST /v1/auth/login

**الطلب**
```json
{"mobile":"01000000001","password":"…","device_fingerprint":"<16-128 حرف>","platform":"android","device_name":"اختياري"}
```

**200**
```json
{"token":"<64 hex>","expires_at":"2026-12-29T09:43:28.207Z","must_change_password":false,
 "user":{"id":"<uuid>","mobile":"01000000001","role":"ops","employee_id":null},
 "permissions":["audit.view","employees.create","…"]}
```

| الحالة | متى | ملاحظة |
|---|---|---|
| 401 `unauthorized` | كلمة مرور غلط **أو** حساب مش موجود | نفس الرد بالظبط، ونفس التكلفة تقريبًا |
| 403 `forbidden` | الحساب موقوف | |
| 429 `too_many_requests` | ٣ محاولات فاشلة للحساب أو ٢٠ للـIP خلال ساعة | المحاولات بتتحسب من `login_attempts` |

## POST /v1/auth/logout

هيدر التوكن مطلوب. **200** `{"ok":true}`، والتوكن بيبقى باطل فورًا.

## GET /v1/me/permissions

**200** `{"role":"ops","permissions":["…"]}` — الصلاحيات الفعالة (صلاحيات الدور − المسحوبة + الممنوحة للمستخدم).
**401** لو التوكن باطل أو منتهي أو الجلسة اتلغت.

## POST /v1/auth/password

```json
{"current_password":"…","new_password":"…"}
```
**200** `{"ok":true}` — وكل الجلسات بتتقفل (بما فيها الحالية).
**401** لو كلمة المرور الحالية غلط. **422** لو الجديدة أقصر من الحد.

## الأخطاء الجديدة في الجزء ده

| `code` | HTTP | الرسالة العربية |
|---|---|---|
| `unauthorized` | 401 | الجلسة منتهية أو مش موجودة |
| `forbidden` | 403 | مش معاك صلاحية للعملية دي |
| `validation` | 422 | (رسالة الحقل) |
| `conflict` | 409 | (رسالة الحالة) |
| `too_many_requests` | 429 | محاولات كتير — استنى شوية وحاول تاني |

## لسه ما اتبناش في الجزء ده

`/v1/auth/reset`, `/v1/auth/reset/confirm`, `/v1/auth/devices`, `/v1/users`, `/v1/users/:id/block`, `/v1/users/:id/unblock`, `/v1/users/:id/permissions`. عقودهم بتتكتب مع كودهم.

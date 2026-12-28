# عقد الـAPI — الجزء ٠ (الأرضية)

ده العقد اللي فريق تطبيق Kotlin بيبني عليه. أي تغيير في أي حقل بيبدأ من هنا، مش من الكود.
آخر تحديث: ٢٨ ديسمبر ٢٠٢٦.

## قواعد عامة تنطبق على كل مسار

| البند | القاعدة |
|---|---|
| الأساس | `https://<host>/v1` — الإصدار في المسار |
| النقل | HTTPS بس. أي طلب على http بيترفض |
| الشكل | JSON بس، UTF-8، والرد دايمًا `application/json; charset=utf-8` |
| المصادقة | `Authorization: Bearer <session token>` — ممنوع كوكيز، وممنوع التوكن في URL أو query |
| التتبع | العميل يبعت `x-request-id` لو عايز، والسيرفر بيرجّعه في الرد وفي سجل الأخطاء |
| الحساب | السيرفر هو اللي بيحسب كل حاجة. العميل بيعرض وبيبعت بس |
| الحقول الزيادة | العميل لازم يتجاهل أي حقل مش عارفه، عشان نقدر نضيف حقول من غير ما نكسر التطبيق |

## رؤوس كل رد

```
content-type: application/json; charset=utf-8
cache-control: no-store
x-content-type-options: nosniff
x-frame-options: DENY
referrer-policy: no-referrer
cross-origin-resource-policy: same-site
permissions-policy: geolocation=(), microphone=(), camera=()
strict-transport-security: max-age=31536000; includeSubDomains
```

## شكل الخطأ

كل خطأ بيرجّع نفس الشكل، و`details` بيبقى `null` إلا لو العقد بيقول غير كده:

```json
{"error":{"code":"not_found","message":"المسار غير موجود","details":null}}
```

| `code` | HTTP | الرسالة العربية | إمتى |
|---|---|---|---|
| `not_found` | 404 | المسار غير موجود | مسار مش معروف |
| `method_not_allowed` | 405 | الطريقة غير مسموحة على المسار ده | المسار موجود والطريقة لأ. الرد بيشيل هيدر `allow` بالطرق المسموحة |
| `internal_error` | 500 | حصل خطأ غير متوقع — اتسجل في السجل | أي خطأ غير متوقع. مفيش تفاصيل للعميل |

رموز الجزء ١ وطالع (`unauthorized` 401، `forbidden` 403، `validation` 422، `conflict` 409، `too_many_requests` 429) بتتعرّف في عقد الجزء اللي بيستخدمها، وبنفس الشكل ده.

## GET /

رد تعريف الخدمة. مفيد للفحص السريع إن العنوان صح.

**200**

```json
{"service":"golden-shine-payroll","docs":"docs/plan.md","health":"/v1/health"}
```

## GET /v1/health

فحص حياة. مابيلمسش القاعدة ومابيتطلبش مصادقة.

**200**

| الحقل | النوع | معنى |
|---|---|---|
| `ok` | boolean | دايمًا `true` لما الرد 200 |
| `service` | string | `golden-shine-payroll` |
| `version` | string | نسخة التطبيق من متغير البيئة `APP_VERSION`، والافتراضي `0.1.0` |
| `deployment_id` | string \| null | معرّف النشر من `CF_VERSION_METADATA`، و`null` لو الربط مش موجود |
| `deployment_tag` | string \| null | وسم النشر، و`null` لو مش موجود |
| `environment` | string | `production` أو `staging` أو `local` (الافتراضي `local`) |
| `time` | string | وقت الرد UTC بصيغة ISO-8601 بالمللي ثانية، مثال `2026-12-28T20:40:07.442Z` |

```json
{"ok":true,"service":"golden-shine-payroll","version":"0.1.0","deployment_id":null,"deployment_tag":null,"environment":"local","time":"2026-12-28T20:40:07.442Z"}
```

**ملاحظة للتطبيق:** `deployment_id` و`deployment_tag` ممكن يبقوا `null` في أي بيئة. التطبيق ما يعتمدش عليهم في أي قرار.

## GET /v1/health — الطرق التانية

**405** مع `allow: GET` وشكل الخطأ المعتاد.

## أي مسار تاني

**404** بشكل الخطأ المعتاد. مفيش صفحات HTML، ومفيش إعادة توجيه.

## اللي التطبيق بيعمله مع الأخطاء

- 401 → يمسح الجلسة المحلية ويرجّع المستخدم لشاشة الدخول.
- 403 → رسالة «مش معاك صلاحية»، من غير خروج من الحساب.
- 422 → يعرض رسالة الحقل اللي السيرفر رجّعها.
- 429 → يستنى ويحاول تاني بعد شوية.
- 500 → رسالة عامة، والكود في اللوج يتبعت للدعم لو المستخدم اشتكى.

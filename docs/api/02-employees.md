# الجزء ٢ — الموظفون: واجهة الـAPI

الكود المختبر: `db1efa7`

كل المسارات تحت `/v1`، والتوثيق بتوكن الجلسة (`authorization: Bearer <token>`).
الأخطاء بترجّع `{ "error": { "code": ..., "message": ... } }`.

## الموظفون

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/employees` | POST | `employees.create` | الكود بيتولّد على السيرفر؛ أي `code` أو `department` في الجسم → **422** |
| `/v1/employees/import` | POST | `employees.create` | كل الصفوف أو مفيش؛ `dry_run` للفحص بس |
| `/v1/employees/:id` | GET | مصادقة + فلترة | ops/deputy كل حاجة، gs موظفينه بس، والموظف ملفه بس |
| `/v1/employees/:id` | PATCH | `employees.edit` | الكود/القسم/الموبايل/الرقم القومي → 422 |
| `/v1/employees/:id` | DELETE | `employees.delete` | كل حاجة بتتشال، والكود يفضل محجوز |
| `/v1/employees/:id/status` | POST | `employees.edit` | `active ↔ suspended → left`، و`left` نهائية |
| `/v1/employees/:id/salary` | POST | `employees.salary.edit` | السريان من أول الشهر اللي بعده؛ الموظف نفسه → 403 |
| `/v1/employees/:id/photo` | PUT | `employees.edit` أو صاحب الملف | نوع وحجم ومحتوى بيتفحصوا |
| `/v1/employees/:id/id-cards/:side` | PUT | `employees.edit` | `front`/`back`، وgs ممنوع |

## المرجعيات

| المسار | الميثود | الصلاحية |
|---|---|---|
| `/v1/job-titles` | POST | `employees.edit` |
| `/v1/sites` | POST | `employees.edit` |
| `/v1/sites/:id/close` | POST | `employees.edit` |
| `/v1/shifts` | POST | `employees.edit` |

إغلاق الموقع مش حذف: `status = closed`، وموظفينه بيبقوا `site_id = NULL`.

## الأكواد

| الحالة | المعنى |
|---|---|
| 422 | بيانات غلط (كود أو قسم من العميل، مرجع مش موجود، صف استيراد فيه خطأ) |
| 403 | مفيش صلاحية، أو الموظف بيحاول يعدّل مرتبه، أو gs بيحاول يقرا بطاقة |
| 409 | تكرار (موبايل/رقم قومي)، انتقال حالة غير مسموح، نفس علامة الطلب، نفس تاريخ سريان المرتب |
| 404 | الموظف أو الموقع مش موجود |
| 401 | توكن مش سليم |

## الاستيراد

```json
{
  "dry_run": true,
  "rows": [
    {
      "name_ar": "اسم الموظف",
      "mobile": "01000000000",
      "national_id": "29001011234567",
      "job": "معرّف-أو-اسم-الوظيفة",
      "shift": "معرّف-أو-اسم-الوردية",
      "hired_at": "2026-12-01",
      "site": "اختياري",
      "supervisor_code": "اختياري",
      "weekly_off_day": 5
    }
  ]
}
```

الرد عند وجود أخطاء (ومفيش أي كتابة):

```json
{ "ok": false, "total": 4, "valid": 1,
  "errors": [{ "row": 2, "field": "mobile", "reason": "مكرر جوه الملف" }] }
```

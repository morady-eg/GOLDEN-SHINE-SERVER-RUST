# الجزء ٣ — المواقع والورديات: واجهة الـAPI

الكود المختبر: `281cf1a`

كل المسارات تحت `/v1`، والتوثيق بتوكن الجلسة (`authorization: Bearer <token>`).
الرد كائن مباشر من غير غلاف `ok` (زي الجزء ٢). الأخطاء `{ "error": { "code": ..., "message": ... } }`.

## المواقع

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/sites` | GET | `sites.view` | فلتر `?status=active\|closed`، وكل موقع معاه `active_employees`؛ المشرف العام بيشوف مواقعه بس |
| `/v1/sites/:id` | GET | `sites.view` | الموقع + `shifts` (الأساسية الأول) + `employees` + `supervisor`؛ بره النطاق = 404 |
| `/v1/sites` | POST | `sites.edit` | اسم ٢..٨٠، `lat` ±٩٠، `lng` ±١٨٠، `radius_m` ٥٠..١٠٠٠ (افتراضي ١٥٠)، النقطة التانية مع بعضها وبفرق ≤ ٥٠٠ متر |
| `/v1/sites/:id` | PATCH | `sites.edit` | تعديل جزئي؛ موقع مقفول = 409 |
| `/v1/sites/:id/close` | POST | `sites.close` | `reason` إجباري (≤ ٢٠٠ حرف)؛ بيشيل المشرف ويحوّل موظفينه لـ`site_id = NULL` في معاملة واحدة |
| `/v1/sites/:id/shifts` | PUT | `sites.edit` | `shift_ids` بحد أقصى **٢**، والأولى أساسية؛ شيل وردية عليها موظفين = 409 |
| `/v1/sites/:id/supervisor` | PUT | `sites.edit` | `employee_id` لازم `can_supervise = 1` ونشط؛ `null` = إزالة |

## الورديات

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/shifts` | GET | `shifts.view` | مرتبة بوقت البداية |
| `/v1/shifts` | POST | `shifts.edit` | `start_time` بصيغة `HH:MM`، `duration_min` ٦٠..١٤٤٠ |
| `/v1/shifts/:id` | PATCH | `shifts.edit` | الاسم/البداية/المدة/`active` |

## الأكواد

| الحالة | المعنى |
|---|---|
| 422 | تحقق فاشل (اسم، إحداثيات، نطاق، وقت بداية، مدة، وردية مش موجودة، موظف مش مشرف) |
| 409 | تكرار اسم، موقع مقفول، موقع مقفول بالفعل، وردية عليها موظفين، مشرف مش على رأس العمل |
| 404 | الموقع/الوردية/الموظف مش موجود، أو الموقع بره نطاق المشرف |
| 403 | مفيش صلاحية |
| 401 | توكن مش سليم |

## تغيير عن الجزء ٢

مسارات المواقع والورديات كانت مفتوحة في الجزء ٢ بـ`employees.edit`. بقت بمفاتيح المرجع:
`sites.view` / `sites.edit` / `sites.close` / `shifts.view` / `shifts.edit` (قرار محمد، ٢٩ ديسمبر ٢٠٢٦).

## قواعد الوقت

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/attendance-rules` | GET | `attendance.view.all` | القاعدة العامة (صف `global`) + كل الاستثناءات |
| `/v1/attendance-rules` | PATCH | `attendance.rules.edit` | حدود كل حقل (سماحية ٠..١٢٠، نافذة قبل ٠..٢٤٠، بعد ٣٠..٧٢٠، السويتش ٠/١، راحة ٠..٨، معدل التأخير ٠..١٠٠٠٠٠ قرش)، والشرائح مرتبة تصاعديًا (≤ ٢٠)؛ مفيش تغيير = 422 |
| `/v1/attendance-rules/effective` | GET | `attendance.view.all` | `?site_id=` أو `?employee_id=`؛ بيرجّع القيم السارية + `sources` لكل قيمة (`global` / `group:<id>` / `site:<id>`) |
| `/v1/attendance-rules/overrides/:scopeType/:scopeId` | PUT | `attendance.rules.edit` | `scopeType` = `site`/`group`، `{field, value}` |
| `/v1/attendance-rules/overrides/:scopeType/:scopeId?field=` | DELETE | `attendance.rules.edit` | مفيش استثناء بالحقل ده = 404 |
| `/v1/site-groups` | GET | `attendance.view.all` | المجموعات بمواقعها (بعد نطاق المشرف) |
| `/v1/site-groups` | POST | `attendance.rules.edit` | اسم ٢..٦٠، مكرر = 409 |
| `/v1/site-groups/:id/sites` | PUT | `attendance.rules.edit` | استبدال كامل للعضوية؛ الموقع في **مجموعة واحدة**، ولو تابع لمجموعة تانية = 409 |

**الأخص بيغلب:** عام ← مجموعة ← موقع، والموقع يغلب المجموعة دايمًا. لو الموقع في أكتر من مجموعة (حماية)، الأحدث تعديلًا في الاستثناءات هو اللي يغلب.

**حساب النافذة:** دالة `shift_window` في `src/parts/03_time/rules.rs` بترجّع `opens_at` و`closes_at` من بداية الوردية، باختبارات وحدة على ١٥ دقيقة قبل و٣ ساعات بعد، ووردية بتعدي نص الليل. تصنيف البصمة نفسه (`classify`) في الجزء ٤ بقرار محمد.

# الجزء ٤ — بند ١: الصلاحيات (واجهة الـAPI)

الكود المختبر: `33bdd12` على فرع `fix/part4-blockers` (الصلاحيات + طلبات الموافقة + حد رتبة المفاتيح + الإعدادات + الراحة + البصمة والمراجعة).
بعد إغلاق موانع مراجعة ٣٠ ديسمبر (snapshot موافقة الراحة، ذرية الحدود، تعادل الورديات، توحيد مسار المراجعة).

كل المسارات تحت `/v1`، والتوثيق بتوكن الجلسة. الرد كائن مباشر من غير غلاف `ok`.

**القاعدة:** مدير التشغيل (`ops`) بس اللي يشوف كتالوج المفاتيح ويعدّل افتراضي أي دور.
أي دور تاني — حتى لو معاه `permissions.edit` — بياخد **403**. كل تعديل بيتسجل في `audit_log`.

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/permissions` | GET | ops بس | الكتالوج بأقسامه: `key`, `section`, `label_ar`, `is_sensitive`, `min_rank` |
| `/v1/roles` | GET | ops بس | الأدوار ورتبها ومفاتيحها الافتراضية |
| `/v1/roles/:code/permissions` | PUT | ops بس | `{grant: [], revoke: []}`؛ مفتاح مش موجود = 422، مفتاح حساس (`is_sensitive = 1`) لدور رتبته أقل من `min_rank` بتاعه = 422 (الستة `final.*` حدها المشرف العام بعد `0052`، وباقي الحساس من نائب المدير)، وسحب أي مفتاح من دور ops = 422 |
| `/v1/users/:id/permissions` | PUT | `permissions.edit` + فحوص الرتبة | موجود من الجزء ١: استثناء شخصي بيغلب افتراضي الدور (`user_permissions` grant/revoke) |

**الترتيب الفعلي للصلاحية:** استثناء الشخص (revoke) ← افتراضي الدور + استثناء الشخص (grant).
**الحساس:** مفاتيح أقسام المرتبات والاعتمادات والأمان (`is_sensitive = 1`) حدها `min_rank` بتاعها: الستة `final.*` بقت `min_rank = 1` في `0052` (المشرف العام وأعلى)، والباقي `min_rank = 2` (نائب المدير وأعلى). ops دايمًا فوق القيد.

## طلبات الموافقة (تكملة بند ١)

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/approvals` | GET | توكن جلسة | ops بيشوف كل الطلبات (آخر ٢٠٠)، وأي حد تاني بيشوف طلباته هو بس |
| `/v1/approvals/:id/approve` | POST | ops أو حامل `final.<النوع>` | `{reason?}`؛ الاعتماد نهائي وبيتطبّق التغيير في نفس المعاملة. طلب مش `pending` = 409، واللي بيعتمد طلبه هو = 403 |
| `/v1/approvals/:id/reject` | POST | نفس السابق | `{reason?}`؛ المرفوض يفضل مرفوض (أي اعتماد بعده = 409) |

**الأفعال اللي بتتحوّل لطلب:** تعديل موقع الموظف (`site_transfer`) وتغيير ورديته (`work_time_change`)
من `PATCH /v1/employees/:id`. الرد `202`:

```json
{"status": "pending_approval", "request_ids": ["..."], "employee_id": "..."}
```

ومفيش أي تعديل بيتنفّذ قبل الاعتماد. حامل مفتاح `final.<النوع>` (أو ops) بينفّذ مباشرة بالرد العادي.

**خلط التعديلات:** لو النداء فيه تعديل حساس + تعديل تاني (اسم/وظيفة/مشرف/يوم راحة/تاريخ تعيين)
واللي بيعمل مش حامل المفتاح، النداء بيترفض **422** — الطلب بيحمل نوع واحد، وده بيمنع إن تعديل يضيع بصمت.

**الأنواع الأربعة التانية** (`expenses` / `weekly_leave` / `attendance_review` / `extra_shifts`)
الجدول والاعتماد جاهزين لها، ومساراتها بتتبني في أجزائها.

## إعدادات السيرفر (القاعدة: مفيش رقم في الكود)

الكتالوج الكامل (كل مفتاح ونوعه وافتراضيه ومصدره) في `docs/settings-catalogue.md`.

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/settings` | GET | `settings.edit` + دور `ops` | كل الإعدادات الفعالة: `key`, `value`, `value_type`, `section`, `label_ar`, `min`, `max`, `default`, `deprecated`, `source`, `updated_at`. قواعد الحضور بتيجي بمفاتيح `attendance.*` ومصدرها `attendance_rules` |
| `/v1/settings/:key` | PUT | نفس السابق | `{value}`؛ بيتحقق من النوع ومن `min_value`/`max_value` في القاعدة. مفتاح مش موجود = 404، قيمة بره الحدود أو بنوع غلط أو زي ما هي = 422، وكل تعديل بيتسجل في `audit_log` (`settings.updated`) بالقيمة القديمة والجديدة |
| `/v1/settings/:key/reset` | POST | نفس السابق | مفيش جسم. بيرجّع الإعداد لافتراضيها من القاعدة (`settings.default_value` / `rule_limits.default_value`، ترحيل `0069`)؛ الرد: `{key, value, old_value, default, source, reset}`. القيمة أصلاً على الافتراضي = 422، مفتاح مش موجود = 404، افتراضي غير مسجّل أو بره حدوده = 500، إعداد ملغي = 422. كل إعادة بتتسجل في `audit_log` (`settings.reset`) |

**قيمة واحدة، مكان واحد:** القيم اللي ليها استثناء لكل موقع أو مجموعة (السماحية، نافذة البصمة،
سويتش الخصم وشرائحه، أيام الراحة في الشهر) مكانها `attendance_rules` + `rule_overrides`، وبتتقرا
وتتعدل من نفس الواجهة دي بمفاتيح `attendance.*` — مفيش نسخة تانية منها في `settings`.

**بلا قيمة افتراضية مخبّية:** أي قراءة داخلية لقيمة إعداد بترجع ٥٠٠ لو الصف مش موجود أو نوعه غلط
أو قيمته بره حدودها. الأمثلة اللي كانت ثابتة في الكود وبقت إعدادات: طول كلمة المرور، حد محاولات
الحساب، حد محاولات الـIP، حد أكواد إعادة التعيين، ومدة الجلسة.

## طلبات الراحة الأسبوعية (بند ٢)

نوع واحد بس: يوم الراحة الأسبوعي. القيم كلها إعدادات (`leave.*`) — مفيش رقم في الكود.

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/leaves` | POST | `leaves.request.own` (الموظف لنفسه) | `{date}`؛ ممنوع في الماضي أو بره نافذة `leave.request_window_weeks` (422)، موظف له يوم ثابت = 409، تعدّي الحد الأسبوعي أو الشهري = 409، اليوم مسجّل راحة بالفعل = 409، وبعد ترك العمل أو الإيقاف = 403 |
| `/v1/leaves/:id` | PATCH | `leaves.approve` + نطاق المشرف | `{date}`؛ المشرف العام يغيّر يوم طلبات موظفينه وهو معلّق، وops أي طلب؛ الطلب المحسوم = 409 |
| `/v1/leaves/:id/approve` | POST | `leaves.approve` | ops أو حامل `final.weekly_leave` = اعتماد نهائي (200) وينشئ يوم راحة معتمد؛ المشرف العام من غير المفتاح = **202** `pending_approval` + `request_ids` («جاري المراجعة») |
| `/v1/leaves/:id/reject` | POST | نفس السابق | `{reason?}`؛ نفس التدفق، والنتيجة مرفوض والطلب مايتعتمدش بعده (409) |
| `/v1/rest-days/:id/cancel` | POST | ops بس | `{reason}` إجباري (٣ أحرف على الأقل)؛ اليوم المعتمد مدفوع إلا لو اتلغى بسبب، والملغي مش معتمد = 409 |
| `/v1/leaves?employee_id=&month=YYYY-MM` | GET | `attendance.view.all` + نطاق المشرف | طلبات الشهر + أيام الراحة المعتمدة/الملغية (التقويم) |

**التدفق:** الموظف يطلب → المشرف العام يعتمد مبدئي (`202`، «جاري المراجعة») → ops يعتمد في
`/v1/approvals/:id/approve` فينفّذ اليوم في نفس المعاملة. حامل `final.weekly_leave` بيختصر الخطوة.
**الرصيد البديل:** لو الموظف بصم في يوم راحة معتمد، الجزء ٤ بيسجّل اليوم كحضور + راحة حضرها +
رصيد بديل (`rest_day_substitutes`)؛ استهلاك الرصيد في حساب المرتب (الجزء ٦).

## البصمة والتصنيف وحالة اليوم (بند ٣)

| المسار | الميثود | الصلاحية | ملاحظات |
|---|---|---|---|
| `/v1/attendance/check-in` | POST | `attendance.checkin` (الموظف لنفسه) | `{lat, lng, accuracy_m, captured_at, offline?, site_id?, client_uuid?}`. بره كل المواقع = **422 `out_of_site_range`**، قراءة أقدم من `attendance.max_reading_age_seconds` = 422، بصمة تانية في نفس اليوم = 409. الرد: `work_date`, `status`, `late_minutes`, `needs_review`, `review_reason`, `counts_as_paid_day`, `rest_day` |
| `/v1/attendance/:id/review/approve` | POST | `attendance.review.approve` | ops أو `final.attendance_review` = نهائي؛ المشرف العام = **202** `pending_approval`؛ البصمة اللي مش في المراجعة = 409 |
| `/v1/attendance/:id/review/reject` | POST | `attendance.review.reject` | `{reason?}`؛ اليوم يبقى **غياب** وما بيتحسبش |
| `/v1/attendance/:id/review/edit` | POST | `attendance.review.edit` | `{check_in_at?, shift_id?, reason?}`؛ اليوم يبقى حضور، والقيمة القديمة محفوظة في `original_json` وبتظهر في `original` |
| `/v1/attendance/day?employee_id=&date=` | GET | `attendance.view.all` أو `attendance.view.own` لنفسه | `present` / `late` / `absent` / `rest` / `review` / `not_recorded` / `outside_employment` |
| `/v1/attendance/calendar?employee_id=&month=` | GET | نفس السابق | كل أيام الشهر بحالتها |

> **H-01 (٢ يناير ٢٠٢٧):** المسارين بقوا مصادقة + فحص نطاق واحد (`can_view`)، فصاحب البصمة
> بمفتاح `attendance.view.own` بيقرا `day` و`calendar` بتوعه. قبل كده كانوا بيطلبوا
> `attendance.view.all` فيرفضوه ٤٠٣ رغم إن التوثيق بيقول العكس.

**قواعد التصنيف (كل قيمة من الإعدادات):** النطاق لكل موقع (`sites.radius_m` + النقطة التانية)،
`attendance.max_accuracy_m` (الحد شامل)، `attendance.max_reading_age_seconds`، `attendance.review_on_offline`،
`attendance.nearest_shift_max_minutes`، `attendance.nearest_shift_tie_minutes`،
`attendance.review_when_site_has_no_shifts`، `attendance.reject_outside_company`،
`attendance.reject_out_of_site`، ونافذة الوردية والسماحية من `attendance_rules`.

## حارس كلمة السر المؤقتة (C-02، ٢ يناير ٢٠٢٧ — الخيار أ)

الحارس بيتطبق على **حسابات الإدارة بس**: `ops` و`deputy`. أي حساب إداري لسه على كلمة السر
المؤقتة (`must_change = 1`) مسموح له **بس** بـ`POST /v1/auth/password` و`POST /v1/auth/logout`؛
كل مسار تاني — بما فيه `/v1/me/permissions`، `/v1/me/notifications` وملخصها وتعليم المقروء،
`push-tokens`، `auth/devices`، `devices/:id/block`، `devices/:id/approve`،
و`users/:id/reset-password` — بيرجع **٤٠٣**.

**الموظف والمشرف العام** على كلمة سر مؤقتة بيعدّوا عادي: بيدخلوا ويبصموا ويشتغلوا من غير
شاشة تغيير كلمة سر (شاشة التغيير اتشالت من التطبيق في 216)، وقفلهم كان هيقفلهم عن الشغل كله.

الحارس واحد في `current_user`، والاستثناءان بيستخدموا `current_user_session`.

**`must_change` عند إنشاء الحساب:** الحقل اختياري في `POST /v1/users` — اللي عنده صلاحية
إنشاء حساب (مدير التشغيل) يقدر يحدده. ده قرار مدير التشغيل ومفيش منع في الكود.

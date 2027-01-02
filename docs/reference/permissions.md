# الصلاحيات — القائمة المعتمدة

اعتمدها مدير التشغيل قسم قسم في ٢٨ ديسمبر ٢٠٢٦. أي تغيير بعد كده يحتاج اعتماده تاني.

- **العدد:** ٥٥ مفتاح في ١٢ قسم.
- **مدير التشغيل:** كل المفاتيح، وهو الوحيد اللي بيوزّعها.
- **نائب المدير العام (مدير الحسابات):** بيشوف كل حاجة من غير تعديل، وبيعتمد قفل الشهر. مش بيشوف سجل التدقيق.
  *(معدّل ٢٨ ديسمبر ٢٠٢٦: الدور ده حلّ محل «المدير العام» اللي اتشال بالكامل — قرار ١٤–١٦ و٣٠.)*
- **المشرف العام:** موظفينه بس، وكل اللي بيعمله معلّق على اعتماد مدير التشغيل إلا لو مدير التشغيل فتحله مفتاح `final.*`.
- **الموظف:** ٣ مفاتيح ثابتة بس.
- ⭐ = مفتاح حساس.

| المفتاح | القسم | الاسم | مين معاه | حساس |
|---|---|---|---|---|
| `employees.view` | employees | يشوف ملفات الموظفين | التشغيل، العام، المشرف |  |
| `employees.create` | employees | يضيف موظف | التشغيل |  |
| `employees.edit` | employees | يعدل بيانات موظف | التشغيل |  |
| `employees.delete` | employees | يحذف موظف نهائيًا | التشغيل | ⭐ |
| `employees.salary.view` | employees | يشوف المرتب | التشغيل، العام | ⭐ |
| `employees.salary.edit` | employees | يعدل المرتب وسعر التطبيقات | التشغيل | ⭐ |
| `attendance.view.all` | attendance | يشوف حضور كل الموظفين | التشغيل، العام، المشرف |  |
| `attendance.manual` | attendance | يسجل حضور يدوي | التشغيل |  |
| `attendance.review.approve` | attendance | يعتمد بصمة في المراجعة | التشغيل، المشرف |  |
| `attendance.review.edit` | attendance | يعدل بصمة في المراجعة (الأصل محفوظ) | التشغيل، المشرف |  |
| `attendance.review.reject` | attendance | يرفض بصمة (تبقى غياب) | التشغيل، المشرف |  |
| `attendance.rules.edit` | attendance | يعدل قواعد الوقت والسماح | التشغيل | ⭐ |
| `payroll.view` | payroll | يشوف ملخص الشهر | التشغيل، العام | ⭐ |
| `payroll.compute` | payroll | يشغّل حساب الشهر | التشغيل | ⭐ |
| `payroll.payslip.own` | payroll | يشوف كشفه هو | التشغيل، الموظف |  |
| `payroll.payslip.all` | payroll | يشوف كشوف كل الموظفين | التشغيل، العام | ⭐ |
| `payroll.lock` | payroll | يقفل/يفتح شهر | التشغيل، العام | ⭐ |
| `expenses.request.own` | expenses | يطلب مصاريف لنفسه | التشغيل، الموظف |  |
| `expenses.request.for_employee` | expenses | يطلب مصاريف لموظف (التشغيل: أي موظف، المشرف: موظفينه) | التشغيل، المشرف |  |

> **قرار ٢ يناير ٢٠٢٧:** الصلاحية دي كانت اتشالت من دور التشغيل في الترحيل `0016` (قرار ٢٨ ديسمبر ٢٠٢٦)،
> ورجعت له في الترحيل `0079`. المشرف العام زي ما هو: موظفينه بس (`gs_owns`).
| `expenses.approve.first` | expenses | موافقة أولى | التشغيل، المشرف |  |
| `expenses.approve.final` | expenses | اعتماد نهائي | التشغيل | ⭐ |
| `expenses.cancel` | expenses | يلغي طلب | التشغيل |  |
| `penalties.view` | penalties | يشوف الجزاءات | التشغيل، العام، المشرف |  |
| `penalties.create` | penalties | يوقّع جزاء | التشغيل، المشرف |  |
| `penalties.cancel` | penalties | يلغي جزاء بسبب | التشغيل |  |
| `penalties.catalog.edit` | penalties | يعدل كتالوج الجزاءات | التشغيل | ⭐ |
| `penalties.apply.team` | penalties | يوقّع جزاء على موظفيه بس | التشغيل، المشرف |  |
| `bonuses.view` | bonuses | يشوف المكافآت | التشغيل، العام، المشرف، الموظف |  |
> **نطاق القوائم المالية (H-02، ٢ يناير ٢٠٢٧):** رؤية **كل** السجلات في المكافآت والتطبيقات
> والجزاءات محكومة بمفتاح العرض (`bonuses.view` / `extra_shifts.view` / `penalties.view`)
> مع دور التشغيل/النائب — مش بمفتاح الإنشاء أو الاعتماد أو الإلغاء. غير كده القائمة بتضيق
> على نطاق المستخدم (المشرف: موظفينه، الموظف: سجلاته).
> **المصاريف** استثناء موثّق: مفيهاش مفتاح عرض مستقل، والقائمة بتستخدم `expenses.approve.final`
> لتحديد رؤية الكل — وده محتاج قرار صاحب النظام لو عايز مفتاح عرض منفصل.

| `bonuses.create` | bonuses | يضيف مكافأة بسبب | التشغيل |  |
| `bonuses.cancel` | bonuses | يلغي مكافأة بسبب | التشغيل |  |
| `extra_shifts.view` | extra_shifts | يشوف التطبيقات | التشغيل، العام، المشرف |  |
| `extra_shifts.create` | extra_shifts | يسجل تطبيق | التشغيل، المشرف |  |
| `extra_shifts.approve.first` | extra_shifts | موافقة أولى | التشغيل، المشرف |  |
| `extra_shifts.approve.final` | extra_shifts | اعتماد نهائي | التشغيل | ⭐ |
| `extra_shifts.price.edit` | extra_shifts | يعدل سعر التطبيق | التشغيل | ⭐ |
| `sites.view` | sites | يشوف المواقع | التشغيل، العام، المشرف |  |
| `sites.edit` | sites | يضيف/يعدل موقع | التشغيل |  |
| `sites.close` | sites | يقفل موقع | التشغيل | ⭐ |
| `shifts.view` | shifts | يشوف الورديات | التشغيل، العام، المشرف |  |
| `shifts.edit` | shifts | يضيف/يعدل وردية | التشغيل |  |
| `contracts.view` | sites | يشوف عقود المواقع وتنبيهاتها | التشغيل، العام |  |
| `reports.attendance` | reports | تقرير حضور | التشغيل، العام، المشرف |  |
| `reports.payroll` | reports | تقرير مرتبات | التشغيل، العام | ⭐ |
| `reports.expenses` | reports | تقرير مصاريف | التشغيل، العام، المشرف |  |
| `reports.export` | reports | تصدير | التشغيل، العام |  |
| `final.expenses` | final | يعتمد مصاريف بدون اعتماد مدير التشغيل | التشغيل | ⭐ |
| `final.weekly_leave` | final | يعتمد الراحة الأسبوعية | التشغيل | ⭐ |
| `final.attendance_review` | final | يعتمد بصمات المراجعة | التشغيل | ⭐ |
| `final.extra_shifts` | final | يعتمد التطبيقات | التشغيل | ⭐ |
| `final.work_time_change` | final | يغيّر وقت عمل موظف | التشغيل | ⭐ |
| `final.site_transfer` | final | ينقل موظف بين المواقع | التشغيل | ⭐ |
| `users.view` | security | يشوف الحسابات | التشغيل، العام |  |
| `users.edit` | security | يوقف/يفتح حساب | التشغيل | ⭐ |
| `permissions.edit` | security | يوزّع المفاتيح | التشغيل | ⭐ |
| `audit.view` | security | يشوف سجل التدقيق | التشغيل | ⭐ |

## مفاتيح الاعتماد النهائي

`final.expenses`، `final.weekly_leave`، `final.attendance_review`، `final.extra_shifts`، `final.work_time_change`، `final.site_transfer`

كلها لمدير التشغيل افتراضيًا. لما يفتح واحدة لمشرف عام، المشرف بقى يقدر يعتمد النوع ده بدون اعتماد مدير التشغيل — لكل شخص لوحده، ولكل نوع لوحده.

## اللي اتغير عن المسودة الأولى

1. اتشال `expenses.confirm_receipt` — مفيش خطوة تأكيد استلام من الموظف؛ الطلب بيخلص عند الاعتماد النهائي.
2. `payroll.lock` بقى للمدير العام مع مدير التشغيل.
3. `audit.view` اتشال من نائب المدير العام (كان من المدير العام قبل ٢٨ ديسمبر ٢٠٢٦).

> **`must_change` (٢ يناير ٢٠٢٧):** إنشاء حساب (`POST /v1/users`) بيقبل `must_change`
> اختياريًا، فمدير التشغيل يقدر ينشئ حساب جاهز من غير كلمة سر مؤقتة. الحارس على الكلمة
> المؤقتة بيتطبق على `ops` و`deputy` بس (قرار صاحب النظام، الخيار أ) — الموظف والمشرف
> بيدخلوا ويشتغلوا عادي.

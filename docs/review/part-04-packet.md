# الجزء ٤ — ملف المراجعة

الكود المختبر: `33bdd12` على فرع `fix/part4-blockers` (الجزء ٤ كامل) — تفاصيل التشغيل في `docs/review/test-report.md`.
آخر تشغيل كامل موثّق: ١٩٧ فحص ناجح / ٠ فاشل على `160d33d`، وبعده `tests/blockers_part4.test.mjs`
(٨ اختبارات لموانع مراجعة ٣٠ ديسمبر) كلها خضراء على `33bdd12`. الترحيلات: `0051`–`0059`.

## بند ١ — الصلاحيات (خلص)

| # | القاعدة | الإثبات | الاختبار |
|---|---|---|---|
| ١ | مدير التشغيل بس بيشوف كتالوج المفاتيح | `04_attendance/permissions.rs` (`list_permissions` + `require_ops`) | `permissions_part4.test.mjs` — بند ١ (الكتالوج ٢٠٠ لـops، ٤٠٣ لـgs) |
| ٢ | مدير التشغيل بس بيعدّل افتراضي الدور | `set_role_permissions` | نفس الملف (gs ٤٠٣ على التعديل) |
| ٣ | المفتاح الحساس ما يتفتحش لدور غير ops | `is_sensitive` + `min_rank` | نفس الملف (`attendance.rules.edit` لدور gs = ٤٢٢) |
| ٤ | ops ما يتقفلش عليه مفتاح | `set_role_permissions` (رفض أي revoke لدور ops) | نفس الملف (٤٢٢) |
| ٥ | المنح للدور بيوصل للمشرف فورًا والسحب بيلغيه | `permissions_for` (role + person) | نفس الملف (`/v1/me/permissions` قبل/بعد) |
| ٦ | مفاتيح الجزء ٣ (`sites.view/edit/close`, `shifts.view/edit`) موجودة عند ops زي ما هي | — | نفس الملف (بند ١ الأخير) |

### بند ١ (تكملة) — طلبات الموافقة

| # | القاعدة | الإثبات | الاختبار |
|---|---|---|---|
| ٧ | فعل المشرف الحساس (نقل موقع/تغيير وردية) بيرجع `202` بحالة `pending_approval` + معرّف الطلب، ومفيش تنفيذ قبل الاعتماد | `src/parts/02_people/routes.rs` — `patch_employee` (بلوك «بند ٤-١ (تكملة)») + `approvals::create_request` | `tests/approvals_part4.test.mjs` — الاختبار ١ |
| ٨ | اعتماد ops نهائي وبينفّذ التغيير مرة واحدة | `04_attendance/approvals.rs` — `decide` + `apply_request` | نفس الملف — الاختبار ٢ |
| ٩ | ممنوع حد يعتمد طلبه هو | `decide` (فحص `requested_by_user_id == actor.id`) | نفس الملف — الاختبار ٢ |
| ١٠ | المرفوض يفضل مرفوض ومفيش تنفيذ | `decide` (شرط `status = 'pending'`) + حارس المعاملة | نفس الملف — الاختبار ٣ |
| ١١ | مفتاح `final.<النوع>` (أو ops) بينفّذ مباشرة من غير طلب | `approvals::can_bypass` + `KINDS` | نفس الملف — الاختبار ٤ |
| ١٢ | المشرف مايشوفش ولا يعتمد طلبات غيره | `list_requests` (ops = الكل، غيره = طلباته) + `decide` | نفس الملف — الاختبار ٥ |
| ١٣ | الطلبات في جدول منفصل `approval_requests`، وكل طلب/قرار بيتسجل في `audit_log` | `migrations/0051_approval_requests.sql` + `create_request`/`decide` | نفس الملف — الاختبارات ١–٣ |
| ١٤ | مفتاح `final.*` بيتفتح للمشرف العام (للدور أو لشخص) وبينفّذ مباشرة من غير طلب | `migrations/0052_final_keys_min_rank.sql` + فحص `min_rank` في `set_role_permissions` | نفس الملف — الاختبار ٦ |
| ١٥ | دور الموظف ما يقدرش يحمل أي مفتاح من الستة (لا بدور ولا بشخص) | نفس فحص `min_rank = 1` + فحص رتبة المستفيد في `set_permission` | نفس الملف — الاختبار ٧ |

**قرارات التنفيذ (تخزين وشكل فني):** جدول `approval_requests` منفصل عن `audit_log`، والرد `202`
بحالة `pending_approval` + `request_ids`، والقرار بيرجّع `applied` (التغيير اتنفّذ ولا لأ).
الأنواع الأربعة التانية (`expenses`/`weekly_leave`/`attendance_review`/`extra_shifts`) ليها نفس
الجدول والاعتماد، ومساراتها بتتبني في أجزائها.

## بند ٢ — طلبات الراحة (خلص)

| # | القاعدة | الإثبات | الاختبار |
|---|---|---|---|
| ١ | نوع واحد بس: يوم الراحة الأسبوعي، ومدفوع أو لأ من `leave.paid` | `04_attendance/leaves.rs` + `0053` | `leaves_part4.test.mjs` |
| ٢ | موظف ملفه فيه يوم ثابت = مفيش طلب | `create_leave` (فحص `weekly_off_day` + `leave.require_request_when_fixed`) | نفس الملف — الاختبار ١ (٤٠٩) |
| ٣ | الطلب من الموظف لنفسه بس | `create_leave` (بياخد `employee_id` من التوكن) | نفس الملف — الاختبار ١ |
| ٤ | الحد أسبوعيًا ١ وشهريًا ٤ من القاعدة | `check_limits` + `leave.weekly_limit`/`leave.monthly_limit` | نفس الملف — الاختبار ١ (طلب تاني = ٤٠٩) |
| ٥ | المشرف العام يغيّر اليوم وops يعتمد | `change_leave` + `decide_leave` | نفس الملف |
| ٦ | اعتماد المشرف مبدئي (٢٠٢ «جاري المراجعة») وops نهائي، و`final.weekly_leave` بيتجاوز | `decide_leave` + `approvals::create_request` | نفس الملف — الاختبار ٢ |
| ٧ | اليوم المعتمد يظهر في التقويم | `list_leaves` | نفس الملف — الاختبار ٢ |
| ٨ | المعتمد مدفوع إلا لو ops لغاه بسبب | `cancel_rest_day` (ops بس، سبب إجباري، تدقيق) | نفس الملف — الاختبار ٢ (٤٠٣ للمشرف) |
| ٩ | مفيش راحة بعد ترك العمل أو الإيقاف | `create_leave` (`leave.block_after_left` / `leave.block_when_suspended`) | — (الفلاجين في `0053`) |
| ١٠ | البصمة في يوم راحة معتمد: حضور مدفوع + راحة حضرها + رصيد بديل | `rest_days.status = 'attended'` + `rest_day_substitutes` (الترحيل ٠٠٥٣) | — (يتربط في بند ٣) |

**قرارات تنفيذ:** جدول `rest_days` بيحفظ اليوم المعتمد بتاريخه (مش بمعادلة)، والرصيد البديل في
`rest_day_substitutes` مربوط بيوم الراحة؛ استهلاكه في الجزء ٦. مفتاح `leaves.approve` اتضاف للكتالوج
كتنفيذ لقاعدة مكتوبة (roles.md، ١٩ ديسمبر)، ومفتاح `leaves.request.own` للطلب الشخصي زي
`expenses.request.own`. `rest_day_requests.provisional` من `0014` بقت غير مستخدمة: التدفق بقى عبر
`approval_requests` (نفس بند ١).

## بند ٣ — تحديد حالة اليوم (خلص)

| # | القاعدة | الإثبات | الاختبار |
|---|---|---|---|
| ١ | بصمة في الموقع والوردية = حضور، والتأخير بعد السماحية | `04_attendance/classify.rs` (`check_in` + `choose_shift`) | `attendance_part4` — ١ |
| ٢ | بره **كل** مواقع الشركة = ٤٢٢ `out_of_site_range` وما تتسجلش | `check_in` + `ApiError::OutOfSiteRange` | `attendance_part4` — ٢، `gps_matrix` — ٧ب |
| ٣ | موقع تاني = تتسجل + مراجعة على أقرب وردية | `check_in` (`reject_out_of_site` = ٠) | `attendance_part4` — ٢ و٣ |
| ٤ | أوفلاين ودقة ضعيفة = مراجعة | `check_in` (`review_on_offline`, `max_accuracy_m`) | `attendance_part4` — ٢، `gps_matrix` — ٣ و٨ |
| ٥ | موظف بلا وردية: أقرب وردية؛ أبعد من الحد أو تعادل = مراجعة | `choose_shift` | `gps_matrix` — ١–٧ |
| ٦ | بصمة واحدة في اليوم | قيد فريد + ٤٠٩ | `attendance_part4` — ١ |
| ٧ | يوم المراجعة مالوش أثر لحد القرار | `counts_as_paid_day = 0` + حالة اليوم `review` | `attendance_part4` — ٣ |
| ٨ | اعتماد = حضور، رفض = غياب، تعديل = حضور والأصل محفوظ | `apply_review` + `original_json` | `attendance_part4` — ٣ و٦ |
| ٩ | اعتماد المشرف مبدئي (٢٠٢) وops نهائي، و`final.attendance_review` بيتجاوز | `review` + `approvals::apply_request` | `attendance_part4` — ٣ |
| ١٠ | لم يسجل بعد ← غياب بعد قفل النافذة، والتقويم بيغطي الشهر | `day_status` + `get_calendar` | `attendance_part4` — ٤ |
| ١١ | بصمة في يوم راحة معتمد = حضور + راحة حضرها + رصيد بديل | `check_in` + `rest_day_substitutes` | `attendance_part4` — ٥ |
| ١٢ | كل حدود GPS من الإعدادات وتغييرها بيغيّر النتيجة | `gps_matrix` (أربع حالات تغيير) | `gps_matrix` — ٢ |

**قرارات تنفيذ:** حالة اليوم محسوبة عند القراءة (مفيش جدول حالة مخزّن)، لأن «لم يسجل بعد ← غياب»
بتتغير مع الوقت من غير مهمة مجدولة. الرفض بره النطاق ٤٢٢ برمز خاص، والـ٤٠٣ للصلاحيات بس.

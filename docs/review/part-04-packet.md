# الجزء ٤ — ملف المراجعة

الكود المختبر: `46bfc51` (١٧٩ اختبار / ٠ فشل) — كوميت التقرير: نفس الكوميت بعد التعديل.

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

## بند ٢ — طلبات الراحة (لم يبدأ)
## بند ٣ — تحديد حالة اليوم (لم يبدأ)

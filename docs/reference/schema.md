# خريطة الجداول

القاعدة: كل جدول فيه `id` نصي فريد، وكل ربط بالـID مش بالاسم. الوقت UTC بصيغة ISO-8601. المبالغ بعدد صحيح من القروش.

## الجزء ٠ — الأرضية (متبني)

| الجدول | الغرض | أهم الأعمدة |
|---|---|---|
| `schema_migrations` | سجل الترحيلات | `version`, `applied_at`, `checksum` |
| `settings` | كل رقم/قاعدة بتتعدل من الأدمن | `key`, `value` (JSON), `value_type`, `section`, `editable_by`, `min_value`, `max_value`, `default_value` (الافتراضي المسجّل، `0069`)، `deprecated` (`0069`) |
| `audit_log` | سجل التدقيق | `at`, `actor_user_id`, `action`, `entity_type`, `entity_id`, `before_json`, `after_json` |
| `jobs` | طابور المهام | `kind`, `payload_json`, `dedupe_key`, `status`, `attempts`, `run_after` |
| `error_log` | الأخطاء | `at`, `environment`, `path`, `method`, `message`, `stack`, `request_id` — الجزء ١٠ بدأ يكتب فيه فعلاً (كل ٥٠٠) |

## الجزء ١ — الأمان

| الجدول | الغرض | أهم الأعمدة |
|---|---|---|
| `users` | حسابات الدخول | `id`, `employee_id` (فارغ للإداريين), `role_id`, `password_hash`, `password_algo`, `password_iterations`, `must_change`, `status` |
| `sessions` | الجلسات | `id_hash`, `user_id`, `device_id`, `created_at`, `last_seen_at`, `revoked_at` |
| `devices` | الأجهزة والتوكن | `id`, `user_id`, `label`, `push_token`, `approved_at` |
| `roles` | الأدوار | `id`, `key` (ops/gm/gs/employee), `name_ar` |
| `permissions` | مفاتيح الصلاحيات | `key`, `section`, `label_ar`, `ops_only` |
| `role_permissions` | صلاحيات الدور الافتراضية | `role_id`, `permission_key`, `allowed` |
| `user_permissions` | استثناءات لشخص بعينه | `user_id`, `permission_key`, `allowed` |
| `login_attempts` | حد المحاولات | `handle`, `at`, `ok`, `ip` |
| `password_resets` | إعادة التعيين | `user_id`, `code_hash`, `expires_at`, `used_at`, `attempts` |

## الجزء ٢ — الموظفون (متبني في `0005`)

**اللي اتبني فعلاً:** `employees`، `employee_salaries`، `job_titles`، `employee_status_history`، وزيادة `sites`، `shifts`، `site_shifts` (الجزء ٣).
**الفرق عن الخريطة الأصلية:** `sites` **مفيهاش أي أعمدة عقد** (العقود مؤجلة بقرار `scope.md`)، وزيادة عليها `second_lat`/`second_lng` (قاعدة النقطتين) و`closed_at`/`closed_reason`. و`attendance_rules` و`rule_overrides` **مبنية في `0012`/`0021`** والمسارات بتاعتها في الجزء ٣ (`docs/api/03-time-rules.md`). و`employee_documents` لسه مؤجل.

**جداول مساعدة اتضافت في 0007 و0008:**
| الجدول | الغرض |
|---|---|
| `employee_code_reservations` | كود كل موظف محجوز للأبد — الكود ما بيتعادش استخدامه بعد الحذف |
| `job_title_flags` | علامة `can_supervise` على الوظيفة (مين ينفع يبقى مشرف) |
| `site_supervisors` | ربط الموقع بمشرف عام واحد — أساس نطاق المشرف العام |

**ملاحظة:** قاعدة staging فيها عمود قديم `job_titles.can_supervise` من نسخة أولى من الترحيل 0007؛ الكود مش بيقراه (بيقرا `job_title_flags`)، وأي قاعدة جديدة بتتبني من الملفات الحالية مش هيكون فيه.

| الجدول | الغرض |
|---|---|
| `employees` | `id`, `code` (٤ أرقام فريد)، `name`, `mobile` (فريد)، `job_id`, `department`, `site_id`, `shift_id`, `supervisor_id`, `weekly_off_day`, `status`, `hired_at`, `left_at`, `photo_key` |
| `employee_salaries` | `employee_id`, `basic_piasters`, `extra_shift_price_piasters`, `effective_from`, `created_by` |
| `job_titles` | الوظيفة والقسم التلقائي |
| `employee_status_history` | كل تغيير حالة بتاريخه ومين عمله |

## الجزء ٣ — المواقع والورديات

| الجدول | الغرض |
|---|---|
| `sites` | `id`, `name_ar`, `lat`, `lng`, `second_lat`, `second_lng`, `radius_m`, `status`, `closed_at`, `closed_reason` |
| `shifts` | `id`, `name`, `start_time`, `duration_min` |
| `site_shifts` | ربط الموقع بالورديات (`site_id`, `shift_id`, `is_primary`) |
| `attendance_rules` | السماح، النافذة، الشهر، سقف الراحة |
| `site_rule_overrides` | استثناءات لموقع أو مجموعة |

## الجزء ٤ — الحضور

| الجدول | الغرض |
|---|---|
| `attendance` | `id`, `employee_id`, `work_date`, `site_id`, `shift_id` (صورة وقت البصمة), `check_in_at`, `source` (gps/manual/supervisor/offline), `lat`, `lng`, `accuracy_m`, `status` (normal/review/rejected), `client_uuid` (فريد), `reviewed_by`, `reviewed_at`, `original_json` |
| `attendance_day_status` | حالة اليوم للعرض والتقارير: حضور/غياب/راحة/مراجعة |

## الجزء ٤ — الصلاحيات وطلبات الموافقة (`0051`)

| الجدول | الغرض |
|---|---|
| `approval_requests` | طلب موافقة مدير التشغيل على فعل مشرف عام: `kind` (واحد من ستة: `expenses` / `weekly_leave` / `attendance_review` / `extra_shifts` / `work_time_change` / `site_transfer`)، `status` (`pending` / `approved` / `rejected`)، `requested_by_user_id`, `requested_by_role`, `target_employee_id`, `payload_json` (التغيير المطلوب)، `decided_by_user_id`, `decided_at`, `decision_reason`, `applied` (التغيير اتنفّذ فعلًا ولا لأ)، `created_at`. مفهرس على (`status`, `created_at`) و(`requested_by_user_id`, `created_at`) |

## الجزء ٥ — الحركات المالية

| الجدول | الغرض |
|---|---|
| `expenses` | `employee_id`, `amount_piasters`, `request_date`, `status`, `first_approved_by`, `final_approved_by`, `confirmed_at`, `ref_no` |
| `penalties` | `employee_id`, `penalty_item_id`, `value_piasters`, `penalty_date`, `created_by`, `cancelled_at`, `cancel_reason` |
| `penalty_items` | كتالوج الجزاءات: القيمة، مفعّل/موقوف |
| `bonuses` | `employee_id`, `amount_piasters`, `reason`, `date`, `created_by`, `voided_at` |
| `extra_shifts` | `employee_id`, `site_id`, `work_date`, `price_piasters`, `requested_by`, `approved_by`, `status` |
| `objections` | `employee_id`, `target_type`, `target_id`, `text`, `status`, `decided_by` |
| `approvals` | سطر لكل خطوة موافقة: `entity_type`, `entity_id`, `step`, `actor_id`, `at`, `decision` |

## الجزء ٦ و٧ — المرتب وقفل الشهر

| الجدول | الغرض |
|---|---|
| `payroll_months` | `year`, `month`, `status` (open/closed), `closed_by`, `approved_by`, `closed_at`, `totals_json` |
| `payslips` | لقطة لكل موظف في شهر: `basic_piasters`, `daily_rate_piasters`, `paid_days`, `rest_days`, `gross_piasters`, `net_piasters` |
| `payslip_lines` | سطر لكل بند: `kind`, `ref_id`, `label_ar`, `amount_piasters`, `line_date` |

## الجزء ٨ — الإشعارات

| الجدول | الغرض |
|---|---|
| `notifications` | `user_id`, `kind`, `title_ar`, `body_ar`, `ref_type`, `ref_id`, `read_at`, `push_status` |
| `push_tokens` | `user_id`, `device_id`, `token`, `updated_at` |

## الجزء ١٠ — المراقبة

| الجدول | الغرض |
|---|---|
| `backup_runs` | `id`, `at`, `env`, `file_key`, `bytes`, `row_counts_json`, `verified_at`, `restore_tested_at`, `status` (`pending`/`done`/`failed`/`verified`), `note` — ترحيل `0070` |


## الجزء ٢ (إضافة) — بطاقة الرقم القومي

| الجدول | الغرض |
|---|---|
| `employee_id_cards` | `employee_id`, `side` (`front`/`back`), `mime_type`, `byte_size` (١–٢٦٢١٤٤), `sha256`, `image` (BLOB), `uploaded_by_user_id`, `uploaded_at`. مفتاح أساسي (`employee_id`, `side`) — صورة واحدة لكل ناحية |

## الجزء ٣ — قواعد الوقت

| الجدول | الغرض |
|---|---|
| `attendance_rules` | صف واحد `id='global'`: `grace_minutes`, `window_open_minutes`, `window_close_minutes`, `late_deduction_enabled`, `rest_days_per_month`, و`late_minute_rate_piasters` (معدل دقيقة التأخير بالقروش، افتراضي ٠) و`late_deduction_tiers_json` (شرائح اختيارية `[{up_to_minutes, amount_piasters}]`، `NULL` = مفيش) — زيادة `0019` |
| `site_groups` | مجموعات مواقع بتتطبق عليها نفس القواعد |
| `site_group_members` | (`group_id`, `site_id`) — **الموقع في مجموعة واحدة** (المسار بيرفض 409 لو تابع لمجموعة تانية)، ولو حصل أكتر من مجموعة لأي سبب فالأحدث تعديلًا في الاستثناءات هو اللي يغلب كحماية |
| `rule_overrides` | استثناء قاعدة لنطاق `site` أو `group`: (`scope_type`, `scope_id`, `field`, `value_int`). الحقول المسموحة اتوسّعت في `0021` وبتشمل `late_minute_rate_piasters` |
| `permits` | إذن غياب: `employee_id`, `work_date`, `reason`, `status`, `decided_by_user_id`, `decided_at`, `decision_reason` |
| `rest_day_requests` | طلب تغيير يوم الراحة: `employee_id`, `day_of_week`, `effective_from`, `status`, قرار |

## الجزء ٤ — البصمة والمراجعة

| الجدول | الغرض |
|---|---|
| `attendance` | `employee_id`, `site_id`, `shift_id`, `work_date`, `check_in_at`, `captured_at`, `lat`, `lng`, `accuracy_m`, `device_id`, `distance_m`, `status`, `late_minutes`, `counts_as_paid_day`, `review_status`, `review_reason`, `original_json`, قرار المراجعة، `client_uuid`. فريد على (`employee_id`, `work_date`) |

## الجزء ٥ — الحركات المالية

| الجدول | الغرض |
|---|---|
| `penalty_catalog` | كتالوج الجزاءات: `name_ar` فريد، `amount_piasters`، `active` |
| `penalties` | توقيع جزاء: الموظف، نوع الجزاء، المبلغ، التاريخ، السبب، حالة نشط/ملغي. فريد على (`employee_id`, `catalog_id`, `work_date`) |
| `bonuses` | مكافأة: الموظف، المبلغ، التاريخ، السبب، حالة نشط/ملغي (ما بتتمسحش) |
| `expenses` | مصروف: الموظف، المبلغ، الوصف، التاريخ، حالة (pending/first_approved/approved/rejected/cancelled). فريد على (`employee_id`, `work_date`) |
| `extra_shifts` | تطبيق: الموظف، الموقع، التاريخ، السعر، حالة (نفس مراحل المصاريف) |

## الجزء ٦ — المرتب

| الجدول | الغرض |
|---|---|
| `payroll_months` | حالة الشهر: `open` / `awaiting_approval` / `approved` (و`locked` للتوافق)، مين قفل وامتى، لقطة القفل (`snapshot_at`, `totals_json`)، مين اعتمد (`approved_at`, `approved_by_user_id`, `approval_note`)، ومين فتح وليه (`unlocked_at`, `reopen_reason`) — من `0023` |
| `payslips` | كشف مرتب: الأساسي، اليومية، الأيام المدفوعة، أيام الراحة، المستحق، التأخير، الجزاءات (الكلي/المخصوم/غير المخصوم)، المصاريف، الخصومات، الإضافات، الإجمالي، الصافي (≥ ٠)، وملاحظات الحساب (`0022` زوّد أعمدة التفصيل). فريد على (`employee_id`, `month`) |
| `payslip_lines` | تفصيل الكشف: سطر لكل يوم مدفوع ولكل حركة مالية (`basic_day` / `rest_day` / `rounding` / `adjustment` / `late` / `expense` / `penalty` / `bonus` / `extra_shift` / `absence` / `excuse`) باتجاه إضافة أو خصم. الأنواع الجديدة من `0020`، والشرط: مجموع السطور = الصافي |

## مؤجل (مش في النسخة الأولى)

| الجدول | ليه مؤجل |
|---|---|
| `employee_documents` | باقي مستندات الموظف (الملف الورقي والعقود) — بطاقة الرقم القومي اتعملت في `employee_id_cards` |
| `contract_alerts` | العقود بره النطاق، فتنبيهاتها بتتأجل معاها |

## قيود لازم تتطبق في القاعدة نفسها

- `attendance`: فريد على (`employee_id`, `work_date`) — بصمة واحدة في اليوم.
- `attendance.client_uuid`: فريد — منع تسجيل نفس البصمة مرتين.
- `employees.mobile` و`employees.code`: فريدين.
- `expenses`: ممنوع طلبين في نفس اليوم لنفس الموظف.
- `penalties`: ممنوع نفس نوع الجزاء مرتين لنفس الموظف في نفس اليوم.
- `jobs.dedupe_key`: فريد — مهمة واحدة تتنفذ مرة.
- `settings.value`: لازم يطابق `value_type` (فحص في السيرفر قبل الحفظ).
- `employee_id_cards.byte_size`: بين ١ و٢٦٢١٤٤ (٢٥٦ كيلوبايت).
- `rule_overrides`: مفتاح أساسي (`scope_type`, `scope_id`, `field`) — استثناء واحد لكل حقل لكل نطاق.
- `permits`: ممنوع طلبين إذن لنفس الموظف في نفس اليوم.
- `approval_requests.kind`: محصور في الستة المعروفة (CHECK في القاعدة)، و`status` في (`pending`/`approved`/`rejected`).

## الجزء ٨ — الإشعارات وتوكنات الأجهزة (`0024`)

**`notifications`** — كل إشعار بيتسجل هنا الأول (in-app)، وبعدها بيتحاول يتدفع push.
- `kind`: `expense_approved`، `expense_rejected`، `expense_receipt_reminder`، `checkin_reminder`، `month_ready_to_close`.
- `dedupe_key` **فريد**: نفس الإشعار ما يتكررش لنفس السبب.
- `status`: `queued` (مستني الإرسال أو مفتاح Firebase)، `sent`، `failed`، `no_device` (مفيش توكن مسجل).
- `read_at` و`sent_at` و`attempts` و`last_error` للتتبع.

**`push_tokens`** — توكن جهاز لكل مستخدم: `token` فريد، `platform` (`android`/`ios`/`web`)، `active`، `last_seen_at`. التوكن الكامل مايطلعش في أي رد — أول ٨ حروف بس.

**`0065`** — الجزء ٨: إعداد `jobs.run_interval_minutes` (٥، حدود ١–٦٠) وفهرس
`idx_jobs_kind_due (kind, status, run_after)` لاستحقاق المهام. مفيش عمود جديد ولا نوع إشعار جديد.

**`0066`** — الجزء ٨ (جولة المراجعة ١): جدول `cron_state(name, last_run_at)` — صف واحد بيسجل آخر
تشغيل فعلي للـcron، والحجز عليه ذري عشان `jobs.run_interval_minutes` يبقى مؤثر فعلًا.

**`0067`** — الجزء ٨ (جولة المراجعة ٢): صف `cron_state` مزروع من الترحيل، عمود `jobs.lease` (قفل
المهمة اللي بيمنع عامل قديم من الكتابة بعد إعادة الحجز)، وعمود `notifications.sending_until` (حجز
إرسال ذري لإعادة دفع `queued`/`failed`).

**`0068`** — الجزء ٨ (جولة المراجعة ٣): عمود `notifications.sending_lease` — مفتاح ملكية حجز
الإرسال، وكل تحديث حالة بيشترطه.

**`jobs`** (من `0001`) هي اللي بتشيل المهمتين: `dedupe_key` فريد، `status` (`pending`/`running`/`done`/`failed`/`dead`)، `attempts` لحد `max_attempts` = ٣ وبعدها `dead`.

## أسرار الـWorker (مش في القاعدة ولا في الريبو)

- `FCM_SERVICE_ACCOUNT` — محتوى JSON الكامل لحساب خدمة Firebase، بيستخدمه السيرفر عشان يطلع access token ويبعت push عبر FCM HTTP v1. من غيره الإشعارات بتتسجل in-app وبتبقى `queued`.

## أرقام الترحيلات

الترحيلات في `migrations/` بأرقام متسلسلة، والرقم اللي اتطبّق على الإنتاج ما بيتغيرش أبدًا.

| الرقم | الحالة |
|---|---|
| `0043_drop_plaintext_pii` | متطبّق على الإنتاج |
| `0044_pii_pairs_and_profile_events` | متطبّق على الإنتاج |
| `0045` | **متخطّى/محجوز** — كان شغل كلمة السر المؤقتة اللي اترجع (`c853128`)، والرقم مينفعش يتعاد استخدامه. الترحيل الجاي ليه هيكون `0047` |
| `0046_employee_status_op` | متطبّق على الإنتاج |
| `0051_approval_requests` | جديد في الجزء ٤ — جدول طلبات الموافقة |
| `0052_final_keys_min_rank` | الجزء ٤ — حد رتبة المفاتيح الستة `final.*` بقى ١ (المشرف العام) |

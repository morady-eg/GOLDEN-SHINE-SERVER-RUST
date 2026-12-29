# تنظيف الجزء ٢ — جرد

الكود المختبر: `9d6b7b4` — كوميت التقرير: يُحدَّث بعد الدفع

## ١) كود ميت (إثبات: تحذيرات المترجم)

المصدر: مخرَج `worker-build --release` على `9d6b7b4`.

| المسار | إيه اللي بيقوله المترجم | الإجراء |
|---|---|---|
| `src/parts/01_security/routes.rs` | `function run_batch is never used` | يتشال التشغيل الجاي بعد تشغيل السكربت الكامل |
| `src/parts/01_security/routes.rs` | `function count_failures is never used` | يتشال |
| `src/parts/01_security/routes.rs` | `struct PermissionsRow is never constructed` | يتشال |
| `src/parts/01_security/routes.rs` | `struct RoleRankRow is never constructed` | يتشال |
| `src/parts/00_foundation/…` | `constant FAULT_NAMES is never used` | يتراجع: الثابت جزء من ميزة حقن الأعطال المستخدمة في الاختبارات — يتحقق قبل الشيل |

## ٢) مسارات اتشالت في الجزء ٢

| المسار | كان بيعمل إيه | ليه اتشال |
|---|---|---|
| `backfill-mobile-index` | كان بيعبّي بصمة الموبايل من النص العادي | العمود النصي مش موجود؛ بقى تقرير (filled = 0) |
| `backfill-employee-pii` | كان بيشفّر موبايل ورقم قومي من النص العادي | نفس السبب |
| `user_id_by_mobile` (فرع الرجوع للنص) | كان بيدوّر بالرقم الخام لو البصمة NULL | مفيش صف من غير بصمة بعد الترحيل |

## ٣) جداول/أعمدة في السكيما النضيفة

أعمدة اتشالت نهائيًا في `0043`: `users.mobile`، `employees.mobile`، `employees.national_id`،
`system_bootstrap.mobile`.

جداول مالهاش أي إشارة في `src/` حاليًا (بحث `grep -rwo` على كل اسم):

`attendance`, `attendance_rules`, `bonuses`, `employee_code_reservations`, `employee_id_cards`,
`employee_photos`, `employee_profile_events`, `employee_salaries`, `employee_status_history`,
`error_log`, `expenses`, `extra_shifts`, `job_title_flags`, `job_titles`, `jobs`,
`payroll_months`, `payslip_lines`, `payslips`, `penalties`, `penalty_catalog`, `permits`,
`push_tokens`, `rest_day_requests`, `role_permissions`, `rule_overrides`, `shifts`,
`site_group_members`, `site_groups`, `site_shifts`, `site_supervisors`, `sites`,
`system_bootstrap`, `user_permissions`.

**مش كود ميت:** دي جداول الأجزاء الجاية (الموظفون، الورديات، الحضور، المصروفات، المرتبات)
وحقولها معرّفة في `docs/reference/schema.md`. متتشالش.

## ٤) اختبارات اتشالت مع المسار القديم

| الملف | كان بيختبر إيه | ليه اتشال |
|---|---|---|
| `tests/employees_pii.test.mjs` | تعبئة تشفير الموظفين من نص عادي | النص العادي مش موجود |
| `tests/export_legacy_login.test.mjs` | دخول حساب بصمته NULL بالرقم الخام | فرع الرجوع اتشال |
| `tests/users_dup_legacy.test.mjs` | تكرار الموبايل لصف NULL | نفس السبب |
| `tests/fixtures/employees-legacy.sql` | صفوف نصية للاختبارات دي | نفس السبب |

## ٥) ملفات الريبو

مفيش نسخ احتياطية ولا ملفات `.bak/.orig/old` متتبَّعة في git.
`docs/reference/export-mobile-analysis.md` اتكتب لتحليل تصدير قديم — يتراجع التشغيل الجاي
لو مبقى ليه مرجع.

## ٦) مش متأكد (مش هيتشال قبل موافقة)

- `constant FAULT_NAMES`: ممكن يكون مستخدم جوه `#[cfg(feature = "faults")]`.
- `docs/reference/export-mobile-analysis.md`: ممكن يكون مرجع لقرار الترحيل.
- جداول `error_log` و`push_tokens`: مش في خطة الجزء ٢ — محتاج تأكيد إنهم للأجزاء الجاية.

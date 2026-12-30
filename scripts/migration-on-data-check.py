#!/usr/bin/env python3
"""يتأكد إن ترحيل معيّن بيمشي على قاعدة **فيها بيانات**، مش على قاعدة فاضية.

الطريقة: نطبّق كل الترحيلات اللي قبله على ملف SQLite، ندخل بيانات نموذجية
(وظيفة، موقع، وردية، موظف، مستخدم)، نطبّق الترحيل المستهدف، ونتأكد إن:
  - الكائنات الجديدة (جداول/أعمدة) موجودة،
  - وعدد الصفوف زي ما هو والصفوف سليمة.

الاستخدام: python3 scripts/migration-on-data-check.py 0041_part2_employees
"""
import glob
import os
import sqlite3
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MIGRATIONS = sorted(glob.glob(os.path.join(ROOT, "migrations", "*.sql")))
DB = "/tmp/migration-on-data-check.sqlite"

# الكائنات المتوقعة لكل ترحيل (يتوسّع مع كل بند).
EXPECTED = {
    "0042_user_status_op": {
        "tables": [],
        "columns": [("users", "status_op_id")],
    },
    "0057_attendance_keys": {
        "tables": [],
        "columns": [],
    },
    # 0056 إعادة بناء جدول: مفيش جدول/عمود جديد، والفحص إن الصفوف والقيود لسه زي ما هي.
    "0056_employee_shift_optional": {
        "tables": [],
        "columns": [],
    },
    "0055_leave_requests": {
        "tables": [],
        "columns": [("rest_day_requests", "changed_by_user_id")],
    },
    "0054_settings_ranges_and_site_switch": {
        "tables": [],
        "columns": [("settings", "min_value"), ("settings", "max_value")],
    },
    "0053_settings_and_rest_days": {
        "tables": ["rest_days", "rest_day_substitutes"],
        "columns": [("attendance", "source")],
    },
    "0041_part2_employees": {
        "tables": ["employee_photos", "employee_profile_events"],
        "columns": [("employees", "mobile_enc"), ("employees", "mobile_hash")],
    },
    # 0048 بيانات بس: بتربط الحجز بالموظف، مفيش جداول أو أعمدة جديدة.
    "0048_code_reservations_employee": {
        "tables": [],
        "columns": [],
    },
    "0051_approval_requests": {
        "tables": ["approval_requests"],
        "columns": [("approval_requests", "applied")],
    },
    # 0052 بيانات بس: بتنزّل حد الرتبة للمفاتيح الستة لرتبة المشرف العام.
    "0052_final_keys_min_rank": {
        "tables": [],
        "columns": [],
    },
    "0050_site_close_op": {
        "tables": [],
        "columns": [("sites", "close_op_id")],
    },
    # 0049 فهرس فريد على `site_id`: الموقع في مجموعة واحدة.
    "0049_site_group_one_per_site": {
        "tables": [],
        "columns": [],
    },
    # 0063: توسيع كشف المرتب + إعداد سقف الراحة.
    "0064_expense_window_five": {
        "tables": [],
        "columns": [],
    },
    # 0065: إعداد فترة تشغيل المهام + فهرس استحقاق المهام.
    "0065_part8_notifications": {
        "tables": [],
        "columns": [],
    },
    "0063_payroll_part6": {
        "tables": [],
        "columns": [
            ("payslips", "bonuses_piasters"),
            ("payslips", "extra_shifts_piasters"),
            ("payslips", "earned_numerator_piasters"),
            ("payslips", "earned_denominator"),
            ("payslips", "deductions_applied_piasters"),
            ("payslips", "is_final"),
            ("payslips", "recorded_rest_days"),
            ("payslips", "substitute_rest_days"),
            ("rest_day_substitutes", "used_by_payslip_id"),
            ("payslip_lines", "original_amount_piasters"),
            ("payslip_lines", "applied"),
        ],
    },
}


def sample_data(conn):
    conn.execute(
        "INSERT INTO job_titles (id, name_ar, department) VALUES ('11111111-1111-4111-8111-111111111111', 'فرد أمن', 'الأمن')"
    )
    conn.execute(
        "INSERT INTO sites (id, name_ar, lat, lng, radius_m) VALUES ('22222222-2222-4222-8222-222222222222', 'موقع ١', 31.2, 29.9, 150)"
    )
    conn.execute(
        "INSERT INTO shifts (id, name_ar, start_time, duration_min) VALUES ('33333333-3333-4333-8333-333333333333', 'صباحي', '08:00', 480)"
    )
    # من `0043` الأعمدة النصية (national_id/mobile) اتشالت وبقى فيه أعمدة مشفّرة وبصمات.
    columns = {row[1] for row in conn.execute("PRAGMA table_info(employees)")}
    if "national_id" in columns:
        conn.execute(
            """INSERT INTO employees (id, code, name_ar, national_id, mobile, job_id, department,
                                     site_id, shift_id, status, hired_at)
               VALUES ('44444444-4444-4444-8444-444444444444', '1234', 'موظف تجريبي', '29001011234567', '01000000123',
                       '11111111-1111-4111-8111-111111111111', 'الأمن', '22222222-2222-4222-8222-222222222222', '33333333-3333-4333-8333-333333333333', 'active', '2026-01-01T00:00:00.000Z')"""
        )
    else:
        conn.execute(
            """INSERT INTO employees (id, code, name_ar, national_id_enc, national_id_hash, mobile_enc, mobile_hash,
                                     job_id, department, site_id, shift_id, status, hired_at)
               VALUES ('44444444-4444-4444-8444-444444444444', '1234', 'موظف تجريبي', 'enc-national', 'hash-national',
                       'enc-mobile', 'hash-mobile',
                       '11111111-1111-4111-8111-111111111111', 'الأمن', '22222222-2222-4222-8222-222222222222',
                       '33333333-3333-4333-8333-333333333333', 'active', '2026-01-01T00:00:00.000Z')"""
        )
    user_columns = {row[1] for row in conn.execute("PRAGMA table_info(users)")}
    if "mobile" in user_columns:
        conn.execute(
            """INSERT INTO users (id, mobile, role_id, password_hash, password_salt, password_algo,
                                  password_iterations, must_change, status)
               VALUES ('55555555-5555-4555-8555-555555555555', '01000000001', 'role-ops', ?, ?, 'pbkdf2-sha256', 100000, 0, 'active')""",
            ("a" * 64, "b" * 32),
        )
    else:
        conn.execute(
            """INSERT INTO users (id, mobile_enc, mobile_hash, role_id, password_hash, password_salt, password_algo,
                                  password_iterations, must_change, status)
               VALUES ('55555555-5555-4555-8555-555555555555', 'enc-mobile', 'hash-mobile', 'role-ops', ?, ?, 'pbkdf2-sha256', 100000, 0, 'active')""",
            ("a" * 64, "b" * 32),
        )
    conn.commit()


def effective_group_rules(conn, site_id):
    """نفس منطق resolve_rules: لكل حقل، أحدث استثناء بين كل مجموعات الموقع."""
    rows = conn.execute(
        """SELECT o.field, o.value_int
             FROM rule_overrides o
             JOIN site_group_members m ON m.group_id = o.scope_id
            WHERE o.scope_type = 'group' AND m.site_id = ?
            ORDER BY o.field, o.updated_at ASC, o.rowid ASC""",
        (site_id,),
    ).fetchall()
    return {field: value for field, value in rows}


def pre_target_0049(conn):
    if True:
        # موقع في مجموعتين: الترحيل لازم ينضّف ويحتفظ بمجموعة واحدة.
        conn.execute(
            "INSERT INTO sites (id, name_ar, lat, lng, radius_m) VALUES ('66666666-6666-4666-8666-666666666666', 'موقع ٢', 31.3, 29.8, 150)"
        )
        conn.execute("INSERT INTO site_groups (id, name_ar) VALUES ('77777777-7777-4777-8777-777777777777', 'مجموعة أ')")
        conn.execute("INSERT INTO site_groups (id, name_ar) VALUES ('88888888-8888-4888-8888-888888888888', 'مجموعة ب')")
        conn.execute(
            "INSERT INTO site_group_members (group_id, site_id) VALUES ('77777777-7777-4777-8777-777777777777', '22222222-2222-4222-8222-222222222222')"
        )
        conn.execute(
            "INSERT INTO site_group_members (group_id, site_id) VALUES ('88888888-8888-4888-8888-888888888888', '22222222-2222-4222-8222-222222222222')"
        )
        # المجموعة (ب) استثناءاتها أحدث، فهي اللي بتحكم القواعد فعليًا — لازم هي اللي تفضل.
        # حالة مركّبة: المجموعة (أ) أحدث في حقل، والمجموعة (ب) أحدث في حقل تاني.
        # القيمة السارية لكل حقل لازم تفضل زي ما هي بعد الترحيل.
        overrides = [
            ("77777777-7777-4777-8777-777777777777", "grace_minutes", 9, "2026-12-01T00:00:00.000Z"),
            ("77777777-7777-4777-8777-777777777777", "window_open_minutes", 25, "2026-12-03T00:00:00.000Z"),
            ("88888888-8888-4888-8888-888888888888", "grace_minutes", 4, "2026-12-02T00:00:00.000Z"),
            ("88888888-8888-4888-8888-888888888888", "window_open_minutes", 30, "2026-12-01T00:00:00.000Z"),
            # تعادل بالظبط على نفس الحقل ونفس التوقيت: الحسم بـrowid (اللي إدخاله أحدث = ب).
            ("77777777-7777-4777-8777-777777777777", "window_close_minutes", 200, "2026-12-04T00:00:00.000Z"),
            ("88888888-8888-4888-8888-888888888888", "window_close_minutes", 220, "2026-12-04T00:00:00.000Z"),
        ]
        for group, field, value, updated in overrides:
            conn.execute(
                "INSERT INTO rule_overrides (scope_type, scope_id, field, value_int, updated_at) VALUES ('group', ?, ?, ?, ?)",
                (group, field, value, updated),
            )
        conn.commit()


SITE_A = "22222222-2222-4222-8222-222222222222"
SITE_B = "a0000000-0000-4000-8000-00000000000b"
SITE_C = "a0000000-0000-4000-8000-00000000000c"
SITE_D = "a0000000-0000-4000-8000-00000000000d"
GROUP_G = "b0000000-0000-4000-8000-00000000000a"
EMPLOYEE = "44444444-4444-4444-8444-444444444444"
SHIFT = "33333333-3333-4333-8333-333333333333"

# الصفوف اللي بيحسبها `0062` ونتيجة كل صف متوقعة، والقيمة الغلط اللي `0061` كان بيسيبها.
# كل صف بيتحسب بقواعده الفعلية: شرائح (لو فيه شريحة بتمسك الدقايق) ثم معدل الموقع ثم
# استثناء المجموعة ثم العام.
LATE_ROWS = [
    # (id, site, late_minutes, review_status, expected_after_0062, why)
    ("a1000000-0000-4000-8000-000000000001", SITE_A, 10, "auto", 2000,
     "شريحة ١٥ دقيقة (٢٠٠٠) بتغلب معدل الموقع ٩٠٠"),
    ("a1000000-0000-4000-8000-000000000002", SITE_A, 45, "auto", 45 * 900,
     "برّه الشرائح: معدل استثناء الموقع ٩٠٠"),
    ("a1000000-0000-4000-8000-000000000003", SITE_B, 45, "approved", 45 * 700,
     "برّه الشرائح: مفيش استثناء موقع، فاستثناء المجموعة ٧٠٠"),
    ("a1000000-0000-4000-8000-000000000004", SITE_C, 45, "edited", 45 * 500,
     "برّه الشرائح: مفيش استثناء موقع ولا مجموعة، فالعام ٥٠٠"),
    ("a1000000-0000-4000-8000-000000000005", SITE_D, 45, "auto", 0,
     "استثناء الموقع قافل الخصم (enabled = 0)"),
    ("a1000000-0000-4000-8000-000000000006", SITE_A, 45, "pending", 45 * 500,
     "مراجعة لسه مش محسومة: `0062` ما بيلمسهاش، فبتفضل بقيمتها القديمة"),
    ("a1000000-0000-4000-8000-000000000007", None, 45, "auto", 45 * 500,
     "صف بلا موقع (site_id = NULL): مفيش استثناء موقع ولا مجموعة، فبيرجع للعام ٥٠٠"),
]


def pre_target(conn, target):
    """بيانات متعمدة قبل الترحيل الهدف (لاختبار حالات البيانات القديمة)."""
    if target.startswith("0062"):
        conn.execute(
            """UPDATE attendance_rules
                  SET late_deduction_enabled = 1, late_minute_rate_piasters = 500,
                      late_deduction_tiers_json = '[{"up_to_minutes":15,"amount_piasters":2000},{"up_to_minutes":30,"amount_piasters":5000}]'
                WHERE id = 'global'"""
        )
        for site_id, name in ((SITE_B, "موقع ب"), (SITE_C, "موقع ج"), (SITE_D, "موقع د")):
            conn.execute(
                "INSERT INTO sites (id, name_ar, lat, lng, radius_m) VALUES (?, ?, 31.2, 29.9, 150)",
                (site_id, name),
            )
        conn.execute("INSERT INTO site_groups (id, name_ar) VALUES (?, 'مجموعة الاختبار')", (GROUP_G,))
        conn.execute("INSERT INTO site_group_members (group_id, site_id) VALUES (?, ?)", (GROUP_G, SITE_B))
        overrides = [
            ("site", SITE_A, "late_minute_rate_piasters", 900, "2026-12-01T00:00:00.000Z"),
            ("group", GROUP_G, "late_minute_rate_piasters", 700, "2026-12-01T00:00:00.000Z"),
            ("site", SITE_D, "late_deduction_enabled", 0, "2026-12-01T00:00:00.000Z"),
        ]
        for scope_type, scope_id, field, value, updated in overrides:
            conn.execute(
                """INSERT INTO rule_overrides (scope_type, scope_id, field, value_int, updated_at)
                   VALUES (?, ?, ?, ?, ?)""",
                (scope_type, scope_id, field, value, updated),
            )
        for index, (row_id, site_id, minutes, review, _expected, _why) in enumerate(LATE_ROWS):
            conn.execute(
                """INSERT INTO attendance (id, employee_id, site_id, shift_id, work_date, check_in_at,
                                           captured_at, lat, lng, accuracy_m, status, late_minutes,
                                           review_status, late_deduction_piasters)
                   VALUES (?, ?, ?, ?, ?, '2026-12-01T08:20:00.000Z', '2026-12-01T08:20:00.000Z',
                           31.2, 29.9, 10, 'late', ?, ?, ?)""",
                (row_id, EMPLOYEE, site_id, SHIFT, f"2026-12-{index + 1:02d}", minutes, review,
                 minutes * 500),
            )
        # الصف اللي بلا موقع بياخد قيمة مستحيلة (١) قبل الترحيل، عشان لو `0062` سابته
        # (منطق بيعتمد على الموقع) الفحص يمسكه بدل ما القيمة القديمة تصادف الصح.
        conn.execute(
            "UPDATE attendance SET late_deduction_piasters = 1 WHERE id = 'a1000000-0000-4000-8000-000000000007'"
        )
        conn.commit()
    if target.startswith("0063"):
        # كشف مسودة اتعمل قبل الترحيل: المكافآت والتطبيقات مدموجين في additions،
        # والمطبّق من الخصم = المطلوب، والكسر مش محفوظ.
        conn.execute(
            """INSERT INTO payslips (id, employee_id, month, basic_piasters, daily_rate_piasters,
                                    paid_days, earned_piasters, late_minutes, late_deduction_piasters,
                                    deductions_piasters, additions_piasters, gross_piasters, net_piasters)
               VALUES ('99999999-9999-4999-8999-999999999999', ?, '2026-12', 500000, 16666,
                       20, 333333, 0, 0, 99, 1234, 333333, 333333)""",
            (EMPLOYEE,),
        )
        # سطر قديم واحد بس (تطبيق ٥٠٠) والإضافات المدموجة ١٢٣٤. لو الترحيل حسب الإضافات
        # كمان، المكافآت هتطلع ١٢٣٤ + التطبيقات ٥٠٠ = ١٧٣٤ — مضاعفة.
        for line_id, kind, amount in (
            ("aaaaaaaa-0000-4000-8000-000000000002", "extra_shift", 500),
        ):
            conn.execute(
                """INSERT INTO payslip_lines (id, payslip_id, kind, description, amount_piasters, direction)
                   VALUES (?, '99999999-9999-4999-8999-999999999999', ?, 'سطر قديم', ?, 'addition')""",
                (line_id, kind, amount),
            )
        # كشف تالت: مكافأة ٧٠٠ وتطبيق ٣٠٠ مع بعض ⇒ لازم يفضلوا ٧٠٠ و٣٠٠.
        conn.execute(
            """INSERT INTO payslips (id, employee_id, month, basic_piasters, daily_rate_piasters,
                                    paid_days, earned_piasters, late_minutes, late_deduction_piasters,
                                    deductions_piasters, additions_piasters, gross_piasters, net_piasters)
               VALUES ('99999999-9999-4999-8999-999999999997', ?, '2026-10', 400000, 13333,
                       30, 400000, 0, 0, 0, 1000, 401000, 401000)""",
            (EMPLOYEE,),
        )
        for line_id, kind, amount in (
            ("aaaaaaaa-0000-4000-8000-000000000003", "bonus", 700),
            ("aaaaaaaa-0000-4000-8000-000000000004", "extra_shift", 300),
        ):
            conn.execute(
                """INSERT INTO payslip_lines (id, payslip_id, kind, description, amount_piasters, direction)
                   VALUES (?, '99999999-9999-4999-8999-999999999997', ?, 'سطر قديم', ?, 'addition')""",
                (line_id, kind, amount),
            )
        # كشف تاني من غير أي سطور: الإضافات المدموجة كلها مكافآت، والتطبيقات صفر.
        conn.execute(
            """INSERT INTO payslips (id, employee_id, month, basic_piasters, daily_rate_piasters,
                                    paid_days, earned_piasters, late_minutes, late_deduction_piasters,
                                    deductions_piasters, additions_piasters, gross_piasters, net_piasters)
               VALUES ('99999999-9999-4999-8999-999999999998', ?, '2026-11', 300000, 10000,
                       30, 300000, 0, 0, 0, 800, 300800, 300800)""",
            (EMPLOYEE,),
        )
        conn.commit()
    if target.startswith("0049"):
        pre_target_0049(conn)


def main():
    if len(sys.argv) != 2:
        print("لازم اسم الترحيل، مثال: 0041_part2_employees")
        return 2
    target = sys.argv[1]
    before = [f for f in MIGRATIONS if os.path.basename(f).split(".")[0] < target]
    target_file = [f for f in MIGRATIONS if os.path.basename(f).split(".")[0] == target]
    if not target_file:
        print(f"الترحيل {target} مش موجود")
        return 2
    if os.path.exists(DB):
        os.remove(DB)
    conn = sqlite3.connect(DB)
    for path in before:
        conn.executescript(open(path, encoding="utf-8").read())
        conn.commit()
    sample_data(conn)
    pre_target(conn, target)
    rules_before = effective_group_rules(conn, "22222222-2222-4222-8222-222222222222")
    counts_before = {
        "employees": conn.execute("SELECT count(*) FROM employees").fetchone()[0],
        "users": conn.execute("SELECT count(*) FROM users").fetchone()[0],
    }
    row_before = conn.execute(
        "SELECT code, name_ar, department, site_id, shift_id, status FROM employees WHERE id = '44444444-4444-4444-8444-444444444444'"
    ).fetchone()
    conn.executescript(open(target_file[0], encoding="utf-8").read())
    conn.commit()

    problems = []
    if target.startswith("0064"):
        window = conn.execute(
            "SELECT value FROM settings WHERE key = 'expenses.edit_window_minutes'"
        ).fetchone()
        if not window or window[0] != "5":
            problems.append(f"نافذة تعديل المصاريف لازم تبقى ٥ دقايق: {window}")
    spec = EXPECTED.get(target, {"tables": [], "columns": []})
    for table in spec["tables"]:
        found = conn.execute(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?", (table,)
        ).fetchone()[0]
        if found != 1:
            problems.append(f"الجدول {table} مش موجود بعد الترحيل")
    for table, column in spec["columns"]:
        columns = [row[1] for row in conn.execute(f"PRAGMA table_info({table})")]
        if column not in columns:
            problems.append(f"العمود {table}.{column} مش موجود بعد الترحيل")
    counts_after = {
        "employees": conn.execute("SELECT count(*) FROM employees").fetchone()[0],
        "users": conn.execute("SELECT count(*) FROM users").fetchone()[0],
    }
    row_after = conn.execute(
        "SELECT code, name_ar, department, site_id, shift_id, status FROM employees WHERE id = '44444444-4444-4444-8444-444444444444'"
    ).fetchone()
    if counts_before != counts_after:
        problems.append(f"عدد الصفوف اتغير: {counts_before} → {counts_after}")
    if row_before != row_after:
        problems.append(f"صف الموظف اتغير: {row_before} → {row_after}")
    if target.startswith("0063"):
        row = conn.execute(
            """SELECT bonuses_piasters, extra_shifts_piasters, earned_numerator_piasters,
                      earned_denominator, deductions_applied_piasters, is_final
                 FROM payslips WHERE id = '99999999-9999-4999-8999-999999999999'"""
        ).fetchone()
        # المكافآت والتطبيقات من السطور بس (٥٠٠ + ٥٠٠)، مش الإضافات المدموجة (١٢٣٤).
        expected = (0, 500, 500000 * 20, 30, 99, 0)
        if row != expected:
            problems.append(f"كشف المسودة القديم ما اتعمّرش صح: {row} بدل {expected}")
        # الكشف اللي مالهوش سطور: الإضافات كلها مكافآت، والتطبيقات صفر (مش الاتنين).
        bare = conn.execute(
            """SELECT bonuses_piasters, extra_shifts_piasters FROM payslips
                WHERE id = '99999999-9999-4999-8999-999999999998'"""
        ).fetchone()
        if bare != (800, 0):
            problems.append(f"كشف من غير سطور: لازم (800, 0) مش {bare}")
        # الكشف اللي فيه الصنفين مع بعض: كل واحد بياخد سطوره.
        both = conn.execute(
            """SELECT bonuses_piasters, extra_shifts_piasters FROM payslips
                WHERE id = '99999999-9999-4999-8999-999999999997'"""
        ).fetchone()
        if both != (700, 300):
            problems.append(f"كشف فيه مكافأة وتطبيق: لازم (700, 300) مش {both}")

        # الإجمالي والصافي بيتعاد حسابهم من القيم الجديدة.
        for slip_id, why in (
            ("99999999-9999-4999-8999-999999999999", "الكشف الأول"),
            ("99999999-9999-4999-8999-999999999998", "الكشف من غير سطور"),
            ("99999999-9999-4999-8999-999999999997", "كشف المكافأة والتطبيق"),
        ):
            earned, bonuses, extra, applied, gross, net = conn.execute(
                """SELECT earned_piasters, bonuses_piasters, extra_shifts_piasters,
                          deductions_applied_piasters, gross_piasters, net_piasters
                     FROM payslips WHERE id = ?""",
                (slip_id,),
            ).fetchone()
            want_gross = earned + bonuses + extra
            want_net = max(0, want_gross - applied)
            if gross != want_gross or net != want_net:
                problems.append(
                    f"{why}: الإجمالي/الصافي مش متسقين — {gross}/{net} بدل {want_gross}/{want_net}"
                )
            # سطور الإضافات لازم تساوي المكافآت + التطبيقات.
            line_count, lines = conn.execute(
                """SELECT count(*), COALESCE(SUM(amount_piasters), 0) FROM payslip_lines
                    WHERE payslip_id = ? AND direction = 'addition'""",
                (slip_id,),
            ).fetchone()
            # الكشف اللي مالهوش سطور إضافات: مفيش سطور تتطابق معاه، وده متوقع.
            if line_count and lines != bonuses + extra:
                problems.append(f"{why}: سطور الإضافات {lines} ≠ المكافآت + التطبيقات {bonuses + extra}")

        # المبلغ الأصلي للسطور القديمة بيتعبّى من المبلغ.
        originals = conn.execute(
            """SELECT count(*) FROM payslip_lines
                WHERE payslip_id = '99999999-9999-4999-8999-999999999999'
                  AND original_amount_piasters <> amount_piasters"""
        ).fetchone()[0]
        if originals != 0:
            problems.append(f"فيه {originals} سطر قديم المبلغ الأصلي بتاعه مش متعبّي")
        order = conn.execute("SELECT value FROM settings WHERE key = 'payroll.deduction_order'").fetchone()
        if not order or order[0] != "penalties,expenses,late":
            problems.append(f"إعداد ترتيب الخصم مش موجود أو غلط: {order}")
        applied = conn.execute(
            "SELECT expenses_applied_piasters, penalties_applied_piasters, late_applied_piasters FROM payslips WHERE id = '99999999-9999-4999-8999-999999999999'"
        ).fetchone()
        if applied != (0, 0, 0):
            problems.append(f"أعمدة المطبّق لكل صنف لازم تبدأ صفر: {applied}")
        cap = conn.execute("SELECT value FROM settings WHERE key = 'payroll.rest_cap_per_month'").fetchone()
        if not cap or cap[0] != "4":
            problems.append(f"إعداد سقف الراحة مش موجود أو غلط: {cap}")
    if target.startswith("0062"):
        for row_id, _site, minutes, review, expected, why in LATE_ROWS:
            got = conn.execute(
                "SELECT late_deduction_piasters FROM attendance WHERE id = ?", (row_id,)
            ).fetchone()
            if not got or got[0] != expected:
                problems.append(
                    f"الصف {row_id} ({minutes} دقيقة، مراجعة {review}): خصم {got[0] if got else None} بدل {expected} — {why}"
                )
        clamped = conn.execute(
            "SELECT min_value, max_value FROM settings WHERE key = 'expenses.daily_limit'"
        ).fetchone()
        if clamped != ("1", "1"):
            problems.append(f"حد المصاريف اليومي مش مقفول على ١: {clamped}")
        if "cancel_decision_reason" not in [r[1] for r in conn.execute("PRAGMA table_info(penalties)")]:
            problems.append("عمود penalties.cancel_decision_reason مش موجود")
    if target.startswith("0049"):
        duplicates = conn.execute(
            "SELECT count(*) FROM (SELECT site_id FROM site_group_members GROUP BY site_id HAVING count(*) > 1)"
        ).fetchone()[0]
        members = conn.execute("SELECT count(*) FROM site_group_members").fetchone()[0]
        if duplicates != 0:
            problems.append(f"لسه فيه موقع في أكتر من مجموعة بعد الترحيل: {duplicates}")
        if members != 1:
            problems.append(f"عدد العضويات بعد التنظيف {members} (المطلوب 1)")
        kept = conn.execute("SELECT group_id FROM site_group_members").fetchone()
        if not kept or kept[0] != "88888888-8888-4888-8888-888888888888":
            problems.append(f"التنظيف احتفظ بمجموعة غلط (المطلوب اللي استثناءاتها الأحدث، والتعادل بالـrowid): {kept}")
        rules_after = effective_group_rules(conn, "22222222-2222-4222-8222-222222222222")
        if rules_before != rules_after:
            problems.append(f"القيم السارية اتغيرت بعد الترحيل: {rules_before} → {rules_after}")
        if rules_before.get("grace_minutes") != 4 or rules_before.get("window_open_minutes") != 25:
            problems.append(f"بيانات الاختبار مش زي المتوقع: {rules_before}")
        if rules_before.get("window_close_minutes") != 220:
            problems.append(f"التعادل مش محسوم بالـrowid: {rules_before}")

    if problems:
        for problem in problems:
            print("✘", problem)
        return 1
    print(
        f"   الترحيل {target} مشي على قاعدة فيها بيانات: "
        f"{len(spec['tables'])} جدول و{len(spec['columns'])} عمود اتضافوا، والصفوف زي ما هي"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())

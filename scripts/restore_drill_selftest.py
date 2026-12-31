"""اختبارات سلبية لتدريب الاستعادة: كل تشويه لازم يخلّي `restore_drill.py` يرجّع ١ **ولسبب صح**.

مش كفاية إن الـexit code يبقى ١ — ممكن يكون كراش أو فشل ترحيل مش اكتشاف. عشان كده كل حالة
بتتأكد كمان من: (١) إن سطر الإجمالي فيه عدد فروق البنية المتوقع، (٢) إن الجدول المقصود
متعَلّم `بنية-مختلفة` (أو سليم في الحالة اللي لازم تنجح).

بيشتغل على نسخة من ملفات الترحيل في `/tmp` (مفيش أي تعديل على الريبو)، وبيضيف فهارس مؤقتة على
القاعدة المصدر عشان الحالات تبقى حقيقية، وبيمسحها في الآخر. الاستخدام:
python3 scripts/restore_drill_selftest.py
"""
import glob
import json
import os
import re
import sqlite3
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__))))
import restore_drill  # noqa: E402
from restore_drill import normalize_sql, structure  # noqa: E402

WORK = "/tmp/drill/selftest"
MIGRATIONS = "migrations"
# فهارس بيضيفها الاختبار على القاعدة المصدر، وبتتشال في الآخر عشان القاعدة تفضل زي ما هي.
TEMP_INDEXES = (
    "idx_drill_unique",
    "idx_drill_two",
    "idx_drill_partial",
    "idx_drill_order",
    "idx_drill_coll",
)
ADDED = []


def source_database():
    files = [
        path
        for path in glob.glob(".wrangler/state/v3/d1/miniflare-D1DatabaseObject/*.sqlite")
        if "metadata" not in path
    ]
    if not files:
        print("مفيش قاعدة مصدر محلية")
        sys.exit(1)
    return files[0]


def ensure_source_index(statement):
    """بيضيف فهرس على القاعدة المصدر، ويسجّله عشان الحالات اللي لازم تنجح تعيده."""
    connection = sqlite3.connect(source_database())
    connection.execute(statement)
    connection.commit()
    connection.close()
    ADDED.append(statement.rstrip(";") + ";")


def drop_source_indexes():
    connection = sqlite3.connect(source_database())
    for name in TEMP_INDEXES:
        connection.execute('DROP INDEX IF EXISTS "%s"' % name)
    connection.commit()
    connection.close()


def prepare_migrations(mutate=None, file_mutate=None):
    """نسخة من ملفات الترحيل.

    - `mutate`: بيتطبّق على آخر ملف بس (بعد ما كل الجداول تكون اتعملت).
    - `file_mutate`: (جزء من اسم الملف، دالة) للتعديل جوّه ملف ترحيل معيّن.
    """
    target = os.path.join(WORK, "migrations")
    if os.path.exists(target):
        shutil.rmtree(target)
    os.makedirs(target)
    names = [name for name in sorted(os.listdir(MIGRATIONS)) if name.endswith(".sql")]
    last = names[-1] if names else None
    for name in names:
        text = open(os.path.join(MIGRATIONS, name)).read()
        if mutate and name == last:
            text = mutate(text)
        if file_mutate and file_mutate[0] in name:
            text = file_mutate[1](text)
        open(os.path.join(target, name), "w").write(text)
    return target


def append_sql(statement):
    def mutate(text):
        return text + "\n" + statement + "\n"

    return mutate


def table_state(output, table):
    """حالة جدول في جدول المقارنة: 'flagged' / 'clean' / None لو السطر مش موجود."""
    for line in output.splitlines():
        if not line.startswith(table + " "):
            continue
        if "بنية-مختلفة" in line:
            return "flagged"
        if "✅" in line:
            return "clean"
        return "unknown"
    return None


def run_case(label, migrations, expect, totals=None, flagged=(), clean=()):
    """expect: "ok" أو "fail". totals: نص لازم يظهر في سطر الإجمالي. flagged/clean: جداول."""
    restored = os.path.join(WORK, "restored.sqlite")
    command = [
        sys.executable,
        "scripts/restore_drill.py",
        "--objects",
        "/tmp/drill/objects",
        "--restored",
        restored,
        "--migrations",
        migrations,
    ]
    result = subprocess.run(command, capture_output=True, text=True)
    failed = result.returncode != 0
    ok = failed if expect == "fail" else not failed
    problems = []
    if totals and totals not in result.stdout:
        ok = False
        problems.append("سطر الإجمالي مش فيه: %s" % totals)
    for table in flagged:
        if table_state(result.stdout, table) != "flagged":
            ok = False
            problems.append("الجدول %s المفروض يتعلّم بنية-مختلفة" % table)
    for table in clean:
        if table_state(result.stdout, table) != "clean":
            ok = False
            problems.append("الجدول %s المفروض يبقى سليم" % table)
    print("%-42s %s (exit %d)" % (label, "✅" if ok else "❌", result.returncode))
    for problem in problems:
        print("   ", problem)
    if not ok:
        print(result.stdout[-1200:])
        print(result.stderr[-600:])
    return ok



def weak_normalize(text):
    """نسخة **بدون** حماية `[..]` — بتعرف `'` و`"` وbacktick بس.

    دي نسخة قديمة من نفس الدالة، موجودة هنا عشان نثبت إن اختبار الأقواس المربعة بيفشل من غير
    الإصلاح. الأصل في `restore_drill.py` ما بيتلمسش.
    """
    out = []
    quote = None
    pending_space = False
    for character in text:
        if quote:
            out.append(character)
            if character == quote:
                quote = None
            continue
        if character in ("'", '"', "`"):
            if pending_space and out:
                out.append(" ")
            pending_space = False
            quote = character
            out.append(character)
            continue
        if character.isspace():
            pending_space = True
            continue
        if pending_space and out:
            out.append(" ")
        pending_space = False
        out.append(character.lower())
    return "".join(out).strip()


def rid_column_case():
    """الاستعادة بتحافظ على عمود حقيقي اسمه `__rid`، وبتشيل `__rid` الاصطناعي القديم."""
    ok = True
    objects = os.path.join(WORK, "rid_objects")
    os.makedirs(objects, exist_ok=True)
    chunk_path = os.path.join(objects, "backup__t__000.jsonl")
    with open(chunk_path, "w") as handle:
        handle.write(json.dumps({"id": "a", "__rid": "keep-a"}) + "\n")
        handle.write(json.dumps({"id": "b", "__rid": "keep-b"}) + "\n")

    # ١) الجدول فيه عمود حقيقي `__rid` ⇒ القيم بتتحفظ.
    with_rid = sqlite3.connect(":memory:")
    with_rid.executescript('CREATE TABLE t (id TEXT PRIMARY KEY, __rid TEXT);')
    rows = restore_drill.restore_table(with_rid, "t", objects, [{"key": "backup/t/000.jsonl"}])
    values = [row[0] for row in with_rid.execute("SELECT __rid FROM t ORDER BY id")]
    with_rid.close()
    real_ok = rows == 2 and values == ["keep-a", "keep-b"]
    print("%-42s %s" % ("استعادة: عمود __rid حقيقي بيتحفظ", "✅" if real_ok else "❌"))
    ok = ok and real_ok

    # ٢) جدول من غير العمود ده ⇒ `__rid` الاصطناعي في النسخة القديمة بيتشال.
    legacy_path = os.path.join(objects, "backup__t2__000.jsonl")
    with open(legacy_path, "w") as handle:
        handle.write(json.dumps({"id": "c", "v": "1", "__rid": 7}) + "\n")
    legacy = sqlite3.connect(":memory:")
    legacy.executescript("CREATE TABLE t2 (id TEXT PRIMARY KEY, v TEXT);")
    rows = restore_drill.restore_table(legacy, "t2", objects, [{"key": "backup/t2/000.jsonl"}])
    values = [row[0] for row in legacy.execute("SELECT v FROM t2")]
    legacy.close()
    legacy_ok = rows == 1 and values == ["1"]
    print("%-42s %s" % ("استعادة: __rid الاصطناعي بيتشال", "✅" if legacy_ok else "❌"))
    return ok and legacy_ok


def bracket_case():
    """`[...]` مقتبس أسماء في SQLite، والمسافة جوّاه جزء من الاسم.

    مفيش ترحيل في الريبو بيستخدم الأقواس المربعة، فالحالة نظرية — بس لازم تتقفل.

    الفرق محطوط في **شرط WHERE** مش في عمود الفهرس: الفهرس على نفس العمود `id`، فالـ
    `PRAGMA index_xinfo` متطابق في الحالتين، والفرق الوحيد في نص `sqlite_master.sql`. كده
    المقارنة مش بتنجح من `xinfo` لوحدها، والحكم بيبقى للتطبيع فعلًا.

    وفيه إثبات عكسي: بنركّب نسخة بدون حماية `[..]` (`weak_normalize`) مكان الدالة الأصلية
    مؤقتًا، ونتأكد إن الفرق بيختفي — يعني الاختبار بيفشل من غير الإصلاح.
    """
    ok = True
    # الجدول فيه العمودين، والفهرس على `id` في الحالتين.
    table = "CREATE TABLE t (id INTEGER PRIMARY KEY, [a  b] INTEGER, [a b] INTEGER);"
    left = "CREATE INDEX idx_bracket ON t(id) WHERE [a  b] > 0"
    right = "CREATE INDEX idx_bracket ON t(id) WHERE [a b] > 0"
    spaced = "CREATE  INDEX  idx_bracket  ON  t(id)  WHERE  [a  b]  >  0"

    differs = normalize_sql(left) != normalize_sql(right)
    same_outside = normalize_sql(left) == normalize_sql(spaced)
    print("%-42s %s" % ("تطبيع: مسافة جوّه [..] بتفرّق", "✅" if differs else "❌"))
    print("%-42s %s" % ("تطبيع: مسافة بره [..] مش بتفرّق", "✅" if same_outside else "❌"))
    ok = ok and differs and same_outside

    def build(index_sql):
        connection = sqlite3.connect(":memory:")
        connection.executescript(table + index_sql + ";")
        return connection

    def compared():
        left_db, right_db = build(left), build(right)
        try:
            same = structure(left_db, "t") == structure(right_db, "t")
            # شرط أساسي: الـxinfo نفسه في الحالتين، فالفرق مصدره نص الـSQL بس.
            xinfo = [
                tuple(row)
                for row in left_db.execute("PRAGMA index_xinfo('idx_bracket')")
            ] == [
                tuple(row)
                for row in right_db.execute("PRAGMA index_xinfo('idx_bracket')")
            ]
            return same, xinfo
        finally:
            left_db.close()
            right_db.close()

    same_with_real, xinfo_identical = compared()
    structural_diff = not same_with_real
    print("%-42s %s" % ("xinfo متطابق (الفرق في نص SQL بس)", "✅" if xinfo_identical else "❌"))
    print("%-42s %s" % ("بنية: مسافة جوّه [..] في WHERE بتفرّق", "✅" if structural_diff else "❌"))
    ok = ok and xinfo_identical and structural_diff

    # إثبات عكسي: من غير حماية `[..]` الفرق بيختفي ⇒ الاختبار كان هيفشل.
    original = restore_drill.normalize_sql
    try:
        restore_drill.normalize_sql = weak_normalize
        same_without_protection, _ = compared()
    finally:
        restore_drill.normalize_sql = original
    reverse_ok = same_without_protection
    print("%-42s %s" % ("عكسي: بدون حماية [..] الاختبار بيفشل", "✅" if reverse_ok else "❌"))
    return ok and reverse_ok


def main():
    if os.path.exists(WORK):
        shutil.rmtree(WORK)
    os.makedirs(WORK)
    results = []
    try:
        # ١) الأساس: نفس الترحيلات لازم تنجح.
        results.append(
            run_case(
                "نفس الترحيلات (لازم ينجح)",
                prepare_migrations(),
                "ok",
                totals="اختلاف عدد 0 · اختلاف بنية 0 · اختلاف مجموعات 0",
                clean=("users", "settings", "attendance"),
            )
        )

        # ٢) نفس الفهرس بس من غير UNIQUE (المصدر UNIQUE).
        ensure_source_index("CREATE UNIQUE INDEX IF NOT EXISTS idx_drill_unique ON users(employee_id)")
        results.append(
            run_case(
                "فهرس بلا UNIQUE",
                prepare_migrations(append_sql("CREATE INDEX IF NOT EXISTS idx_drill_unique ON users(employee_id);")),
                "fail",
                flagged=("users",),
            )
        )

        # ٣) نفس الفهرس بترتيب أعمدة معكوس.
        ensure_source_index("CREATE INDEX IF NOT EXISTS idx_drill_two ON users(employee_id, status)")
        results.append(
            run_case(
                "ترتيب أعمدة الفهرس معكوس",
                prepare_migrations(
                    append_sql("CREATE INDEX IF NOT EXISTS idx_drill_two ON users(status, employee_id);")
                ),
                "fail",
                flagged=("users",),
            )
        )

        # ٤) ON DELETE مختلف على جدول موجود (من غير ما نضيف جدول جديد).
        results.append(
            run_case(
                "ON DELETE مختلف",
                prepare_migrations(
                    file_mutate=(
                        "0013_attendance",
                        lambda text: text.replace("ON DELETE CASCADE", "ON DELETE RESTRICT"),
                    )
                ),
                "fail",
                flagged=("attendance",),
            )
        )

        # ٥) جدول زيادة في المستعاد ⇒ اختلاف مجموعات (مش كراش).
        results.append(
            run_case(
                "جدول زيادة في المستعاد",
                prepare_migrations(append_sql("CREATE TABLE IF NOT EXISTS drill_extra (id INTEGER PRIMARY KEY);")),
                "fail",
                totals="اختلاف مجموعات 1",
            )
        )

        # ٦) فهرس جزئي بنفس الشرط (نفس الحالة الحرفية) ⇒ لازم ينجح.
        ensure_source_index(
            "CREATE INDEX IF NOT EXISTS idx_drill_partial ON settings(key) WHERE value = 'ACTIVE'"
        )
        results.append(
            run_case(
                "فهرس جزئي بنفس الشرط (لازم ينجح)",
                prepare_migrations(
                    append_sql(
                        "\n".join(
                            ADDED
                            + ["CREATE INDEX IF NOT EXISTS idx_drill_partial ON settings(key) WHERE value = 'ACTIVE';"]
                        )
                    )
                ),
                "ok",
                totals="اختلاف بنية 0",
                clean=("settings",),
            )
        )

        # ٧) نفس الفهرس الجزئي بشرط مختلف في حالة الأحرف ⇒ لازم يفشل.
        results.append(
            run_case(
                "فهرس جزئي بشرط مختلف الحالة",
                prepare_migrations(
                    append_sql(
                        "CREATE INDEX IF NOT EXISTS idx_drill_partial ON settings(key) WHERE value = 'active';"
                    )
                ),
                "fail",
                flagged=("settings",),
            )
        )

        # ٨) الفهرس الجزئي غايب من المستعاد ⇒ لازم يفشل.
        results.append(
            run_case("فهرس جزئي غائب", prepare_migrations(), "fail", flagged=("settings",))
        )

        # ٩) اختلاف DESC.
        ensure_source_index("CREATE INDEX IF NOT EXISTS idx_drill_order ON settings(key ASC)")
        results.append(
            run_case(
                "اختلاف DESC في الفهرس",
                prepare_migrations(
                    append_sql("CREATE INDEX IF NOT EXISTS idx_drill_order ON settings(key DESC);")
                ),
                "fail",
                flagged=("settings",),
            )
        )

        # ١٠) اختلاف COLLATION.
        ensure_source_index("CREATE INDEX IF NOT EXISTS idx_drill_coll ON settings(key COLLATE NOCASE)")
        results.append(
            run_case(
                "اختلاف COLLATION في الفهرس",
                prepare_migrations(append_sql("CREATE INDEX IF NOT EXISTS idx_drill_coll ON settings(key);")),
                "fail",
                flagged=("settings",),
            )
        )
        # ١١) عمود `__rid` الحقيقي في الاستعادة.
        results.append(rid_column_case())

        # ١٢) الأقواس المربعة `[...]`: المسافة جوّاها جزء من الاسم، فلازم تتفرّق.
        results.append(bracket_case())
    finally:
        drop_source_indexes()

    passed = sum(1 for item in results if item)
    print("\nالنتيجة: %d/%d" % (passed, len(results)))
    return 0 if passed == len(results) else 1


if __name__ == "__main__":
    sys.exit(main())

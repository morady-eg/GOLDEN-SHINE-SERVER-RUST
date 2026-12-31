"""اختبارات سلبية لتدريب الاستعادة: كل تشويه لازم يخلّي `restore_drill.py` يرجّع ١.

بيشتغل على نسخة من ملفات الترحيل في `/tmp` (مفيش أي تعديل على الريبو)، وبيسيب قواعد
المقارنة في `/tmp/drill/selftest/`. الاستخدام: python3 scripts/restore_drill_selftest.py
"""
import os
import re
import shutil
import subprocess
import sys

WORK = "/tmp/drill/selftest"
MIGRATIONS = "migrations"


def prepare_migrations(mutate=None, drop_table=None):
    """نسخة من ملفات الترحيل، مع تعديل واحد اختياري أو حذف جدول."""
    target = os.path.join(WORK, "migrations")
    if os.path.exists(target):
        shutil.rmtree(target)
    os.makedirs(target)
    for name in sorted(os.listdir(MIGRATIONS)):
        if not name.endswith(".sql"):
            continue
        text = open(os.path.join(MIGRATIONS, name)).read()
        if drop_table and re.search(r"CREATE TABLE IF NOT EXISTS %s\b" % drop_table, text):
            # نقلل الجدول من الترحيلات: بنشيل الجملة بس، والصفوف هتفضل في الملفات.
            text = re.sub(
                r"CREATE TABLE IF NOT EXISTS %s\b.*?\);" % drop_table, "", text, flags=re.S
            )
        if mutate:
            text = mutate(text)
        open(os.path.join(target, name), "w").write(text)
    return target


def run_case(label, migrations, expect_fail=True):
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
    ok = failed if expect_fail else not failed
    print("%-40s %s (exit %d)" % (label, "✅" if ok else "❌", result.returncode))
    if not ok:
        print(result.stdout[-1500:])
        print(result.stderr[-800:])
    return ok


def main():
    if not os.path.isdir("/tmp/drill/objects"):
        print("شغّل scripts/restore-drill.sh الأول (مفيش كائنات في /tmp/drill/objects)")
        return 1
    os.makedirs(WORK, exist_ok=True)
    results = []

    # ١) الأساس: نفس الترحيلات ⇒ لازم ينجح.
    results.append(run_case("نفس الترحيلات (لازم ينجح)", prepare_migrations(), expect_fail=False))

    # ٢) فهرس بدون unique: نشيل UNIQUE من فهرس مفتاح أساسي/فريد.
    def drop_unique(text):
        return re.sub(r"CREATE UNIQUE INDEX", "CREATE INDEX", text)

    results.append(run_case("فهرس بلا UNIQUE", prepare_migrations(drop_unique)))

    # ٣) ترتيب أعمدة فهرس مركّب معكوس (idx_jobs_due على status, run_after).
    def reorder_index(text):
        return text.replace(
            "idx_jobs_due ON jobs(status, run_after)",
            "idx_jobs_due ON jobs(run_after, status)",
        )

    results.append(run_case("ترتيب أعمدة الفهرس معكوس", prepare_migrations(reorder_index)))

    # ٤) سلوك مفتاح أجنبي مختلف (ON DELETE).
    def change_fk(text):
        return text.replace("ON DELETE CASCADE", "ON DELETE SET NULL").replace(
            "ON DELETE RESTRICT", "ON DELETE CASCADE"
        )

    results.append(run_case("ON DELETE مختلف", prepare_migrations(change_fk)))

    # ٥) جدول ناقص في المستعاد.
    results.append(run_case("جدول ناقص في المستعاد", prepare_migrations(drop_table="settings")))

    passed = all(results)
    print("\nالنتيجة: %d/%d" % (sum(1 for item in results if item), len(results)))
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())

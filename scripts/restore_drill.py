"""تدريب الاستعادة: ملفات النسخة ← قاعدة SQLite فاضية (نفس الترحيلات) ← مطابقة عدد الصفوف.

الاستخدام (بعد ما drill.sh يصدّر النسخة): python3 scripts/restore_drill.py
بيرجع ٠ لو كل الجداول طابقت، و١ لو فيه اختلاف. مفيش أي اتصال بالإنتاج ولا بالشبكة.
"""
import glob
import json
import os
import sqlite3
import sys

OBJ = os.environ.get("DRILL_OBJECTS", "/tmp/drill/objects")
DST = os.environ.get("DRILL_RESTORED", "/tmp/drill/restored.sqlite")
SRC = [
    p
    for p in glob.glob(".wrangler/state/v3/d1/miniflare-D1DatabaseObject/*.sqlite")
    if "metadata" not in p
][0]

manifests = sorted(glob.glob(os.path.join(OBJ, "backup__*__manifest.json")))
if not manifests:
    print("مفيش manifest في", OBJ)
    sys.exit(1)
manifest_path = manifests[-1]
day = os.path.basename(manifest_path).split("__")[1]
manifest = json.load(open(manifest_path))
print("النسخة:", day, "· البيئة:", manifest.get("env"), "· مسار التشغيل:", manifest.get("run_id", "-"))

if os.path.exists(DST):
    os.remove(DST)
dst = sqlite3.connect(DST)

# ١) نفس الترحيلات على قاعدة فاضية
for path in sorted(glob.glob("migrations/*.sql")):
    try:
        dst.executescript(open(path).read())
    except sqlite3.Error as error:
        print("migration failed:", path, error)
        sys.exit(1)
dst.commit()

# ٢) إرجاع الصفوف من ملفات JSONL
restored = {}
for table in manifest["tables"]:
    name = table["name"]
    rows = 0
    for chunk in table["chunks"]:
        file_name = chunk["key"].replace("/", "__")
        with open(os.path.join(OBJ, file_name)) as handle:
            for line in handle:
                if not line.strip():
                    continue
                row = json.loads(line)
                row.pop("__rid", None)
                columns = list(row.keys())
                statement = 'INSERT OR REPLACE INTO "%s" (%s) VALUES (%s)' % (
                    name,
                    ",".join('"' + column + '"' for column in columns),
                    ",".join("?" for _ in columns),
                )
                dst.execute(statement, [row[column] for column in columns])
                rows += 1
    restored[name] = rows
dst.commit()

# ٣) المطابقة: الـmanifest مقابل المستعاد (+ عمود الأصل للمعلومة)
src = sqlite3.connect(SRC)
print("%-34s %8s %9s %9s" % ("table", "source", "manifest", "restored"))
mismatches = 0
for table in manifest["tables"]:
    name = table["name"]
    source_count = src.execute('SELECT count(*) FROM "%s"' % name).fetchone()[0]
    restored_count = restored.get(name, 0)
    flag = "" if restored_count == table["rows"] else "  <-- اختلاف"
    if flag:
        mismatches += 1
    print("%-34s %8d %9d %9d%s" % (name, source_count, table["rows"], restored_count, flag))

manifest_total = sum(table["rows"] for table in manifest["tables"])
total_restored = sum(restored.values())
print(
    "\nالإجمالي: الـmanifest %d · المستعاد %d · جداول فيها اختلاف %d"
    % (manifest_total, total_restored, mismatches)
)
sys.exit(0 if mismatches == 0 and manifest_total == total_restored else 1)

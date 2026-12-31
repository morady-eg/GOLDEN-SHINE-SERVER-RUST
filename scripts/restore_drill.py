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

# ٣) المطابقة التلاتية: المصدر ↔ الـmanifest ↔ المستعاد + فحص بنية الجداول
src = sqlite3.connect(SRC)


def structure(connection, name):
    """بنية الجدول كاملة: أعمدة بترتيبها ونوعها وNOT NULL والافتراضي والمفتاح،
    الفهارس بأعمدتها وترتيبها وunique، والمفاتيح الأجنبية بسلوك ON UPDATE/ON DELETE."""
    columns = [
        (row[0], row[1], row[2] or "", row[3], row[4], row[5])
        for row in connection.execute('PRAGMA table_info("%s")' % name)
    ]
    indexes = []
    for row in connection.execute('PRAGMA index_list("%s")' % name):
        index_name = row[1]
        members = [
            (member[0], member[2])
            for member in connection.execute('PRAGMA index_info("%s")' % index_name)
        ]
        indexes.append((index_name, row[2], row[3], tuple(members)))
    foreign = sorted(
        (row[2], row[3], row[4], row[5], row[6])
        for row in connection.execute('PRAGMA foreign_key_list("%s")' % name)
    )
    return {
        "columns": sorted(columns, key=lambda item: item[0]),
        "indexes": sorted(indexes, key=lambda item: item[0]),
        "foreign": foreign,
    }


print("%-32s %8s %9s %9s %s" % ("table", "source", "manifest", "restored", "structure"))
count_mismatch = 0
structure_mismatch = 0
for table in manifest["tables"]:
    name = table["name"]
    source_count = src.execute('SELECT count(*) FROM "%s"' % name).fetchone()[0]
    restored_count = restored.get(name, 0)
    same_structure = structure(src, name) == structure(dst, name)
    flags = ""
    if not (source_count == restored_count == table["rows"]):
        flags += " عدد-مختلف"
        count_mismatch += 1
    if not same_structure:
        flags += " بنية-مختلفة"
        structure_mismatch += 1
    print(
        "%-32s %8d %9d %9d %s%s"
        % (name, source_count, table["rows"], restored_count, "✅" if same_structure else "❌", flags)
    )

manifest_total = sum(table["rows"] for table in manifest["tables"])
total_restored = sum(restored.values())
total_source = sum(
    src.execute('SELECT count(*) FROM "%s"' % table["name"]).fetchone()[0]
    for table in manifest["tables"]
)
print(
    "\nالإجمالي: المصدر %d · الـmanifest %d · المستعاد %d · اختلاف عدد %d · اختلاف بنية %d"
    % (total_source, manifest_total, total_restored, count_mismatch, structure_mismatch)
)
sys.exit(0 if count_mismatch == 0 and structure_mismatch == 0 else 1)

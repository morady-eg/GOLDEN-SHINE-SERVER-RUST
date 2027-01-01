"""تدريب الاستعادة: ملفات النسخة ← قاعدة SQLite فاضية (نفس الترحيلات) ← مطابقة تلاتية + فحص بنية.

الاستخدام:
    python3 scripts/restore_drill.py [--objects DIR] [--restored PATH] [--migrations DIR]

بيرجع ٠ لو كل الجداول طابقت في العدد والبنية، و١ لو فيه أي اختلاف (عدد، بنية، أو مجموعة جداول).
مفيش أي اتصال بالإنتاج ولا بالشبكة.
"""
import glob
import hashlib
import json
import os
import sqlite3
import sys

DEFAULTS = {
    "objects": os.environ.get("DRILL_OBJECTS", "/tmp/drill/objects"),
    "restored": os.environ.get("DRILL_RESTORED", "/tmp/drill/restored.sqlite"),
    "migrations": "migrations",
}


def arguments():
    options = dict(DEFAULTS)
    argv = sys.argv[1:]
    for index, item in enumerate(argv):
        if item.startswith("--") and index + 1 < len(argv):
            options[item[2:]] = argv[index + 1]
    return options


def source_path():
    files = [
        path
        for path in glob.glob(".wrangler/state/v3/d1/miniflare-D1DatabaseObject/*.sqlite")
        if "metadata" not in path
    ]
    if not files:
        print("مفيش قاعدة مصدر محلية")
        sys.exit(1)
    return files[0]


def table_names(connection):
    return {
        row[0]
        for row in connection.execute(
            # نفس قاعدة السيرفر: أي اسم بيبدأ بـ`_` أو `d1_` جدول داخلي مش بيانات عمل
            # (`_cf_KV` في D1، `d1_check_scratch` من db-check، `_test…` في الاختبارات)،
            # وكمان جداول SQLite الداخلية وسجل الترحيلات (الأخير بيتولد من الترحيلات نفسها).
            "SELECT name FROM sqlite_master WHERE type = 'table' "
            "AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '\\_%' ESCAPE '\\' "
            "AND name NOT LIKE 'd1\\_%' ESCAPE '\\' "
            "AND name <> 'schema_migrations'"
        )
    }


def normalize_sql(text):
    """تطبيع SQL مع **الحفاظ على النصوص الحرفية**.

    المسافات بتتوحّد والحالة بتتوطّى للكلمات المفتاحية بس — أي حاجة جوّه `'...'` أو `"..."` أو
    backtick أو `[...]` بتفضل زي ما هي. من غير كده فهرسان جزئيان بشرطين `'ACTIVE'` و`'active'`
    بيتطبعوا لنفس النص والفحص يقول تطابق رغم اختلاف الشرط.

    `[...]` مقتبس أسماء في SQLite (زي `"..."`)، ومفيش هروب جوّاه: بيتقفل عند أول `]`. المسافات
    جوّاه جزء من اسم العمود، فـ`[status  code]` مش `[status code]` — عشان كده بيتحفظ حرفيًا.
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
        if character in ("'", '"', "`", "["):
            if pending_space and out:
                out.append(" ")
            pending_space = False
            # `[` بيتقفل بـ`]`، والباقي بينقفل بنفسه.
            quote = "]" if character == "[" else character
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


def structure(connection, name):
    """بنية الجدول كاملة.

    - الأعمدة: `cid` (الترتيب الأصلي) ونوعها وNOT NULL والافتراضي والمفتاح.
    - الفهارس: unique وorigin وpartial، وأعمدتها وترتيبها، وcollation وترتيب الفرز من
      `index_xinfo`، وتعريف الفهرس من `sqlite_master.sql`.
    - المفاتيح الأجنبية: الجدول والعمود والمرجع وON UPDATE وON DELETE وMATCH.
    """
    columns = [
        (row[0], row[1], row[2] or "", row[3], row[4], row[5])
        for row in connection.execute('PRAGMA table_info("%s")' % name)
    ]
    indexes = []
    for row in connection.execute('PRAGMA index_list("%s")' % name):
        index_name, unique, origin, partial = row[1], row[2], row[3], row[4]
        members = [
            (member[0], member[2], member[3], member[4])  # seqno, column, desc, collation
            for member in connection.execute('PRAGMA index_xinfo("%s")' % index_name)
            if member[2] is not None
        ]
        definition = connection.execute(
            "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = ?", (index_name,)
        ).fetchone()
        # التعريف النصي بيتطابق بعد التطبيع: D1 وSQLite المباشر بيكتبوا نفس الـSQL
        # بمسافات/حالة أحرف مختلفة، والمقارنة الخام بتطلع فروق مش حقيقية.
        raw = (definition[0] if definition and definition[0] else "") or ""
        normalized = normalize_sql(raw)
        normalized = normalized.replace("if not exists ", "")
        indexes.append((index_name, unique, origin, partial, tuple(members), normalized))
    foreign = sorted(
        (row[2], row[3], row[4], row[5], row[6], row[7])  # table, from, to, on_update, on_delete, match
        for row in connection.execute('PRAGMA foreign_key_list("%s")' % name)
    )
    return {
        # الترتيب هنا **بالـcid** (الترتيب الأصلي للأعمدة) مش أبجدي.
        "columns": sorted(columns, key=lambda item: item[0]),
        "indexes": sorted(indexes, key=lambda item: item[0]),
        "foreign": foreign,
    }


def table_columns(connection, name):
    return {row[1] for row in connection.execute('PRAGMA table_info("%s")' % name)}


def restore_table(connection, name, objects_dir, chunks):
    """إرجاع صفوف جدول من الـchunks، وبيرجّع عدد الصفوف.

    `__rid` اللي في النسخ القديمة عمود اصطناعي بيتشال — **إلا** لو الجدول فيه عمود
    حقيقي بالاسم ده، ساعتها القيمة الأصلية بتتحفظ زي ما هي. (المصدّر الجديد مابيحطش
    `__rid` في الصف خالص؛ المؤشر بقى في متغير برّه بيانات الصف.)
    """
    real_columns = table_columns(connection, name)
    rows = 0
    for chunk in chunks:
        file_name = chunk["key"].replace("/", "__")
        with open(os.path.join(objects_dir, file_name)) as handle:
            for line in handle:
                if not line.strip():
                    continue
                row = json.loads(line)
                if "__rid" not in real_columns:
                    row.pop("__rid", None)
                columns = list(row.keys())
                statement = 'INSERT OR REPLACE INTO "%s" (%s) VALUES (%s)' % (
                    name,
                    ",".join('"' + column + '"' for column in columns),
                    ",".join("?" for _ in columns),
                )
                connection.execute(statement, [row[column] for column in columns])
                rows += 1
    return rows


def table_fingerprint(connection, name):
    """بصمة محتوى حتمية لكل جدول: sha256 على كل الصفوف بترتيب الأعمدة نفسه.

    العدّ لوحده مش كفاية: صف بيتغير وصف بيتضاف بيسيبوا نفس العدد، والاستعادة تبقى
    ناقصة من غير ما حد ياخد باله. البصمة بتتقارن بين المصدر والمستعاد (بند ٢٦).
    """
    columns = [row[1] for row in connection.execute('PRAGMA table_info("%s")' % name)]
    order = ", ".join('"%s"' % column for column in columns) if columns else "rowid"
    digest = hashlib.sha256()
    for row in connection.execute('SELECT * FROM "%s" ORDER BY %s' % (name, order)):
        digest.update(json.dumps(row, ensure_ascii=False, sort_keys=True, default=str).encode("utf-8"))
        digest.update(b"\n")
    return digest.hexdigest()


def self_check():
    """فحص ذاتي لبصمة المحتوى: نفس عدد الصفوف ومحتوى مختلف لازم يبان (بند ٢٦)."""
    first = sqlite3.connect(":memory:")
    second = sqlite3.connect(":memory:")
    for connection in (first, second):
        connection.execute("CREATE TABLE t (id TEXT, v INTEGER)")
        connection.executemany("INSERT INTO t VALUES (?, ?)", [("a", 1), ("b", 2)])
    second.execute("UPDATE t SET v = 3 WHERE id = 'a'")  # نفس العدد، محتوى مختلف
    first.commit()
    second.commit()
    stable = table_fingerprint(first, "t") == table_fingerprint(first, "t")
    differs = table_fingerprint(first, "t") != table_fingerprint(second, "t")
    same_count = (
        first.execute("SELECT count(*) FROM t").fetchone()[0]
        == second.execute("SELECT count(*) FROM t").fetchone()[0]
    )
    ok = stable and differs and same_count
    print(
        "self-check:",
        "ok" if ok else "failed",
        "· ثابت:", stable,
        "· بيمسك التغيير:", differs,
        "· نفس العدد:", same_count,
    )
    return 0 if ok else 1


def main():
    options = arguments()
    manifests = sorted(glob.glob(os.path.join(options["objects"], "backup__*__manifest.json")))
    if not manifests:
        print("مفيش manifest في", options["objects"])
        return 1
    manifest_path = manifests[-1]
    day = os.path.basename(manifest_path).split("__")[1]
    manifest = json.load(open(manifest_path))
    print("النسخة:", day, "· البيئة:", manifest.get("env"), "· مسار التشغيل:", manifest.get("run_id", "-"))

    restored_path = options["restored"]
    if os.path.exists(restored_path):
        os.remove(restored_path)
    dst = sqlite3.connect(restored_path)
    # قيود الـFK مقفولة أثناء الاستعادة: الترحيلات بتعمل جداول بأمام بعض، و`d1 export`
    # بيرتّب الجداول أبجديًا فبيطلع INSERT لجدول قبل CREATE TABLE لجدول تاني. من غير
    # السطر ده أي قاعدة فيها FK للأمام (أو مستوردة من `d1 export`) بتقع في النص.
    dst.execute("PRAGMA foreign_keys=OFF")

    # ١) نفس الترحيلات على قاعدة فاضية
    for path in sorted(glob.glob(os.path.join(options["migrations"], "*.sql"))):
        try:
            dst.executescript(open(path).read())
        except sqlite3.Error as error:
            print("migration failed:", path, error)
            return 1
    dst.commit()

    # ٢) إرجاع الصفوف من ملفات JSONL
    restored = {}
    for table in manifest["tables"]:
        restored[table["name"]] = restore_table(
            dst, table["name"], options["objects"], table["chunks"]
        )
    dst.commit()

    # ٣) مطابقة تلاتية + فحص بنية + مطابقة مجموعات الجداول
    src = sqlite3.connect(source_path())
    source_tables = table_names(src)
    restored_tables = table_names(dst)
    manifest_tables = {table["name"] for table in manifest["tables"]}
    set_mismatch = 0
    if not (source_tables == restored_tables == manifest_tables):
        set_mismatch = 1
        print("\n⚠️ مجموعات الجداول مختلفة:")
        for label, group in (
            ("في المصدر بس", source_tables - restored_tables - manifest_tables),
            ("في الـmanifest بس", manifest_tables - source_tables - restored_tables),
            ("في المستعاد بس", restored_tables - source_tables - manifest_tables),
        ):
            if group:
                print("  ", label, ":", ", ".join(sorted(group)))

    print("%-32s %8s %9s %9s %s" % ("table", "source", "manifest", "restored", "structure"))
    count_mismatch = 0
    structure_mismatch = 0
    content_mismatch = 0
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
        # المحتوى: نفس العدد مش دليل — لازم البصمة تتطابق كمان.
        same_content = False
        if same_structure:
            same_content = table_fingerprint(src, name) == table_fingerprint(dst, name)
            if not same_content:
                flags += " محتوى-مختلف"
                content_mismatch += 1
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
        "\nالإجمالي: المصدر %d · الـmanifest %d · المستعاد %d · اختلاف عدد %d · اختلاف بنية %d · اختلاف محتوى %d · اختلاف مجموعات %d"
        % (total_source, manifest_total, total_restored, count_mismatch, structure_mismatch, content_mismatch, set_mismatch)
    )
    ok = count_mismatch == 0 and structure_mismatch == 0 and content_mismatch == 0 and set_mismatch == 0
    return 0 if ok else 1


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        sys.exit(self_check())
    sys.exit(main())

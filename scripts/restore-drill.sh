#!/usr/bin/env bash
# تدريب استعادة كامل على قاعدة اختبار محلية: ترحيل ← تصدير ← إرجاع ← مطابقة عدد صفوف.
# مفيش أي لمس لبيانات الإنتاج، ومفيش أي مفتاح (وضع TIGRIS_TEST في wrangler.test.toml).
#
# الاستخدام: bash scripts/restore-drill.sh
set -uo pipefail
cd "$(dirname "$0")/.."
PORT="${DRILL_PORT:-8803}"
export MIGRATE_TOKEN="${MIGRATE_TOKEN:-local-dev-migrate-token}"
export BASE_URL="http://127.0.0.1:$PORT"
OBJECTS="${DRILL_OBJECTS:-/tmp/drill/objects}"

rm -rf .wrangler "$OBJECTS"
mkdir -p "$OBJECTS"
npx wrangler dev -c wrangler.test.toml --port "$PORT" --ip 127.0.0.1 >/tmp/drill-server.log 2>&1 &
SRV=$!
for _ in $(seq 1 60); do curl -s -m 2 -o /dev/null "$BASE_URL/v1/health" && break; sleep 1; done
curl -s -m 90 -X POST -H "x-migrate-token: $MIGRATE_TOKEN" -H 'content-type: application/json' -d '{}' \
  "$BASE_URL/v1/admin/migrate" > /tmp/drill-migrate.json
grep -q '0070_monitoring' /tmp/drill-migrate.json || { echo "الترحيل فشل"; head -c 400 /tmp/drill-migrate.json; kill -9 $SRV; exit 1; }

echo "== التصدير"
curl -s -X POST -H "x-migrate-token: $MIGRATE_TOKEN" "$BASE_URL/v1/admin/backup-run" | tee /tmp/drill-run.json
echo

echo "== سحب الكائنات من التخزين المحلي"
python3 - "$OBJECTS" <<'PY'
import glob, os, sqlite3, sys
objects = sys.argv[1]
src = [p for p in glob.glob('.wrangler/state/v3/d1/miniflare-D1DatabaseObject/*.sqlite') if 'metadata' not in p][0]
db = sqlite3.connect(src)
rows = db.execute("SELECT key, body FROM _test_backup_objects").fetchall()
for key, body in rows:
    open(os.path.join(objects, key.replace('/', '__')), 'w').write(body)
print('كائنات:', len(rows))
PY

kill -9 $SRV 2>/dev/null; wait 2>/dev/null

echo "== الإرجاع والمطابقة"
DRILL_OBJECTS="$OBJECTS" python3 scripts/restore_drill.py

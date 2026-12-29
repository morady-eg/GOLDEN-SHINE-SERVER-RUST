#!/usr/bin/env bash
# إعادة تهيئة قاعدة التطوير المحلية من الصفر.
#
# بيمسح حالة D1 المحلية، بيبني الـWorker، بيشغّل سيرفر محلي، بيطبّق كل الترحيلات
# من الأول، وبيتحقق إن السكيما الناتجة نضيفة (مفيش `mobile` ولا `national_id` نصّيين)
# وإن عدد الصفوف صفر. في الآخر بيقفل السيرفر.
#
# الاستخدام: bash scripts/reset-db.sh
set -uo pipefail
cd "$(dirname "$0")/.."

PORT="${PORT:-8790}"
MIGRATE_TOKEN="${MIGRATE_TOKEN:-local-dev-migrate-token}"
export PATH="$HOME/.cargo/bin:$PATH"
export WASM_BINDGEN_BIN="${WASM_BINDGEN_BIN:-/workspace/bin/wasm-bindgen-0.2.131-x86_64-unknown-linux-musl/wasm-bindgen}"
export WASM_OPT_BIN="${WASM_OPT_BIN:-/workspace/bin/binaryen-version_134.a/bin/wasm-opt}"

say() { printf '\n== %s\n' "$*"; }
note() { printf '   %s\n' "$*"; }
fail() { printf 'فشل: %s\n' "$*"; exit 1; }

kill_server() {
  for p in $(ss -lptn "sport = :$PORT" 2>/dev/null | grep -oE 'pid=[0-9]+' | cut -d= -f2 | sort -u); do
    kill -9 "$p" 2>/dev/null
  done
  pkill -f 'wrangler-dist' 2>/dev/null
  pkill -x workerd 2>/dev/null
  sleep 1
}

say "١) مسح القاعدة المحلية"
kill_server
rm -rf .wrangler || fail "مش قادر أمسح مجلد الحالة"
[ ! -d .wrangler ] || fail "مجلد الحالة لسه موجود"
note "اتمسح"

say "٢) بناء الـWorker من Rust"
worker-build --release >/tmp/reset-db-build.log 2>&1 || { tail -20 /tmp/reset-db-build.log; fail "البناء فشل"; }
note "تم"

say "٣) تشغيل سيرفر محلي على المنفذ $PORT"
npx wrangler dev -c wrangler.test.toml --port "$PORT" --ip 127.0.0.1 >/tmp/reset-db-server.log 2>&1 &
for _ in $(seq 1 60); do
  curl -s -m 2 -o /dev/null "http://127.0.0.1:$PORT/v1/health" && break
  sleep 1
done
curl -s -m 2 -o /dev/null "http://127.0.0.1:$PORT/v1/health" || fail "السيرفر ما ردّش"
note "شغال"

say "٤) تطبيق كل الترحيلات من الصفر"
applied=$(curl -s -m 60 -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate")
echo "$applied" | head -c 400; echo
echo "$applied" | grep -q '0043_drop_plaintext_pii' || fail "الترحيل 0043 ما اتطبقش"
note "كل الترحيلات اتطبقت"

say "٥) التحقق من السكيما النضيفة"
plain=$(npx wrangler d1 execute gs-payroll-local --local --json --command \
  "SELECT (SELECT count(*) FROM pragma_table_info('users') WHERE name = 'mobile') + (SELECT count(*) FROM pragma_table_info('employees') WHERE name IN ('mobile','national_id')) + (SELECT count(*) FROM pragma_table_info('system_bootstrap') WHERE name = 'mobile') AS c" 2>/dev/null \
  | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "أعمدة PII نصية: ${plain:-?} (المطلوب 0)"
[ "${plain:-1}" = "0" ] || fail "لسه فيه أعمدة نصية"

rows=$(npx wrangler d1 execute gs-payroll-local --local --json --command \
  "SELECT (SELECT count(*) FROM users) + (SELECT count(*) FROM employees) + (SELECT count(*) FROM sessions) AS c" 2>/dev/null \
  | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "صفوف المستخدمين والموظفين والجلسات: ${rows:-?} (المطلوب 0)"
[ "${rows:-1}" = "0" ] || fail "القاعدة مش فاضية"

tables=$(npx wrangler d1 execute gs-payroll-local --local --json --command \
  "SELECT count(*) AS c FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_cf_%' AND name NOT LIKE 'd1_%'" 2>/dev/null \
  | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "عدد الجداول: ${tables:-?}"
versions=$(npx wrangler d1 execute gs-payroll-local --local --json --command \
  "SELECT count(*) AS c FROM schema_migrations" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "عدد الترحيلات المسجّلة: ${versions:-?}"

say "٦) قفل السيرفر"
kill_server
note "القاعدة نضيفة وجاهزة"

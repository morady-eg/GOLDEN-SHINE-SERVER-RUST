#!/usr/bin/env bash
# تشغيل كل الاختبارات بأمر واحد، بشكل حتمي: قتل العمليات، قاعدة نضيفة، بناء مرة واحدة،
# تشغيل، انتظار جاهزية، اختبارات، تنظيف، وملخص. أي خطوة تفشل = خروج بخطأ واضح.
set -uo pipefail
cd "$(dirname "$0")/.."
ROOT=$(pwd)
PORT="${PORT:-8787}"
PROD_PORT="${PROD_PORT:-8788}"
export PATH="$HOME/.cargo/bin:$PATH"
export WASM_BINDGEN_BIN="${WASM_BINDGEN_BIN:-/workspace/bin/wasm-bindgen-0.2.131-x86_64-unknown-linux-musl/wasm-bindgen}"
export WASM_OPT_BIN="${WASM_OPT_BIN:-/workspace/bin/binaryen-version_134.a/bin/wasm-opt}"
export MIGRATE_TOKEN="${MIGRATE_TOKEN:-local-dev-migrate-token}"
export BOOTSTRAP_TOKEN="${BOOTSTRAP_TOKEN:-local-dev-bootstrap-token}"

PASS=0; FAIL=0; FAILED_NAMES=""; GROUP_ROWS=""
say() { printf '\n== %s\n' "$*"; }
note() { printf '   %s\n' "$*"; }

pids_on() { ss -lptn "sport = :$1" 2>/dev/null | grep -oE 'pid=[0-9]+' | cut -d= -f2 | sort -u; }

kill_all() {
  for port in "$PORT" "$PROD_PORT"; do
    for p in $(pids_on "$port"); do kill -9 "$p" 2>/dev/null; done
  done
  # أي workerd/wrangler متبقّي من تشغيل قديم (الاسم هنا مش بيتطابق مع السكربت نفسه)
  pkill -f 'wrangler-dist' 2>/dev/null
  pkill -f 'bin/wrangler' 2>/dev/null
  pkill -x workerd 2>/dev/null
}

wait_gone() {
  for _ in $(seq 1 40); do
    busy=0
    for port in "$PORT" "$PROD_PORT"; do
      [ -n "$(pids_on "$port")" ] && busy=1
      ss -lptn "sport = :$port" 2>/dev/null | grep -q LISTEN && busy=1
    done
    [ "$busy" = 0 ] && return 0
    sleep 0.5
  done
  return 1
}

wipe_state() {
  for _ in $(seq 1 20); do
    rm -rf .wrangler 2>/dev/null
    if [ ! -d .wrangler ]; then
      # تأكيد حقيقي: مفيش مجلد ومفيش ملفات حالة متبقية
      [ -z "$(find . -maxdepth 2 -name '.wrangler' -print -quit 2>/dev/null)" ] && return 0
    fi
    sleep 1
  done
  return 1
}

# بيتأكد إن القاعدة فاضية فعلًا قبل أي مرحلة. لو الجدول لسه مش موجود = فاضية.
# قراءة رقم واحد من القاعدة مع إعادة محاولة: نداء wrangler d1 ساعات بيرجع فاضي
# (قفل مؤقت) فالفحص كان بيسقط بسبب الشبكة مش بسبب البيانات. ٣ محاولات وبعدها فاضي.
d1_count() { # $1=SQL
  local value=""
  for _try in 1 2 3 4; do
    value=$(npx wrangler d1 execute gs-payroll-local --local --json --command "$1" 2>/dev/null \
      | grep -oE '"c": ?-?[0-9]+' | grep -oE '[-0-9]+' | head -1)
    [ -n "$value" ] && { printf '%s' "$value"; return 0; }
    sleep 2
  done
  printf '%s' ""
  return 1
}

assert_empty_db() { # $1=port (السيرفر لازم يكون شغال) $2=config
  local count
  count=$(npx wrangler d1 execute gs-payroll-local --local -c "${2:-wrangler.test.toml}" --json \
    --command "SELECT count(*) AS c FROM users" 2>/dev/null \
    | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
  if [ -z "$count" ]; then
    note "القاعدة فاضية (لسه مفيش جدول مستخدمين)"
    return 0
  fi
  note "عدد المستخدمين قبل المرحلة: $count (المطلوب 0)"
  [ "$count" = "0" ]
}

# تأسيس أول حساب بكلمة سر مؤقتة ثم تغييرها (السيرفر بيرفض أي شغل قبل التغيير).
bootstrap_and_rotate() { # $1=port
  local code
  code=$(curl -s -m 60 -o /dev/null -w '%{http_code}' -X POST -H "x-bootstrap-token: $BOOTSTRAP_TOKEN" \
    -H 'content-type: application/json' \
    -d '{"mobile":"01000000001","password":"Temp-Pass-2026!"}' \
    "http://127.0.0.1:$1/v1/bootstrap")
  [ "$code" = "201" ] || return 0
  local token
  token=$(curl -s -m 60 -X POST -H 'content-type: application/json' \
    -d '{"mobile":"01000000001","password":"Temp-Pass-2026!","device_fingerprint":"device-ops-0000000000"}' \
    "http://127.0.0.1:$1/v1/auth/login" | grep -oE '"token": ?"[^"]+"' | cut -d'"' -f4)
  [ -n "$token" ] || return 0
  curl -s -m 60 -o /dev/null -X POST -H "authorization: Bearer $token" \
    -H 'content-type: application/json' \
    -d '{"current_password":"Temp-Pass-2026!","new_password":"Staging-Pass-1"}' \
    "http://127.0.0.1:$1/v1/auth/password"
}

SERVER_PID=""
start_server() { # $1=config $2=port $3=log
  # مجلد tmp بتاع wrangler بيتلغبط لو فيه بقايا من تشغيل سابق.
  rm -rf .wrangler/tmp 2>/dev/null
  npx wrangler dev -c "$1" --port "$2" --ip 127.0.0.1 >"$3" 2>&1 &
  SERVER_PID=$!
}

wait_health() { # $1=port $2=seconds $3=log
  local deadline=$(( $(date +%s) + $2 ))
  while [ "$(date +%s)" -lt "$deadline" ]; do
    code=$(curl -s -m 3 -o /dev/null -w '%{http_code}' "http://127.0.0.1:$1/v1/health" 2>/dev/null)
    [ "$code" = "200" ] && return 0
    sleep 1
  done
  note "آخر ٢٠ سطر من اللوج:"
  tail -20 "$3" 2>/dev/null
  return 1
}

run_suite() { # $1=label, بقية المعاملات: ملفات الاختبار
  local label="$1"; shift
  out=$(node --test --test-concurrency=1 "$@" 2>&1)
  rc=$?
  echo "$out" | grep -E '^(not ok|# (tests|pass|fail))' | sed 's/^/   /'
  # تفاصيل الفشل: أول سطور الخطأ لكل اختبار فاشل، عشان السبب يبان في اللوج من غير تشغيل تاني.
  if [ "$rc" -ne 0 ]; then
    echo "$out" | awk '/^ *not ok/{seen=1} seen' | grep -E 'error:|expected:|actual:|!==|code:' | head -20 | sed 's/^/   ✗ /'
  fi
  local p f
  p=$(echo "$out" | awk '/^# pass/{print $3}')
  f=$(echo "$out" | awk '/^# fail/{print $3}')
  PASS=$((PASS + ${p:-0})); FAIL=$((FAIL + ${f:-0}))
  GROUP_ROWS="${GROUP_ROWS}| $label | ${p:-0} | ${f:-0} |
"
  if [ "${f:-1}" != "0" ]; then
    note "تفاصيل الفشل:"
    echo "$out" | tail -45 | sed 's/^/     /'
    FAILED_NAMES="$FAILED_NAMES
- $label: $(echo "$out" | awk '/^not ok/{print $3" "$4" "$5}' | tr '\n' ';')"
  fi
  [ "$rc" = 0 ]
}

# بيئات البناء عندنا بتقصر كل أمر على ١٢٠ ثانية، والسويت الكاملة أطول من كده.
# TEST_ALL_LINES="start,end" بيشغّل **نفس السكربت** مقطوع على السطور دي (مع سطور التهيئة ١–١٣٦)
# في ملف مؤقت جوه scripts/ عشان `dirname $0/..` يفضل صح. المخرجات بتتجمّع في لوج واحد.
if [ -n "${TEST_ALL_LINES:-}" ]; then
  # الملف المؤقت بره الريبو عشان ما يلوّثش الشجرة (المرحلة ٧ بتشترط شجرة نضيفة).
  root=$(cd "$(dirname "$0")/.." && pwd)
  chunk="$(mktemp /tmp/test-all-chunk.XXXXXX.sh)"
  # سطور التهيئة = كل حاجة قبل أول مرحلة (الدوال والمسارات والمتغيّرات)
  helpers_end=$(awk '/^say "١\) قتل/ {print NR - 1; exit}' "$0")
  {
    sed -n "1,${helpers_end}p" "$0" | sed "s|^cd \"\$(dirname \"\$0\")/..\"$|cd $root|"
    echo
    sed -n "${TEST_ALL_LINES}p" "$0"
    # ملخص الشريحة: العدادات بتضيع مع العملية، فبنتأكد إن كل شريحة بتقول نتيجتها،
    # وخروجها بغير صفر لو فيها فشل (printf بيولّد السطرين للشريحة نفسها).
    printf '\necho "## ملخص الشريحة %s: نجح=$PASS فشل=$FAIL ${FAILED_NAMES:+| الفاشلون:$FAILED_NAMES}"\n' "${TEST_ALL_LINES}"
    # تجميع الشرائح: كل شريحة بتسيب عداداتها وصفوف مجموعاتها في ملف حالة واحد،
    # عشان الشريحة الأخيرة تكتب تقرير كامل بأرقام التشغيل الحقيقي مش بأرقام شريحة واحدة.
    printf 'if [ -n "${GS_RUN_STATE:-}" ]; then\n  printf "%%s|%%s\\n" "$PASS" "$FAIL" >> "$GS_RUN_STATE.counts"\n  printf "%%s" "$GROUP_ROWS" >> "$GS_RUN_STATE.rows"\n  printf "%%s\\n" "$FAILED_NAMES" >> "$GS_RUN_STATE.failed"\n  printf "%%s|%%s|%%s|%%s\\n" "${users_count:-}" "${COUNT:-}" "${local_head:-}" "${remote_head:-}" >> "$GS_RUN_STATE.vars"\nfi\n'
    printf '[ "$FAIL" = "0" ]\n'

  } > "$chunk"
  ( unset TEST_ALL_LINES; bash "$chunk" )
  rc=$?
  rm -f "$chunk"
  exit "$rc"
fi

# worker-build ساعات بيضيّع ملف snippet (inline0.js) من مخرجات wasm-bindgen بسبب
# سباق على مجلد build/.tmp — والنتيجة إن wrangler بيفشل في بناء الوركر. بنتأكد إن
# كل ملفات الـsnippet موجودة، ولو ناقص ملف بنعيد توليده من نفس الـwasm.
# التعريف هنا (في التهيئة قبل أول مرحلة) عشان أي قطع للسكربت بـTEST_ALL_LINES يلاقيها.
ensure_snippets() {
  local missing=0 dir
  for dir in build/snippets/*/; do
    [ -d "$dir" ] || continue
    [ -f "$dir/inline0.js" ] || missing=1
  done
  if [ "$missing" = "1" ]; then
    rm -rf /tmp/wb-fix
    "$WASM_BINDGEN_BIN" --target bundler --out-dir /tmp/wb-fix \
      target/wasm32-unknown-unknown/release/gs_payroll_server.wasm >/dev/null 2>&1
    cp -a /tmp/wb-fix/snippets/. build/snippets/ 2>/dev/null
    note "ملفات snippet ناقصة: اتعاد توليدها"
  fi
  # تحقق نهائي: لو لسه ناقص، الفشل حقيقي ومش بيتعدّى.
  for dir in build/snippets/*/; do
    [ -d "$dir" ] || continue
    [ -f "$dir/inline0.js" ] || return 1
  done
  return 0
}

cleanup() {
  kill_all
  [ -n "$SERVER_PID" ] && kill -9 "$SERVER_PID" 2>/dev/null
  wait 2>/dev/null
}

trap cleanup EXIT

say "١) قتل أي عمليات قديمة والانتظار لحد ما تخرج فعلاً"
kill_all
wait_gone || { note "منافذ لسه مشغولة"; exit 1; }
note "تمام"



say "١ب) حارس الترحيلات: كل ملف في migrations/ مسجّل في src/migrations.rs والعكس"
files_list=$(ls migrations/*.sql | xargs -n1 basename | sed 's/\.sql$//' | sort)
code_list=$(grep -oE 'version: "[0-9]{4}_[a-z0-9_]+"' src/migrations.rs | sed 's/version: "//; s/"//' | sort)
missing_in_code=$(comm -23 <(echo "$files_list") <(echo "$code_list"))
missing_on_disk=$(comm -13 <(echo "$files_list") <(echo "$code_list"))
if [ -n "$missing_in_code" ] || [ -n "$missing_on_disk" ]; then
  note "ملفات مش مسجّلة في src/migrations.rs: ${missing_in_code:-مفيش}"
  note "مسجّلة ومش موجودة على القرص: ${missing_on_disk:-مفيش}"
  FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- حارس الترحيلات: فيه ملف مش مسجّل أو مسجّل ومش موجود"
else
  PASS=$((PASS+1)); GROUP_ROWS="${GROUP_ROWS}| حارس الترحيلات | 1 | 0 |
"
  note "كل ملفات الترحيل ($(echo "$files_list" | wc -l)) مسجّلة، ومفيش سجل بلا ملف"
fi
# اختبار سلبي للحارس نفسه: اسم ملف مش مسجّل لازم يتكشف.
fake_missing=$(comm -23 <(printf '%s\n9999_guard_self_test\n' "$files_list" | sort) <(echo "$code_list"))
if [ "$fake_missing" = "9999_guard_self_test" ]; then
  PASS=$((PASS+1)); GROUP_ROWS="${GROUP_ROWS}| حارس الترحيلات (اختبار سلبي) | 1 | 0 |
"
  note "الحارس بيكشف ملف مش مسجّل (اختبار سلبي تمام)"
else
  FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- الحارس مش بيكشف ملف مش مسجّل"
  note "الحارس ماكشفش الملف الوهمي: ${fake_missing:-فاضي}"
fi

say "٢) بناء الإصدار (مع ميزة حقن الأعطال للاختبار)"
# مسح مخرجات البناء القديمة: بقايا build/ من تشغيل مقطوع بتخلي wrangler يفشل
# في إيجاد ملفات الـsnippets، فالسيرفر ما بيقومش.
rm -rf build
# لازم نضمن إن البناء اتعاد بميزة حقن الأعطال: لو كان فيه بناء سابق من غير الميزة،
# cargo ساعات بيعتبره طازج والاختبارات بتفشل كلها لأن الهيدر ما بيعملش حاجة.
# (بنمسح آرتيفاكت الحزمة بدل لمس الملف: لمس الملف على الفوليوم ده ساعات بيخليه مقروء كـNUL)
#
# المسح الكامل بياكل ١٥+ دقيقة، فبقى **مشروط**: بنمسح بس لو آخر بناء ناجح كان لكوميت
# تاني (أو مفيش علامة). جوّه نفس الكوميت البناء incremental — والتشغيل التاني على نفس
# الكوميت بيبقى أسرع. السلامة مضمونة بالفحص اللي تحت: عدد `x-fault` في الـwasm لازم > 0،
# وإلا التشغيل بيقف. GS_FORCE_CLEAN=1 بيفرض المسح (تغيير في graph المكتبات).
BUILD_MARKER=/tmp/gs-fault-build.sha
# العلامة على **مدخلات البناء** (المانيفست والقفل والتولتشين) مش على الكوميت: تغيير كود
# عادي بيعمل rebuild incremental صح، والمسح الكامل مطلوب بس لما الـgraph أو نسخة مكتبة تتغير.
BUILD_KEY=$(cat Cargo.toml Cargo.lock rust-toolchain.toml 2>/dev/null | cksum | awk '{print $1"-"$2}')
HEAD_SHA=$(git rev-parse HEAD 2>/dev/null || echo none)
if [ "${GS_FORCE_CLEAN:-0}" = "1" ] || [ ! -f "$BUILD_MARKER" ] || [ "$(cat "$BUILD_MARKER" 2>/dev/null)" != "$BUILD_KEY" ]; then
  cargo clean -p gs-payroll-server >/dev/null 2>&1 || true
fi
worker-build --release --features fault-injection >/tmp/build.log 2>&1 || { tail -20 /tmp/build.log; exit 1; }
ensure_snippets || { note "ملفات snippet لسه ناقصة — البناء مش صالح"; FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- ملفات snippet ناقصة بعد إعادة التوليد"; }
FAULT_COUNT=$(strings build/index_bg.wasm | grep -c 'x-fault')
note "عدد مرات ظهور x-fault في wasm الاختبار: $FAULT_COUNT (المطلوب > 0)"
[ "$FAULT_COUNT" -gt 0 ] || { note "بناء الاختبار من غير ميزة حقن الأعطال — وقفت"; exit 1; }
# علامة البناء الناجح: أي تشغيل بعده بنفس مدخلات البناء يبقى incremental.
echo "$BUILD_KEY" > "$BUILD_MARKER"
note "البناء تمام"

say "٢ب) اختبارات وحدة Rust (ct_eq وغيره)"
unit_out=$(cargo test --lib 2>&1)
echo "$unit_out" | grep -E '^test result:' | sed 's/^/   /'
unit_pass=$(echo "$unit_out" | awk '/^test result:/{print $4}')
unit_fail=$(echo "$unit_out" | awk '/^test result:/{print $6}')
PASS=$((PASS + ${unit_pass:-0})); FAIL=$((FAIL + ${unit_fail:-0}))
GROUP_ROWS="${GROUP_ROWS}| وحدة Rust | ${unit_pass:-0} | ${unit_fail:-0} |
"
[ "${unit_fail:-1}" = "0" ] || FAILED_NAMES="$FAILED_NAMES
- اختبارات وحدة Rust فشلت"

say "٢ج) الترحيلات على قاعدة فيها بيانات (مش قاعدة فاضية بس)"
DATA_MIGRATIONS="0041_part2_employees 0042_user_status_op 0048_code_reservations_employee 0049_site_group_one_per_site 0050_site_close_op 0051_approval_requests 0052_final_keys_min_rank 0053_settings_and_rest_days 0054_settings_ranges_and_site_switch 0055_leave_requests 0056_employee_shift_optional 0057_attendance_keys 0058_leave_approval_snapshot 0059_rule_limits 0060_money_part5 0061_money_cap_atomic 0062_late_backfill_effective 0063_payroll_part6 0064_expense_window_five 0065_part8_notifications"
for mig in $DATA_MIGRATIONS; do
  if ! python3 scripts/migration-on-data-check.py "$mig"; then
    FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- الترحيل $mig فشل على قاعدة فيها بيانات"
  else
    PASS=$((PASS+1)); GROUP_ROWS="${GROUP_ROWS}| ترحيل على بيانات ($mig) | 1 | 0 |
"
  fi
done

say "٢هـ) كلمة السر المؤقتة: مفيش شغل قبل التغيير"
wipe_state || { note "المسح فشل"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-mustchange.log
wait_health "$PORT" 60 /tmp/server-mustchange.log || { note "السيرفر ما ردّش"; exit 1; }
curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate"
run_suite "كلمة السر المؤقتة" tests/must_change.test.mjs || true
kill_all; wait_gone || true

say "٣) التأسيس المتزامن على قاعدة فاضية خاصة بيه + تحقق مباشر من القاعدة"
wipe_state || { note "المسح فشل: مجلد الحالة لسه موجود بعد ٢٠ محاولة"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-conc.log
wait_health "$PORT" 60 /tmp/server-conc.log || { note "السيرفر ما ردّش"; exit 1; }
assert_empty_db "$PORT" || { note "القاعدة مش فاضية — وقفت بدل ما أشغّل على حالة قديمة"; exit 1; }
run_suite "تأسيس" tests/bootstrap_race.test.mjs || true
users_count=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM users" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "عدد المستخدمين في القاعدة بعد المحاولتين المتزامنتين: ${users_count:-?} (المطلوب 1)"
[ "$users_count" = "1" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- بعد التأسيس المتزامن عدد المستخدمين مش 1"; }
kill_all; wait_gone || true

say "٣ب) اختبارات التزامن على قاعدة فاضية"
wipe_state || { note "المسح فشل: مجلد الحالة لسه موجود بعد ٢٠ محاولة"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-conc.log
wait_health "$PORT" 60 /tmp/server-conc.log || { note "السيرفر ما ردّش"; exit 1; }
assert_empty_db "$PORT" || { note "القاعدة مش فاضية — وقفت"; exit 1; }
run_suite "تزامن" tests/concurrency.test.mjs || true

# تحقق مباشر من القاعدة: الجلسة النشطة للمستخدم اللي دخل من جهازين لازم تكون واحدة.
alive=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM sessions s WHERE s.revoked_at IS NULL AND s.user_id = (SELECT user_id FROM sessions GROUP BY user_id HAVING count(*) > 1 ORDER BY max(created_at) DESC LIMIT 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "الجلسات النشطة للمستخدم اللي دخل من جهازين: ${alive:-?} (المطلوب 1)"
[ "$alive" = "1" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- عدد الجلسات النشطة مش 1 بعد دخول جهازين"; }

kill_all; wait_gone || true

say "٤) المجموعة الأساسية على قاعدة فاضية"
wipe_state || { note "المسح فشل: مجلد الحالة لسه موجود بعد ٢٠ محاولة"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-main.log
wait_health "$PORT" 60 /tmp/server-main.log || { note "السيرفر ما ردّش"; exit 1; }
assert_empty_db "$PORT" || { note "القاعدة مش فاضية — وقفت بدل ما أشغّل على حالة قديمة"; exit 1; }
run_suite "أساسي" tests/foundation.test.mjs tests/security.test.mjs tests/users.test.mjs tests/users_review2.test.mjs tests/users_devices_state.test.mjs || true
kill_all; wait_gone || true

multi=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT user_id FROM sessions WHERE revoked_at IS NULL GROUP BY user_id HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "حسابات عندها أكتر من جلسة نشطة: ${multi:-?} (المطلوب 0)"
[ "${multi:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه حساب عنده أكتر من جلسة نشطة"; }

logout_rows=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM audit_log WHERE action = 'auth.logout'" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "سطور تدقيق الخروج: ${logout_rows:-?} (المطلوب >= 1)"
[ "${logout_rows:-0}" -ge 1 ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- مفيش أي سطر تدقيق لخروج ناجح"; }

resetdup=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT actor_user_id FROM audit_log WHERE action = 'auth.password_reset' GROUP BY actor_user_id HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "مستخدمين اتسجل لهم إعادة تعيين أكتر من مرة: ${resetdup:-?} (المطلوب 0)"
[ "${resetdup:-1}" -eq 0 ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- سطر تدقيق إعادة تعيين مكرر"; }

duplog=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT entity_id FROM audit_log WHERE action = 'auth.logout' GROUP BY entity_id HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "جلسات اتسجل لها خروج أكتر من مرة: ${duplog:-?} (المطلوب 0)"
[ "${duplog:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- تدقيق خروج مكرر"; }

plainusers=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM users WHERE mobile_enc IS NULL" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "حسابات موبايلها مش مشفّر: ${plainusers:-?} (المطلوب 0)"
[ "${plainusers:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه حساب موبايله مش مشفّر"; }

nohash=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM users WHERE mobile_hash IS NULL" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "حسابات من غير بصمة موبايل بعد الإنشاء والتأسيس: ${nohash:-?} (المطلوب 0)"
[ "${nohash:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه حساب بصمته NULL بعد الإنشاء (يعني البحث الخام لسه شغال)"; }

# زوج التشفير/البصمة: صف بواحد منهم بس لازم يترفض من قيد الجدول.
halfpii=$(npx wrangler d1 execute gs-payroll-local --local --command \
  "INSERT INTO users (id, mobile_hash, role_id, password_hash, password_salt, password_algo, password_iterations, must_change, status) VALUES ('99999999-9999-4999-8999-999999999999', 'deadbeef', 'role-ops', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'bbbbbbbbbbbbbbbb', 'pbkdf2-sha256', 1000, 0, 'active')" 2>&1 | grep -c "pii pair incomplete")
note "صف فيه بصمة بدون تشفير اترفض: ${halfpii:-0} (المطلوب 1)"
[ "${halfpii:-0}" = "1" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- الجدول قبل صف فيه بصمة بدون تشفير"; }

# سجل تغييرات الملف: حقول PII مش مسموح تتسجل.
piievent=$(npx wrangler d1 execute gs-payroll-local --local --command \
  "INSERT INTO employee_profile_events (id, employee_id, field, old_value, new_value) VALUES ('pii-event-check', 'x', 'mobile', '01000000000', '01000000001')" 2>&1 | grep -c "CHECK constraint failed")
note "حدث تغيير بحقل mobile اترفض: ${piievent:-0} (المطلوب 1)"
[ "${piievent:-0}" = "1" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- سجل تغييرات الملف بيقبل حقول PII"; }

dupuser=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT action, entity_id FROM audit_log WHERE action IN ('user.block','user.unblock') GROUP BY action, entity_id HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "أحداث تدقيق مكررة لحظر/فتح المستخدمين: ${dupuser:-?} (المطلوب 0)"
[ "${dupuser:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه حدث تدقيق مكرر لحظر أو فتح مستخدم"; }

dupdev=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT action, entity_id FROM audit_log WHERE action IN ('device.approved','device.block') GROUP BY action, entity_id HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "أحداث تدقيق مكررة للأجهزة (اعتماد/حظر): ${dupdev:-?} (المطلوب 0)"
[ "${dupdev:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه حدث تدقيق مكرر لجهاز (اعتماد أو حظر)"; }

notif=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM notifications WHERE kind = 'device_new_login'" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "إشعارات دخول جهاز جديد لمدير التشغيل: ${notif:-?} (المطلوب >= 1)"
[ "${notif:-0}" -ge 1 ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- مفيش إشعار لمدير التشغيل عند دخول جهاز جديد"; }

say "٤أ) السكيما النضيفة: مفيش أعمدة PII نصية"
plain_cols=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT (SELECT count(*) FROM pragma_table_info('users') WHERE name = 'mobile') + (SELECT count(*) FROM pragma_table_info('employees') WHERE name IN ('mobile','national_id')) + (SELECT count(*) FROM pragma_table_info('system_bootstrap') WHERE name = 'mobile') AS c" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "أعمدة PII نصية في القاعدة: ${plain_cols:-?} (المطلوب 0)"
[ "${plain_cols:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- لسه فيه أعمدة PII نصية في السكيما"; }

say "٤ب) قبول ملف التصدير على قاعدة فاضية"
wipe_state || { note "المسح فشل: مجلد الحالة لسه موجود بعد ٢٠ محاولة"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-export.log
wait_health "$PORT" 60 /tmp/server-export.log || { note "السيرفر ما ردّش"; exit 1; }
assert_empty_db "$PORT" || { note "القاعدة مش فاضية — وقفت"; exit 1; }
run_suite "قبول التصدير" tests/export_acceptance.test.mjs || true

kill_all; wait_gone || true

say "٤د) عدّاد المحاولات: مفيش مفتاح خام حتى مع مدخلات غلط"
wipe_state || { note "المسح فشل"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-attempts.log
wait_health "$PORT" 60 /tmp/server-attempts.log || { note "السيرفر ما ردّش"; exit 1; }
curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate"
run_suite "عدّاد المحاولات" tests/attempts_key.test.mjs || true
rawattempts=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM login_attempts WHERE length(replace(replace(mobile,'reset_issue:',''),'reset:','')) <> 64 OR replace(replace(mobile,'reset_issue:',''),'reset:','') GLOB '*[^0-9a-f]*'" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
totalattempts=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM login_attempts" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "صفوف عدّاد المحاولات: ${totalattempts:-?}، منها بمفتاح مش بصمة: ${rawattempts:-?} (المطلوب 0)"
[ "${rawattempts:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه مفتاح خام في login_attempts"; }
[ "${totalattempts:-0}" -ge 1 ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- العدّاد ما سجلش أي محاولة"; }
kill_all; wait_gone || true

say "٤هـ) كود الموظف: توليد على السيرفر وحجز دائم"
wipe_state || { note "المسح فشل"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-employees.log
wait_health "$PORT" 60 /tmp/server-employees.log || { note "السيرفر ما ردّش"; exit 1; }
curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate"
# أول حساب (مدير تشغيل) قبل اختبارات الموظفين — بكلمة مؤقتة بتتغير فورًا.
bootstrap_and_rotate "$PORT"
npx wrangler d1 execute gs-payroll-local --local --file tests/fixtures/employees-base.sql >/tmp/employees-base.log 2>&1 \
  || { note "تحميل البيانات الأساسية فشل"; FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- تحميل بيانات الموظفين الأساسية فشل"; }
run_suite "كود الموظف" tests/employees_code.test.mjs || true
run_suite "ملف الموظف" tests/employees_profile.test.mjs || true
run_suite "تعديل الموظف" tests/employees_edit.test.mjs || true
run_suite "وسائط وحذف الموظف" tests/employees_media_delete.test.mjs || true
run_suite "استيراد الموظفين" tests/employees_import.test.mjs || true
run_suite "المواقع والورديات" tests/sites_shifts.test.mjs || true
  run_suite "سحب الإشراف (بند ٥٦)" tests/supervision_revoke_p1.test.mjs || true
run_suite "قواعد الوقت" tests/time_rules.test.mjs || true
run_suite "صلاحيات الجزء ٤" tests/permissions_part4.test.mjs || true
run_suite "طلبات الموافقة (الجزء ٤)" tests/approvals_part4.test.mjs || true
run_suite "إعدادات الجزء ٤" tests/settings_part4.test.mjs || true
run_suite "راحة أسبوعية (الجزء ٤)" tests/leaves_part4.test.mjs || true
run_suite "بصمة وتصنيف (الجزء ٤)" tests/attendance_part4.test.mjs || true
run_suite "مصفوفة GPS (الجزء ٤)" tests/gps_matrix_part4.test.mjs || true
# الجزء ٥: كل حركة ليها سطر موافقة واحد على الأقل، وكل مبلغ مرجعي فريد، والشهر المقفول بيترفض.
money_refs=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT reference FROM (SELECT reference FROM expenses WHERE reference IS NOT NULL UNION ALL SELECT reference FROM extra_shifts WHERE reference IS NOT NULL UNION ALL SELECT reference FROM penalties WHERE reference IS NOT NULL UNION ALL SELECT reference FROM bonuses WHERE reference IS NOT NULL) GROUP BY reference HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "أرقام مرجعية مكررة: ${money_refs:-?} (المطلوب 0)"
[ "${money_refs:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES money_refs!=0"; }
money_steps=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM expenses e WHERE NOT EXISTS (SELECT 1 FROM approvals a WHERE a.entity_type = 'expense' AND a.entity_id = e.id)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "مصاريف من غير سطر موافقة: ${money_steps:-?} (المطلوب 0)"
[ "${money_steps:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES money_steps!=0"; }
# جدول حاجز التزامن لاختبار السباق الحتمي — بيعمله الـharness هنا، مش ترحيل إنتاج.
npx wrangler d1 execute gs-payroll-local --local \
  --command "CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))" \
  >/tmp/barrier-table.log 2>&1 || { note "إنشاء جدول الحاجز فشل"; FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- جدول _test_barrier ما اتعملش"; }
run_suite "موانع مراجعة الإغلاق (الجزء ٤)" tests/blockers_part4.test.mjs || true
# بعد الموانع: ممنوع أكتر من سطر تدقيق واحد لنفس البصمة (دليل إن الخاسر ماكتبش حاجة).
dupaudit=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT entity_id FROM audit_log WHERE action IN ('attendance.approved','attendance.rejected','attendance.edited') GROUP BY entity_id HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "بصمات ليها أكتر من سطر تدقيق قرار: ${dupaudit:-?} (المطلوب 0)"
# وكل بصمة اتحسمت لازم يكون ليها سطر تدقيق واحد بالظبط (مش صفر كمان).
missingaudit=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM attendance a WHERE a.review_status IN ('approved','edited','rejected') AND (SELECT count(*) FROM audit_log g WHERE g.entity_id = a.id AND g.action IN ('attendance.approved','attendance.rejected','attendance.edited')) <> 1" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "بصمات محسومة من غير سطر تدقيق واحد بالظبط: ${missingaudit:-?} (المطلوب 0)"
if [ "${missingaudit:-1}" = "0" ]; then PASS=$((PASS+1)); GROUP_ROWS="${GROUP_ROWS}| تدقيق قرار واحد لكل بصمة محسومة | 1 | 0 |
"; else FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه بصمة محسومة من غير سطر تدقيق واحد"; fi
if [ "${dupaudit:-1}" = "0" ]; then PASS=$((PASS+1)); GROUP_ROWS="${GROUP_ROWS}| تدقيق قرار المراجعة (سطر واحد للفائز) | 1 | 0 |
"; else FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه بصمة ليها أكتر من سطر تدقيق قرار"; fi
# فشل محقون جوه معاملة الإنشاء: الحجز لازم يرجع معاه (مفيش كود محجوز من غير موظف).
res_before=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employee_code_reservations" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
fault_code=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "authorization: Bearer $(curl -s -X POST -H 'content-type: application/json' -d '{"mobile":"01000000001","password":"Staging-Pass-1","device_fingerprint":"device-ops-0000000000"}' http://127.0.0.1:$PORT/v1/auth/login | grep -oE '"token": ?"[^"]+"' | cut -d'"' -f4)" \
  -H 'content-type: application/json' -H 'x-fault: employee_tx' \
  -d '{"name_ar":"موظف عطل","mobile":"01000007777","national_id":"29001011237777","job_id":"11111111-1111-4111-8111-111111111111","shift_id":"33333333-3333-4333-8333-333333333333","hired_at":"2026-12-01"}' \
  http://127.0.0.1:$PORT/v1/employees)
res_after=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employee_code_reservations" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "إنشاء بعطل محقون رجّع ${fault_code:-?}، والحجوزات قبل ${res_before:-?} وبعد ${res_after:-?} (المطلوب متساويين)"
# استيراد بعطل محقون في آخر خطوة: صفر موظفين جداد وصفر حجوزات يتيمة.
emp_before=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employees" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
imp_before=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employee_code_reservations" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
imp_code=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "authorization: Bearer $(curl -s -X POST -H 'content-type: application/json' -d '{"mobile":"01000000001","password":"Staging-Pass-1","device_fingerprint":"device-ops-0000000000"}' http://127.0.0.1:$PORT/v1/auth/login | grep -oE '"token": ?"[^"]+"' | cut -d'"' -f4)" \
  -H 'content-type: application/json' -H 'x-fault: employee_tx' \
  -d '{"rows":[{"name_ar":"موظف استيراد عطل","mobile":"01000007766","national_id":"29001011237766","job":"11111111-1111-4111-8111-111111111111","shift":"33333333-3333-4333-8333-333333333333","hired_at":"2026-12-01"}]}' \
  -o /tmp/import-fault.json http://127.0.0.1:$PORT/v1/employees/import)
note "رد الاستيراد بعطل: $(head -c 200 /tmp/import-fault.json 2>/dev/null)"
emp_after=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employees" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
imp_after=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employee_code_reservations" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "استيراد بعطل محقون رجّع ${imp_code:-?}، الموظفين ${emp_before:-?}→${emp_after:-?}، الحجوزات ${imp_before:-?}→${imp_after:-?} (المطلوب 500 والعددين متساويين)"
[ "${imp_code:-0}" = "500" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- الاستيراد بعطل محقون مرجّعش 500"; }
[ "${emp_before:-x}" = "${emp_after:-y}" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- الاستيراد بعطل محقون ساب موظفين"; }
[ "${imp_before:-x}" = "${imp_after:-y}" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- الاستيراد بعطل محقون ساب حجوزات يتيمة"; }

# تصادم كود محقون بعدة صفوف: الاستيراد بيعيد المحاولة وينجح، والعدد بيزيد بعدد الصفوف.
emp_before2=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employees" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
multi_code=$(curl -s -o /tmp/import-multi.json -w '%{http_code}' -X POST -H "authorization: Bearer $(curl -s -X POST -H 'content-type: application/json' -d '{"mobile":"01000000001","password":"Staging-Pass-1","device_fingerprint":"device-ops-0000000000"}' http://127.0.0.1:$PORT/v1/auth/login | grep -oE '"token": ?"[^"]+"' | cut -d'"' -f4)" \
  -H 'content-type: application/json' -H 'x-fault: import_code_conflict' \
  -d '{"rows":[{"name_ar":"موظف تصادم أ","mobile":"01000008801","national_id":"29001011238801","job":"11111111-1111-4111-8111-111111111111","shift":"33333333-3333-4333-8333-333333333333","hired_at":"2026-12-01"},{"name_ar":"موظف تصادم ب","mobile":"01000008802","national_id":"29001011238802","job":"11111111-1111-4111-8111-111111111111","shift":"33333333-3333-4333-8333-333333333333","hired_at":"2026-12-01"},{"name_ar":"موظف تصادم ج","mobile":"01000008803","national_id":"29001011238803","job":"11111111-1111-4111-8111-111111111111","shift":"33333333-3333-4333-8333-333333333333","hired_at":"2026-12-01"}]}' \
  http://127.0.0.1:$PORT/v1/employees/import)
emp_after2=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employees" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
imported2=$(grep -oE '"imported": ?[0-9]+' /tmp/import-multi.json 2>/dev/null | grep -oE '[0-9]+' | head -1)
no_link=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employees e WHERE NOT EXISTS (SELECT 1 FROM employee_code_reservations r WHERE r.employee_id = e.id)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "تصادم محقون بـ٣ صفوف رجّع ${multi_code:-?} والمستورد ${imported2:-?}، الموظفين ${emp_before2:-?}→${emp_after2:-?} (المطلوب 201 و3 و+3)"
note "موظفين من غير ربط حجز (employee_id): ${no_link:-?} (المطلوب 0)"
[ "${multi_code:-0}" = "201" ] && [ "${imported2:-0}" = "3" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- تصادم الكود المحقون ما نجحش بعد إعادة المحاولة"; }
[ "$(( ${emp_after2:-0} - ${emp_before2:-0} ))" = "3" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- عدد الموظفين بعد التصادم المحقون مش +3"; }
[ "${no_link:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه موظف من غير ربط حجز بالـemployee_id"; }

# close_op_id: مقفول = فيه علامة، ومفتوح = مفيهوش، ومفيش site.closed لموقع لسه مفتوح.
closed_no_op=$(d1_count "SELECT count(*) AS c FROM sites WHERE status = 'closed' AND close_op_id IS NULL")
open_with_op=$(d1_count "SELECT count(*) AS c FROM sites WHERE status = 'active' AND close_op_id IS NOT NULL")
closed_without_audit=$(d1_count "SELECT count(*) AS c FROM sites s WHERE s.status = 'closed' AND NOT EXISTS (SELECT 1 FROM audit_log a WHERE a.action = 'site.closed' AND a.entity_id = s.id)")
audit_on_open=$(d1_count "SELECT count(*) AS c FROM audit_log a WHERE a.action = 'site.closed' AND EXISTS (SELECT 1 FROM sites s WHERE s.id = a.entity_id AND s.status = 'active')")
note "مواقع مقفولة بلا close_op_id: ${closed_no_op:-?} (0)، مفتوحة بعلامة: ${open_with_op:-?} (0)، مقفولة بلا تدقيق: ${closed_without_audit:-?} (0)، تدقيق قفل لموقع مفتوح: ${audit_on_open:-?} (0)"
[ "${closed_no_op:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- موقع مقفول بلا close_op_id"; }
[ "${open_with_op:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- موقع مفتوح وعليه close_op_id"; }
[ "${closed_without_audit:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- موقع مقفول بلا سطر تدقيق"; }
[ "${audit_on_open:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- سطر site.closed لموقع لسه مفتوح (تراجع سايب أثر)"; }

# سطر قفل واحد بالظبط لكل موقع (مفيش site.closed مكرر).
dup_close=$(d1_count "SELECT count(*) AS c FROM (SELECT entity_id FROM audit_log WHERE action = 'site.closed' GROUP BY entity_id HAVING count(*) > 1)")
note "مواقع ليها أكتر من سطر site.closed: ${dup_close:-?} (المطلوب 0)"
[ "${dup_close:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه موقع ليه أكتر من سطر تدقيق site.closed"; }

# كل موظف له صف حالة `active` واحد بالظبط، ومفيش موظف من غير سجل.
no_history=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM employees e WHERE NOT EXISTS (SELECT 1 FROM employee_status_history h WHERE h.employee_id = e.id AND h.status = 'active')" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
dup_history=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT employee_id FROM employee_status_history WHERE status = 'active' GROUP BY employee_id HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "موظفين من غير سجل حالة: ${no_history:-?} (المطلوب 0)، وسجلات مكررة: ${dup_history:-?} (المطلوب 0)"
[ "${no_history:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه موظف من غير سجل حالة"; }
[ "${dup_history:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه أكتر من صف حالة active لنفس الموظف"; }

[ "${fault_code:-0}" = "500" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- العطل المحقون في الإنشاء ما رجعش 500"; }
[ "${res_before:-x}" = "${res_after:-y}" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه حجز كود يتيم بعد فشل الإنشاء"; }

codes=$(npx wrangler d1 execute gs-payroll-local --local --json \
  --command "SELECT count(*) AS c FROM (SELECT code FROM employees GROUP BY code HAVING count(*) > 1)" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "أكواد مكررة بين الموظفين: ${codes:-?} (المطلوب 0)"
[ "${codes:-1}" = "0" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- فيه كود موظف مكرر"; }
reserved=""
for _try in 1 2 3; do
  reserved=$(npx wrangler d1 execute gs-payroll-local --local --json \
    --command "SELECT count(*) AS c FROM employee_code_reservations" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
  [ -n "$reserved" ] && break
  sleep 2
done
note "أكواد محجوزة: ${reserved:-?} (المطلوب >= 4)"
[ "${reserved:-0}" -ge 4 ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- الحجز الدائم مش شغال"; }
kill_all; wait_gone || true

# الجزء ٥ على قاعدة نضيفة خاصة بيه: بيعمل bootstrap بنفسه، وفصله بيقصّر الشريحة اللي قبله
# (كانت بتعدي سقف مدة التنفيذ عندي) وبيخلي الاختبار مش معتمد على بقايا بيانات غيره.
say "٤و) الحركات المالية (الجزء ٥) على قاعدة فاضية"
wipe_state || { note "المسح فشل"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-money.log
wait_health "$PORT" 60 /tmp/server-money.log || { note "السيرفر ما ردّش"; exit 1; }
curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate"
npx wrangler d1 execute gs-payroll-local --local --command \
  "CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))" >/tmp/money-barrier.log 2>&1 \
  || note "جدول الحاجز ما اتعملش (الاختبار بيعمله بنفسه)"
run_suite "الحركات المالية (الجزء ٥)" tests/money_part5.test.mjs || true
kill_all; wait_gone || true

# الجزء ٦ على قاعدة ناضجة خاصة بيه: بيعمل bootstrap بنفسه وبيزرع بياناته.
say "٤ز) المرتب وكشف الشهر (الجزء ٦) على قاعدة فاضية"
wipe_state || { note "المسح فشل"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-payroll.log
wait_health "$PORT" 60 /tmp/server-payroll.log || { note "السيرفر ما ردّش"; exit 1; }
curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate"
run_suite "المرتب وكشف الشهر (الجزء ٦)" tests/payroll_part6.test.mjs || true
kill_all; wait_gone || true

# الجزء ٧ على قاعدة ناضجة خاصة بيه.
say "٤ح) قفل الشهر والاعتماد (الجزء ٧) على قاعدة فاضية"
wipe_state || { note "المسح فشل"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-month-close.log
wait_health "$PORT" 60 /tmp/server-month-close.log || { note "السيرفر ما ردّش"; exit 1; }
curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate"
run_suite "قفل الشهر والاعتماد (الجزء ٧)" tests/month_close_part7.test.mjs || true
  run_suite "حارس الشهر المقفول (بند ٤٩)" tests/month_guard_p1.test.mjs || true
kill_all; wait_gone || true

say "٤ط) الإشعارات والمهام المجدولة (الجزء ٨) على قاعدة فاضية"
wipe_state || { note "المسح فشل"; exit 1; }
start_server wrangler.test.toml "$PORT" /tmp/server-notifications.log
wait_health "$PORT" 60 /tmp/server-notifications.log || { note "السيرفر ما ردّش"; exit 1; }
curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
  -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PORT/v1/admin/migrate"
run_suite "الإشعارات والمهام (الجزء ٨)" tests/notifications_part8.test.mjs || true
run_suite "الإعدادات وإعادة التعيين (الجزء ٩)" tests/settings_reset_part9.test.mjs || true
run_suite "المراقبة وسجل الأخطاء (الجزء ١٠)" tests/monitoring_part10.test.mjs || true
  run_suite "عدّاد الكتابة مع النسخ (بند ٦٦)" tests/backup_counter_coverage.test.mjs || true
run_suite "مراجعة P1 — الدفعة الأولى" tests/review_p1_part11.test.mjs || true
run_suite "المراجعة الشاملة ١" tests/full_review_01.test.mjs || true
run_suite "مسارات حسابي" tests/me_routes.test.mjs || true
kill_all; wait_gone || true

say "٤ي) pepper: من غير مفتاح أو بمفتاح فاضي = مفيش تأسيس ولا دخول"
# التعويض الأساسي على الخطة المجانية هو الـpepper. لازم يثبت إن غيابه **بيوقف** مسار
# كلمات السر (٥٠٠) مش بيشتغل بمفتاح افتراضي، وإن السيرفر نفسه لسه شغال (health = ٢٠٠).
PEPPER_PORT=$((PORT + 40))
cp .dev.vars /tmp/dev.vars.keep
for pepper_mode in missing empty; do
  wipe_state || { note "المسح فشل"; exit 1; }
  if [ "$pepper_mode" = "missing" ]; then
    grep -v '^PASSWORD_PEPPER=' /tmp/dev.vars.keep > .dev.vars
  else
    sed 's/^PASSWORD_PEPPER=.*/PASSWORD_PEPPER=""/' /tmp/dev.vars.keep > .dev.vars
  fi
  start_server wrangler.test.toml "$PEPPER_PORT" "/tmp/server-pepper-$pepper_mode.log"
  if ! wait_health "$PEPPER_PORT" 60 "/tmp/server-pepper-$pepper_mode.log"; then
    cp /tmp/dev.vars.keep .dev.vars
    note "السيرفر ما ردّش (pepper: $pepper_mode)"; exit 1
  fi
  curl -s -m 60 -o /dev/null -X POST -H "x-migrate-token: $MIGRATE_TOKEN" \
    -H 'content-type: application/json' -d '{}' "http://127.0.0.1:$PEPPER_PORT/v1/admin/migrate"
  boot_code=$(curl -s -m 30 -o /dev/null -w '%{http_code}' -X POST \
    -H 'content-type: application/json' -H 'x-bootstrap-token: '"$BOOTSTRAP_TOKEN" \
    -H 'cf-connecting-ip: 10.44.1.1' \
    -d '{"mobile":"01000000001","password":"Temp-Pass-2026!"}' \
    "http://127.0.0.1:$PEPPER_PORT/v1/bootstrap")
  login_code=$(curl -s -m 30 -o /dev/null -w '%{http_code}' -X POST \
    -H 'content-type: application/json' -H 'cf-connecting-ip: 10.44.1.1' \
    -d '{"mobile":"01000000001","password":"Temp-Pass-2026!","device_fingerprint":"device-pepper-000001"}' \
    "http://127.0.0.1:$PEPPER_PORT/v1/auth/login")
  health_code=$(curl -s -m 10 -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PEPPER_PORT/v1/health")
  kill_all; wait_gone || true
  if [ "$boot_code" = "500" ] && [ "$login_code" = "500" ] && [ "$health_code" = "200" ]; then
    PASS=$((PASS+1)); GROUP_ROWS="${GROUP_ROWS}| pepper ($pepper_mode) | 1 | 0 |
"
    note "pepper ($pepper_mode): تأسيس ٥٠٠، دخول ٥٠٠، والسيرفر شغال ٢٠٠"
  else
    FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- pepper ($pepper_mode): تأسيس $boot_code، دخول $login_code، health $health_code"
    note "pepper ($pepper_mode) فشل: تأسيس $boot_code، دخول $login_code، health $health_code"
  fi
done
cp /tmp/dev.vars.keep .dev.vars
rm -f /tmp/dev.vars.keep

say "٥) بناء الإنتاج (بدون ميزة حقن الأعطال) وإثبات إن الهيدر مش موجود في الملف"
worker-build --release >/tmp/build-prod.log 2>&1 || { tail -20 /tmp/build-prod.log; exit 1; }
ensure_snippets || { note "ملفات snippet لسه ناقصة في بناء الإنتاج"; FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- ملفات snippet ناقصة في بناء الإنتاج"; }
COUNT=$(strings build/index_bg.wasm | grep -c 'x-fault')
note "عدد مرات ظهور x-fault في wasm الإنتاج: $COUNT (المطلوب 0)"
[ "$COUNT" = "0" ] || { note "الفشل: الهيدر موجود في بناء الإنتاج"; FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- بناء الإنتاج فيه x-fault"; }

say "٦) اختبار الإنتاج: الهيدر بيتجاهل"
wipe_state || { note "المسح فشل: مجلد الحالة لسه موجود بعد ٢٠ محاولة"; exit 1; }
start_server wrangler.prod.toml "$PROD_PORT" /tmp/server-prod.log
wait_health "$PROD_PORT" 60 /tmp/server-prod.log || { note "سيرفر الإنتاج ما ردّش"; exit 1; }
assert_empty_db "$PROD_PORT" wrangler.prod.toml || { note "قاعدة الإنتاج مش فاضية — وقفت"; exit 1; }
PROD_BASE_URL="http://127.0.0.1:$PROD_PORT" run_suite "إنتاج" tests/fault_production.test.mjs || true

# جهاز pending واحد اتعمد مرتين في نفس اللحظة: لازم سطر تدقيق واحد بس.
# المجموع في المرحلة = 1 (اختبار «الجهاز الجديد محتاج موافقة») + 5 (جولات اختبار
# سباق أول جهاز، كل جولة على حساب جديد بتعتمد جهاز واحد). الرقم ثابت لأن القاعدة
# بتتمسح قبل المرحلة. الموبايل مش قابل للفلترة (مشفّر)، فبنعدّ الكل.
prodapproved=$(npx wrangler d1 execute golden-shine-hr-production --local -c wrangler.prod.toml --json \
  --command "SELECT count(*) AS c FROM audit_log WHERE action = 'device.approved'" 2>/dev/null | grep -oE '"c": ?[0-9]+' | grep -oE '[0-9]+' | head -1)
note "سطور تدقيق الاعتماد في قاعدة الإنتاج: ${prodapproved:-?} (المطلوب 6 = 1 + 5 جولات)"
[ "${prodapproved:-0}" = "6" ] || { FAIL=$((FAIL+1)); FAILED_NAMES="$FAILED_NAMES
- عدد سطور تدقيق الاعتماد في الإنتاج مش 6"; }
kill_all; wait_gone || true

say "٧) التحقق قبل كتابة التقرير: شجرة نضيفة و main مطابق للريموت"
# ملفات التشغيل المولّدة (التقرير وسجل التشغيلين) بتتكتب من التشغيل نفسه، فمش «تغييرات كود»:
# بنستثنيها من فحص النضافة، وأي حاجة تانية بتوقف التشغيل زي الأول.
dirty=$(git status --porcelain | grep -vE '^.. docs/review/test-(report\.md|runs\.jsonl)$' || true)
if [ -n "$dirty" ]; then
  note "فيه تغييرات غير مرفوعة — ممنوع نكتب أرقام على كود مش مرفوع:"
  echo "$dirty" | sed 's/^/     /'
  note "اعمل commit و push الأول، وبعدها شغّل السكربت."
  exit 1
fi
local_head=$(git rev-parse HEAD)
remote_head=$(git ls-remote 'https://github.com/morady-eg/GOLDEN-SHINE-SERVER-RUST.git' main 2>/dev/null | awk '{print $1}')
note "HEAD محلي:   $local_head"
note "main ريموت:  ${remote_head:-غير متاح}"
if [ "${SKIP_REMOTE_MATCH:-0}" = "1" ]; then
  # تشغيل قبل الرفع: الفريق اللي بيرفع (وكيل النشر) لسه ما رفعش الـHEAD.
  note "SKIP_REMOTE_MATCH=1: مطابقة الريموت اتخطّت — التقرير ده مش نهائي للتسليم."
elif [ "$local_head" != "$remote_head" ]; then
  note "main على GitHub مش مطابق للـHEAD المحلي — ارفع الأول."
  exit 1
fi

say "الملخص النهائي"
# استرجاع عدادات الشرائح لما التشغيل متقطّع (GS_RUN_STATE): الأرقام دي هي نفس عدادات
# السكربت، اللي اتجمعت من الشرائح — مفيش رقم مكتوب بالنص.
if [ -n "${GS_RUN_STATE:-}" ] && [ -f "$GS_RUN_STATE.counts" ]; then
  PASS=$(awk -F'|' '{s+=$1} END{print s+0}' "$GS_RUN_STATE.counts")
  FAIL=$(awk -F'|' '{s+=$2} END{print s+0}' "$GS_RUN_STATE.counts")
  GROUP_ROWS=$(cat "$GS_RUN_STATE.rows" 2>/dev/null)
  FAILED_NAMES=$(sed '/^[[:space:]]*$/d' "$GS_RUN_STATE.failed" 2>/dev/null | sort -u | tr '\n' ' ')
  users_count=$(awk -F'|' '$1 != "" {print $1; exit}' "$GS_RUN_STATE.vars" 2>/dev/null)
  COUNT=$(awk -F'|' '$2 != "" {print $2; exit}' "$GS_RUN_STATE.vars" 2>/dev/null)
  local_head=$(awk -F'|' '$3 != "" {print $3; exit}' "$GS_RUN_STATE.vars" 2>/dev/null)
  remote_head=$(awk -F'|' '$4 != "" {print $4; exit}' "$GS_RUN_STATE.vars" 2>/dev/null)
  local_head=${local_head:-$(git rev-parse HEAD)}
  remote_head=${remote_head:-غير متاح}
  note "استرجاع عدادات الشرائح: نجح=$PASS فشل=$FAIL"
fi

note "نجح: $PASS"
note "فشل: $FAIL"
[ -n "$FAILED_NAMES" ] && note "الفاشلون:$FAILED_NAMES"

# تقرير تشغيل موثّق في الريبو (بند ٩ من مراجعة ٢٩ ديسمبر)
mkdir -p docs/review
# سجل التشغيلين: صف واحد لكل تشغيل، والأرقام من العدادات نفسها — بيتكتب **قبل** التقرير
# عشان جدول التقرير يقرا التشغيل الحالي كمان، مش اللي قبله بس.
printf '%s|%s|%s\n' "$local_head" "$PASS" "$FAIL" >> docs/review/test-runs.jsonl
{
  echo "# تقرير تشغيل الاختبارات"
  echo
  echo "- **SHA الكود المختبر:** \`$local_head\`"
  echo "- **وقت التشغيل:** $(date -Iseconds)"
  echo "- **النتيجة:** نجح **$PASS** / فشل **$FAIL** — نفس أرقام صف الإجمالي في الجدول تحت."
  echo "- **أمر التشغيل:** \`bash scripts/test-all.sh\`"
  echo "- الشجرة: نضيفة وقت التشغيل."
  echo "- \`main\` على GitHub = \`${remote_head:-غير متاح}\`، والـHEAD المحلي = \`$local_head\`."
  if [ "$local_head" = "$remote_head" ]; then
    echo "- الـHEAD مطابق لـ\`main\` على GitHub."
  else
    echo "- الـHEAD **مش** مطابق لـ\`main\`: التشغيل على فرع، ومطابقة الريموت اتخطّت (\`SKIP_REMOTE_MATCH=${SKIP_REMOTE_MATCH:-0}\`)."
  fi
  echo "- السيرفر: wrangler dev محلي، قاعدة D1 محلية فاضية لكل مرحلة"
  echo
  echo "| المجموعة | نجح | فشل |"
  echo "|---|---|---|"
  printf '%s' "$GROUP_ROWS"
  echo "| **الإجمالي** | **$PASS** | **$FAIL** |"
  echo
  echo "## سجل التشغيلين"
  echo
  echo "كل تشغيل بيتسجل هنا تلقائيًا في \`docs/review/test-runs.jsonl\` (SHA كامل + العدادات)،"
  echo "والجدول ده مولّد من نفس الملف — مفيش رقم مكتوب بالنص."
  echo
  echo "| التشغيل | SHA الكود المختبر (كامل) | نجح | فشل |"
  echo "|---|---|---|---|"
  if [ -f docs/review/test-runs.jsonl ]; then
    awk -F'|' -v sha="$local_head" 'NF >= 3 && $1 == sha' docs/review/test-runs.jsonl \
      | nl -w1 -s'|' | while IFS='|' read -r index row_sha pass fail; do
      echo "| $index | \`$row_sha\` | $pass | $fail |"
    done
  fi
  echo
  echo "فحص إضافي: \`x-fault\` في wasm الإنتاج = $COUNT (المطلوب 0)، وعدد المستخدمين بعد التأسيس المتزامن = ${users_count:-?} (المطلوب 1)."
} > docs/review/test-report.md
note "اتكتب تقرير التشغيل في docs/review/test-report.md وسجل التشغيلين في docs/review/test-runs.jsonl"
[ "$FAIL" = "0" ] && { note "النتيجة: كل الاختبارات ناجحة"; exit 0; }
exit 1

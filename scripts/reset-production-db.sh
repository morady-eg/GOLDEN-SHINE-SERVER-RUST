#!/usr/bin/env bash
# إعادة تهيئة قاعدة الإنتاج من الصفر — خطوة واحدة، ومش بتشتغل غير بأمر صريح.
#
# قرار محمد: قاعدة جديدة نضيفة، والبيانات القديمة مش محتاجة ترحيل.
# الترتيب: نسخة احتياطية → حذف وإنشاء قاعدة جديدة → تحديث wrangler.prod.toml →
# نشر الـWorker → الترحيلات → التأسيس → التحقق.
#
# الاستخدام (من جهاز عنده صلاحية Cloudflare):
#   PROD_DB=gs-payroll-prod OPS_MOBILE=01xxxxxxxxx OPS_PASSWORD='…' \
#   BASE_URL=https://<worker-url> bash scripts/reset-production-db.sh --yes
#
# من غير --yes السكربت بيطبع الخطوات بس ومش بينفّذ أي حاجة.
set -uo pipefail
cd "$(dirname "$0")/.."

PROD_DB="${PROD_DB:-gs-payroll-prod}"
BASE_URL="${BASE_URL:-}"
OPS_MOBILE="${OPS_MOBILE:-}"
OPS_PASSWORD="${OPS_PASSWORD:-}"
BACKUP_DIR="${BACKUP_DIR:-backups}"
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
BACKUP="$BACKUP_DIR/${PROD_DB}-${STAMP}.sql"
DRY_RUN=1
[ "${1:-}" = "--yes" ] && DRY_RUN=0

say() { printf '\n== %s\n' "$*"; }
run() {
  printf '   $ %s\n' "$*"
  [ "$DRY_RUN" = "1" ] && return 0
  "$@" || { printf 'فشل: %s\n' "$*"; exit 1; }
}
need() { [ -n "${!1:-}" ] || { printf 'ناقص: %s\n' "$1"; exit 1; }; }

say "٠) فحص المتطلبات"
need PROD_DB
[ "$DRY_RUN" = "1" ] || { need BASE_URL; need OPS_MOBILE; need OPS_PASSWORD; need BOOTSTRAP_TOKEN; need MIGRATE_TOKEN; }
printf '   القاعدة: %s\n   الـWorker: %s\n   وضع التنفيذ: %s\n' \
  "$PROD_DB" "${BASE_URL:-—}" "$([ "$DRY_RUN" = "1" ] && echo 'عرض بس' || echo 'تنفيذ حقيقي')"

say "١) نسخة احتياطية قبل أي حاجة (لو فشلت، مفيش أي خطوة بعدها)"
run mkdir -p "$BACKUP_DIR"
run npx wrangler d1 export "$PROD_DB" --remote --output "$BACKUP"
printf '   النسخة: %s\n' "$BACKUP"

say "٢) حذف القاعدة القديمة وإنشاء نضيفة"
run npx wrangler d1 delete "$PROD_DB" --skip-confirmation
run npx wrangler d1 create "$PROD_DB"

say "٣) تحديث database_id في wrangler.prod.toml بالقيمة الجديدة"
printf '   (الخطوة يدوية: انسخ database_id من مخرَج الأمر اللي فوق وحطه في wrangler.prod.toml)\n'

say "٤) نشر الـWorker"
run npx wrangler deploy -c wrangler.prod.toml

say "٥) تطبيق الترحيلات من الصفر"
run curl -sS -m 120 -X POST -H "x-migrate-token: ${MIGRATE_TOKEN:-}" \
  -H 'content-type: application/json' -d '{}' "${BASE_URL:-}/v1/admin/migrate"

say "٦) تأسيس أول حساب (مدير التشغيل)"
run curl -sS -m 60 -X POST -H "x-bootstrap-token: ${BOOTSTRAP_TOKEN:-}" \
  -H 'content-type: application/json' \
  -d "{\"mobile\":\"${OPS_MOBILE:-}\",\"password\":\"${OPS_PASSWORD:-}\"}" \
  "${BASE_URL:-}/v1/bootstrap"

say "٧) التحقق"
run curl -sS -m 60 -X POST -H "x-migrate-token: ${MIGRATE_TOKEN:-}" \
  -H 'content-type: application/json' -d '{}' "${BASE_URL:-}/v1/admin/db-check"
run curl -sS -m 60 -X POST -H "x-migrate-token: ${MIGRATE_TOKEN:-}" \
  -H 'content-type: application/json' -d '{}' "${BASE_URL:-}/v1/admin/verify-mobile-index"

say "الخطة لو حصل عطل"
printf '   استرجاع النسخة الاحتياطية: npx wrangler d1 import %s --remote --file %s\n' "$PROD_DB" "$BACKUP"
printf '   (الاستيراد بيعيد الجداول والبيانات زي ما كانت قبل المسح)\n'

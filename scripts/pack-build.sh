#!/usr/bin/env bash
# تغليف build/ للتسليم: بيتأكد إن كل ملف بيستورده الـWorker موجود فعلًا،
# وإن كل ملف snippet مذكور في الـwasm موجود على القرص، وبعدين يعمل tar ويتحقق منه.
#
# الاستخدام: bash scripts/pack-build.sh [اسم الملف]
set -uo pipefail
cd "$(dirname "$0")/.."

OUT="${1:-/downloads/gs-build-$(git rev-parse --short HEAD).tar.gz}"
fail() { printf 'فشل التغليف: %s\n' "$*"; exit 1; }

# ١) ملفات snippet اللي worker-build بيسيبها في .tmp لازم تتنقل لمكانها.
if [ -d build/.tmp/snippets ]; then
  for dir in build/.tmp/snippets/*/; do
    [ -d "$dir" ] || continue
    name=$(basename "$dir")
    mkdir -p "build/snippets/$name"
    cp -f "$dir"* "build/snippets/$name/" 2>/dev/null
  done
  printf '   اتنقلت ملفات من .tmp/snippets إلى snippets\n'
fi

# ٢) كل استيراد نسبي في ملفات JS المولودة لازم يكون موجود.
missing=0
while IFS= read -r rel; do
  path="build/${rel#./}"
  if [ ! -f "$path" ]; then
    printf '   ناقص (استيراد JS): %s\n' "$path"
    missing=$((missing+1))
  fi
done < <(grep -ohE "from '\./[^']+'" build/*.js | sed "s/from '//; s/'$//" | sort -u)

# ٣) كل snippet مذكور جوه الـwasm لازم يكون موجود على القرص.
while IFS= read -r rel; do
  if [ ! -f "build/$rel" ]; then
    printf '   ناقص (مرجع من الـwasm): build/%s\n' "$rel"
    missing=$((missing+1))
  fi
done < <(strings build/index_bg.wasm | grep -oE 'snippets/[A-Za-z0-9_-]+/inline[0-9]+\.js' | sort -u)

# ٤) مفيش مجلد snippet فاضي.
for dir in build/snippets/*/; do
  [ -d "$dir" ] || continue
  if [ -z "$(ls -A "$dir")" ]; then
    printf '   مجلد فاضي: %s\n' "$dir"
    missing=$((missing+1))
  fi
done

[ "$missing" = "0" ] || fail "$missing ملف/مجلد ناقص"

# ٥) مفيش ملفات مؤقتة جوه الـtar.
[ ! -d build/.tmp ] || rm -rf build/.tmp

tar -czf "$OUT" -C . build || fail "tar فشل"

# ٦) تحقق من الـtar نفسه: كل مسار اتأكدنا منه فوق لازم يبقى جواه.
inside=$(tar -tzf "$OUT")
while IFS= read -r rel; do
  case "$inside" in
    *"build/${rel#./}"*) ;;
    *) fail "الملف مش جوه الـtar: build/${rel#./}" ;;
  esac
done < <(grep -ohE "from '\./[^']+'" build/*.js | sed "s/from '//; s/'$//" | sort -u)

printf 'تمام: %s (%s)\n' "$OUT" "$(du -h "$OUT" | cut -f1)"
tar -tzf "$OUT" | sed 's/^/   /'

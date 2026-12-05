#!/usr/bin/env bash
# Static check of the binaries inside webOS IPKs: what the TV's dynamic loader will be
# asked for. Complements webos-smoke-test.sh, whose qemu glibc is much newer than any
# TV's (a symbol only newer glibc has would pass there and fail on the TV).
#
# Fails when a binary:
#   - needs a library outside the list every supported webOS ships (SDL2, GLESv2, glibc parts);
#     nier-tv, the launcher the TV starts, may need glibc parts only: whatever else is missing
#     on a TV, it must start and report it (it loads libnier_webos.so, which needs SDL2/GLESv2)
#   - asks for a glibc symbol version newer than 2.17 (the universal build's floor), or GLIBC_PRIVATE
#   - imports an ARM EABI helper (__aeabi_*): glibc on LG TVs does not export __aeabi_read_tp,
#     which kept 0.2.0-0.2.2 from starting at all (issues #1, #2)
#
# Requires: binutils (readelf), ar, tar.  Usage: tools/webos-check-imports.sh [IPK...]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
READELF="${READELF:-readelf}"
command -v "$READELF" >/dev/null || READELF=arm-linux-gnueabi-readelf

VER="$(tr -d '\r\n' < "$ROOT/VERSION")"
if [ "$#" -eq 0 ]; then
  set -- "$ROOT"/dist/tv.niertv.app_"$VER"_*_arm.ipk
fi

GLIBC_LIBS="libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1 ld-linux.so.3 libgcc_s.so.1"
ALLOWED_LIBS="$GLIBC_LIBS libSDL2-2.0.so.0 libGLESv2.so.2"
MAX_GLIBC="2.17"

fail=0
for ipk in "$@"; do
  ipk="$(realpath "$ipk")"
  name="$(basename "$ipk")"
  dir="$WORK/$name"
  mkdir -p "$dir"
  (cd "$dir" && ar x "$ipk" && tar xzf data.tar.gz)
  app="$dir/usr/palm/applications/tv.niertv.app"

  for bin in nier-tv libnier_webos.so nier-p2p; do
    f="$app/$bin"
    bad=""
    allowed="$ALLOWED_LIBS"
    [ "$bin" = nier-tv ] && allowed="$GLIBC_LIBS"
    if [ ! -x "$f" ]; then
      bad+=" missing-or-not-executable"
    else
      for lib in $("$READELF" -d "$f" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
        case " $allowed " in *" $lib "*) ;; *) bad+=" needs:$lib" ;; esac
      done
      for v in $("$READELF" -V "$f" | grep -oE 'GLIBC_[0-9.]+|GLIBC_PRIVATE' | sort -u); do
        if [ "$v" = GLIBC_PRIVATE ]; then bad+=" $v"; continue; fi
        n="${v#GLIBC_}"
        if [ "$(printf '%s\n%s\n' "$n" "$MAX_GLIBC" | sort -V | tail -1)" != "$MAX_GLIBC" ]; then bad+=" $v"; fi
      done
      for s in $("$READELF" --dyn-syms -W "$f" | awk '$7 == "UND" && $8 ~ /^__aeabi_/ {print $8}' | sort -u); do
        bad+=" imports:${s%%@*}"
      done
    fi
    if [ -z "$bad" ]; then
      echo "PASS imports  $bin  $name"
    else
      echo "FAIL imports  $bin  $name:$bad"; fail=1
    fi
  done
done
exit "$fail"

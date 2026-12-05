#!/usr/bin/env bash
# Boots every webOS IPK in dist/ under qemu-arm against a real ARM glibc, with
# no-op SDL2/GLES2 stand-ins (tools/webos-smoke/). Catches IPKs that the TV's
# dynamic loader would reject (missing symbols, bad ABI) before they ship.
#
# Requires: qemu-user, gcc-arm-linux-gnueabi (Debian/Ubuntu: apt install qemu-user gcc-arm-linux-gnueabi)
# Usage: tools/webos-smoke-test.sh [IPK...]   (default: dist/tv.niertv.app_<VERSION>_*_arm.ipk)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SYSROOT="${ARM_SYSROOT:-/usr/arm-linux-gnueabi}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

VER="$(tr -d '\r\n' < "$ROOT/VERSION")"
if [ "$#" -eq 0 ]; then
  set -- "$ROOT"/dist/tv.niertv.app_"$VER"_*_arm.ipk
fi

arm-linux-gnueabi-gcc -shared -fPIC -O1 -Wl,-soname,libSDL2-2.0.so.0 \
  "$ROOT/tools/webos-smoke/fake_sdl2.c" -o "$WORK/libSDL2-2.0.so.0"
arm-linux-gnueabi-gcc -shared -fPIC -O1 -Wl,-soname,libGLESv2.so.2 \
  "$ROOT/tools/webos-smoke/fake_gles2.c" -o "$WORK/libGLESv2.so.2"

fail=0
for ipk in "$@"; do
  ipk="$(realpath "$ipk")"
  name="$(basename "$ipk")"
  dir="$WORK/$name"
  mkdir -p "$dir/data" "$dir/home"
  (cd "$dir" && ar x "$ipk" && tar xzf data.tar.gz -C data)
  app="$dir/data/usr/palm/applications/tv.niertv.app"

  if out="$(cd "$dir/home" && HOME="$dir/home" TMPDIR="$dir/home" FAKE_BASE="$app/" \
      LD_LIBRARY_PATH="$WORK" timeout 180 qemu-arm -L "$SYSROOT" "$app/nier-tv" 2>&1)" \
      && grep -q "\[smoke\] frame 100" <<<"$out" && grep -q "\[smoke\] SDL_Quit" <<<"$out"; then
    echo "PASS nier-tv  $name"
  else
    echo "FAIL nier-tv  $name"; echo "$out" | tail -20; fail=1
  fi

  # Without SDL2 (as on an old TV that lacks it) the launcher must still start, say why and
  # leave startup.log (upload off: no network use in tests).
  set +e
  nolib_out="$(cd "$dir/home" && HOME="$dir/home" NIERTV_NO_UPLOAD=1 \
      timeout 60 qemu-arm -L "$SYSROOT" "$app/nier-tv" 2>&1)"; rc=$?
  set -e
  saved="$(sed -n 's/^saved to: //p' <<<"$nolib_out" | head -n 1)"
  if [ "$rc" -eq 1 ] && grep -q "libSDL2-2.0.so.0" <<<"$nolib_out" \
      && [ -n "$saved" ] && grep -qs "libSDL2-2.0.so.0" "$saved"; then
    echo "PASS no-SDL2 report  $name"
  else
    echo "FAIL no-SDL2 report  $name (exit $rc)"; echo "$nolib_out" | tail -20; fail=1
  fi

  set +e
  p2p_out="$(timeout 60 qemu-arm -L "$SYSROOT" "$app/nier-p2p" 2>&1)"; rc=$?
  set -e
  if [ "$rc" -eq 2 ] && grep -q "Usage: nier-p2p" <<<"$p2p_out"; then
    echo "PASS nier-p2p $name"
  else
    echo "FAIL nier-p2p $name (exit $rc)"; echo "$p2p_out" | tail -20; fail=1
  fi
done
exit "$fail"

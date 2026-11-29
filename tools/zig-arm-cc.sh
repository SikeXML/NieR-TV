#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ZIG="${ZIG:-zig}"
export ZIG_GLOBAL_CACHE_DIR="${ZIG_GLOBAL_CACHE_DIR:-$HOME/.zigcache}"

ARGS=()
IS_COMPILE=0
SKIP_NEXT=0
for arg in "$@"; do
  if [ "$SKIP_NEXT" -eq 1 ]; then
    SKIP_NEXT=0
    continue
  fi
  case "$arg" in
    --target=*) continue ;;
    -target) SKIP_NEXT=1; continue ;;
    -c|-S|-E) IS_COMPILE=1; ARGS+=("$arg") ;;
    *) ARGS+=("$arg") ;;
  esac
done

EXTRA=()
if [ "$IS_COMPILE" -eq 0 ]; then
  if [ "${WEBOS_SYSROOT:-}" = "stubs" ]; then
    STUB_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/niertv/webos-stubs"
    bash "$ROOT/tools/gen-webos-stubs.sh" "$STUB_DIR"
    EXTRA+=(-L"$STUB_DIR")
  elif [ -n "${WEBOS_SYSROOT:-}" ] && [ -d "$WEBOS_SYSROOT/usr/lib" ]; then
    EXTRA+=(-L"$WEBOS_SYSROOT/usr/lib")
  elif [ -d "/opt/webos-sysroot/usr/lib" ]; then
    EXTRA+=(-L"/opt/webos-sysroot/usr/lib")
  else
    STUB_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/niertv/webos-stubs"
    bash "$ROOT/tools/gen-webos-stubs.sh" "$STUB_DIR"
    EXTRA+=(-L"$STUB_DIR")
  fi
fi

exec "$ZIG" cc \
  -target arm-linux-gnueabi.2.17 \
  -mcpu=cortex_a9 \
  -mfloat-abi=softfp \
  "${EXTRA[@]}" \
  "${ARGS[@]}"

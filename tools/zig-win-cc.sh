#!/usr/bin/env bash
set -euo pipefail
ZIG="${ZIG:-zig}"
export ZIG_GLOBAL_CACHE_DIR="${ZIG_GLOBAL_CACHE_DIR:-$HOME/.zigcache}"

ARGS=()
SKIP_NEXT=0
for arg in "$@"; do
  if [ "$SKIP_NEXT" -eq 1 ]; then
    SKIP_NEXT=0
    continue
  fi
  case "$arg" in
    --target=*) continue ;;
    -target) SKIP_NEXT=1; continue ;;
    -nodefaultlibs|-fno-use-linker-plugin|-Wl,--disable-auto-image-base|-Wl,-Bdynamic|-Wl,-Bstatic|-l:libpthread.a|-lmsvcrt|-lmingwex|-lmingw32|-lgcc)
      continue ;;
    -lgcc_eh)
      ARGS+=("-lunwind") ;;
    -lsynchronization)
      ARGS+=("-lapi-ms-win-core-synch-l1-2-0") ;;
    *) ARGS+=("$arg") ;;
  esac
done

exec "$ZIG" cc -target x86_64-windows-gnu "${ARGS[@]}"

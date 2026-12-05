#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VARIANT="${1:-modern}" # modern (webOS 24-26) | universal (webOS 3+)
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

chmod +x "$ROOT/tools/zig-arm-cc.sh" "$ROOT/tools/zig-arm-ar.sh" "$ROOT/tools/gen-webos-stubs.sh"

export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER="$ROOT/tools/zig-arm-cc.sh"
export CC_armv7_unknown_linux_gnueabi="$ROOT/tools/zig-arm-cc.sh"
export AR_armv7_unknown_linux_gnueabi="$ROOT/tools/zig-arm-ar.sh"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/niertv-build/target}"

FEATURES=""
if [ "$VARIANT" = "universal" ]; then
  FEATURES="--features universal"
elif [ "$VARIANT" != "modern" ]; then
  echo "Usage: $0 [modern|universal]" >&2
  exit 1
fi

cd "$ROOT"
# nier-tv (launcher, needs only glibc) + libnier_webos.so (the app, needs SDL2/GLESv2)
cargo build --release --target armv7-unknown-linux-gnueabi -p nier-webos --lib $FEATURES
cargo build --release --target armv7-unknown-linux-gnueabi -p nier-webos-launcher
cargo build --release --target armv7-unknown-linux-gnueabi -p nier-p2p

OUT_DIR="$CARGO_TARGET_DIR/armv7-unknown-linux-gnueabi/release"
BIN="$OUT_DIR/nier-tv-webos"
LIB="$OUT_DIR/libnier_webos.so"
P2P="$OUT_DIR/nier-p2p"

echo "=== Built $VARIANT binaries ==="
ls -lh "$BIN" "$LIB" "$P2P"
echo "=== GLIBC symbol versions (nier-tv + app library) ==="
readelf --version-info "$BIN" "$LIB" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+(\.[0-9]+)?' | sort -u || true

python3 "$ROOT/packaging/webos/pack.py" "$ROOT" "$BIN" "$VARIANT" "$ROOT/dist"

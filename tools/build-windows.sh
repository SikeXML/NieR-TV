#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

chmod +x "$ROOT/tools/zig-win-cc.sh" "$ROOT/tools/zig-win-ar.sh" "$ROOT/tools/zig-win-dlltool.sh"

# Expose zig dlltool under the standard MinGW name expected by rustc raw-dylib crates.
SHIM_DIR="${TMPDIR:-/tmp}/niertv-win-shims"
mkdir -p "$SHIM_DIR"
ln -sf "$ROOT/tools/zig-win-dlltool.sh" "$SHIM_DIR/x86_64-w64-mingw32-dlltool"
ln -sf "$ROOT/tools/zig-win-ar.sh" "$SHIM_DIR/x86_64-w64-mingw32-ar"
export PATH="$SHIM_DIR:$PATH"

export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$ROOT/tools/zig-win-cc.sh"
export CC_x86_64_pc_windows_gnu="$ROOT/tools/zig-win-cc.sh"
export AR_x86_64_pc_windows_gnu="$ROOT/tools/zig-win-ar.sh"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/niertv-build/target}"

cd "$ROOT"
cargo build --release --target x86_64-pc-windows-gnu -p nier-windows --bin nier-tv
cargo build --release --target x86_64-pc-windows-gnu -p nier-p2p --bin nier-p2p

OUT_DIR="$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/release"
APP_EXE="$OUT_DIR/nier-tv.exe"
P2P_EXE="$OUT_DIR/nier-p2p.exe"

echo "=== Built Windows x64 binaries ==="
ls -lh "$APP_EXE" "$P2P_EXE"

python3 "$ROOT/packaging/windows/pack.py" "$ROOT" "$APP_EXE" "$P2P_EXE" "$ROOT/dist"

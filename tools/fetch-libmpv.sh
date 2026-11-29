#!/usr/bin/env bash
set -euo pipefail
CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/niertv"
OUT_DLL="$CACHE_DIR/libmpv-2.dll"
mkdir -p "$CACHE_DIR"

if [ -f "$OUT_DLL" ]; then
  echo "Cached libmpv-2.dll ready: $OUT_DLL"
  exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

ASSET_URL="$(python3 - <<'PY'
import json, urllib.request
req = urllib.request.Request(
    "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest",
    headers={"User-Agent": "nier-tv-builder"},
)
data = json.loads(urllib.request.urlopen(req, timeout=20).read().decode("utf-8"))
for a in data.get("assets", []):
    name = a.get("name", "")
    if name.startswith("mpv-dev-x86_64-") and "-v3-" not in name and name.endswith(".7z"):
        print(a["browser_download_url"])
        break
PY
)"

if [ -z "$ASSET_URL" ]; then
  echo "Failed to resolve latest mpv-dev-x86_64 release from GitHub" >&2
  exit 1
fi

echo "Downloading $ASSET_URL ..."
curl -fsSL "$ASSET_URL" -o "$TMP_DIR/mpv-dev.7z"

if command -v 7z >/dev/null 2>&1; then
  7z x -y "-o$TMP_DIR/out" "$TMP_DIR/mpv-dev.7z" libmpv-2.dll >/dev/null
elif command -v bsdtar >/dev/null 2>&1; then
  mkdir -p "$TMP_DIR/out"
  bsdtar -xf "$TMP_DIR/mpv-dev.7z" -C "$TMP_DIR/out" libmpv-2.dll
elif [ -x /mnt/c/Windows/System32/tar.exe ]; then
  WIN_TMP="$(wslpath -w "$TMP_DIR")"
  mkdir -p "$TMP_DIR/out"
  /mnt/c/Windows/System32/tar.exe -xf "$WIN_TMP\\mpv-dev.7z" -C "$WIN_TMP\\out" libmpv-2.dll
else
  echo "Need 7z or bsdtar to extract mpv-dev.7z" >&2
  exit 1
fi

cp "$TMP_DIR/out/libmpv-2.dll" "$OUT_DLL"
ls -lh "$OUT_DLL"

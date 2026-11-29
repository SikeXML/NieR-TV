#!/usr/bin/env bash
set -euo pipefail
ZIG="${ZIG:-zig}"
exec "$ZIG" dlltool "$@"

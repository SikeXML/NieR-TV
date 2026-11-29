#!/usr/bin/env bash
# Generates minimal ARMv7 ELF link stubs for webOS libSDL2 and libGLESv2 with exact TV SONAMEs
# so CI and contributors can cross-compile LG webOS IPKs with just Zig (no Buildroot SDK needed).
set -euo pipefail

ZIG="${ZIG:-zig}"
OUT_DIR="${1:-${XDG_CACHE_HOME:-$HOME/.cache}/niertv/webos-stubs}"
mkdir -p "$OUT_DIR"

if [ -f "$OUT_DIR/libSDL2.so" ] && [ -f "$OUT_DIR/libGLESv2.so" ]; then
  exit 0
fi

TMP_C="$(mktemp -d)"
trap 'rm -rf "$TMP_C"' EXIT

cat > "$TMP_C/sdl2_stub.c" <<'EOF'
#define STUB(fn) void fn(void) {}
STUB(SDL_Init) STUB(SDL_Quit) STUB(SDL_SetHint) STUB(SDL_GL_SetAttribute)
STUB(SDL_CreateWindow) STUB(SDL_DestroyWindow) STUB(SDL_GL_CreateContext)
STUB(SDL_GL_DeleteContext) STUB(SDL_GL_SetSwapInterval) STUB(SDL_GL_SwapWindow)
STUB(SDL_GL_GetDrawableSize) STUB(SDL_PollEvent) STUB(SDL_GetBasePath)
STUB(SDL_free) STUB(SDL_GetTicks) STUB(SDL_Delay) STUB(SDL_GetError)
EOF

cat > "$TMP_C/gles2_stub.c" <<'EOF'
#define STUB(fn) void fn(void) {}
STUB(glViewport) STUB(glClearColor) STUB(glClear) STUB(glEnable) STUB(glDisable)
STUB(glBlendFunc) STUB(glScissor) STUB(glCreateShader) STUB(glShaderSource)
STUB(glCompileShader) STUB(glGetShaderiv) STUB(glGetShaderInfoLog)
STUB(glCreateProgram) STUB(glAttachShader) STUB(glBindAttribLocation)
STUB(glLinkProgram) STUB(glGetProgramiv) STUB(glGetProgramInfoLog)
STUB(glUseProgram) STUB(glDeleteShader) STUB(glDeleteProgram)
STUB(glGetUniformLocation) STUB(glUniform1i) STUB(glUniform2f)
STUB(glGenTextures) STUB(glDeleteTextures) STUB(glBindTexture)
STUB(glTexParameteri) STUB(glTexImage2D) STUB(glTexSubImage2D)
STUB(glPixelStorei) STUB(glActiveTexture) STUB(glEnableVertexAttribArray)
STUB(glVertexAttribPointer) STUB(glDrawArrays) STUB(glBindFramebuffer)
EOF

"$ZIG" cc -target arm-linux-gnueabi.2.17 -mcpu=cortex_a9 -mfloat-abi=softfp \
  -shared -Wl,-soname,libSDL2-2.0.so.0 "$TMP_C/sdl2_stub.c" -o "$OUT_DIR/libSDL2.so"
"$ZIG" cc -target arm-linux-gnueabi.2.17 -mcpu=cortex_a9 -mfloat-abi=softfp \
  -shared -Wl,-soname,libGLESv2.so.2 "$TMP_C/gles2_stub.c" -o "$OUT_DIR/libGLESv2.so"

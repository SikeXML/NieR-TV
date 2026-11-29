#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
NDK_DIR="${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -n 1)}"
if [ -z "$NDK_DIR" ] || [ ! -d "$NDK_DIR" ]; then
  echo "Android NDK not found. Run tools/setup-android-sdk.sh first." >&2
  exit 1
fi
TOOLCHAIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/niertv-build/target}"

# Cross-compile libniertv.so for arm64-v8a (API 24+) and armeabi-v7a (API 24+)
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/aarch64-linux-android24-clang"
export CC_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android24-clang"
export AR_aarch64_linux_android="$TOOLCHAIN/llvm-ar"

export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$TOOLCHAIN/armv7a-linux-androideabi24-clang"
export CC_armv7_linux_androideabi="$TOOLCHAIN/armv7a-linux-androideabi24-clang"
export AR_armv7_linux_androideabi="$TOOLCHAIN/llvm-ar"

cd "$ROOT"
echo "=== Building libniertv.so (arm64-v8a) ==="
cargo build --release --target aarch64-linux-android -p nier-android
echo "=== Building libniertv.so (armeabi-v7a) ==="
cargo build --release --target armv7-linux-androideabi -p nier-android

JNILIBS="$ROOT/android/app/src/main/jniLibs"
mkdir -p "$JNILIBS/arm64-v8a" "$JNILIBS/armeabi-v7a"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/release/libniertv.so" "$JNILIBS/arm64-v8a/libniertv.so"
cp "$CARGO_TARGET_DIR/armv7-linux-androideabi/release/libniertv.so" "$JNILIBS/armeabi-v7a/libniertv.so"
ls -lh "$JNILIBS/arm64-v8a/libniertv.so" "$JNILIBS/armeabi-v7a/libniertv.so"

# Ensure Gradle 8.11 is cached locally
GRADLE_VER="8.11.1"
GRADLE_HOME="${XDG_CACHE_HOME:-$HOME/.cache}/niertv/gradle-$GRADLE_VER"
if [ ! -x "$GRADLE_HOME/bin/gradle" ]; then
  mkdir -p "$(dirname "$GRADLE_HOME")"
  TMP_G="$(mktemp /tmp/gradle-XXXX.zip)"
  curl -fsSL "https://services.gradle.org/distributions/gradle-${GRADLE_VER}-bin.zip" -o "$TMP_G"
  unzip -q "$TMP_G" -d "$(dirname "$GRADLE_HOME")"
  rm -f "$TMP_G"
fi

# Ensure a valid signing keystore exists and export it explicitly so AGP never depends on XDG_CONFIG_HOME
if [ -z "${NIERTV_KEYSTORE:-}" ]; then
  KS_PATH="$HOME/.android/debug.keystore"
  if [ ! -f "$KS_PATH" ]; then
    mkdir -p "$HOME/.android"
    keytool -genkeypair -v \
      -keystore "$KS_PATH" \
      -storepass android -alias androiddebugkey -keypass android \
      -keyalg RSA -keysize 2048 -validity 10000 \
      -dname "CN=NierTV,O=NierTV,C=US" >/dev/null 2>&1
  fi
  export NIERTV_KEYSTORE="$KS_PATH"
  export NIERTV_KEYSTORE_PASS="android"
  export NIERTV_KEY_ALIAS="androiddebugkey"
  export NIERTV_KEY_PASS="android"
fi

# Build inside a Linux ext4 staging copy of android/ if project sits on /mnt/c to maximize Gradle speed
BUILD_ANDROID="${XDG_CACHE_HOME:-$HOME/.cache}/niertv-build/android-proj"
rm -rf "$BUILD_ANDROID"
mkdir -p "$BUILD_ANDROID"
cp -a "$ROOT/android" "$BUILD_ANDROID/android"
cp -a "$ROOT/VERSION" "$BUILD_ANDROID/VERSION"
mkdir -p "$BUILD_ANDROID/assets"
cp -a "$ROOT/assets/fonts" "$BUILD_ANDROID/assets/fonts"

cd "$BUILD_ANDROID/android"
"$GRADLE_HOME/bin/gradle" --no-daemon assembleRelease

VER="$(tr -d '\r\n' < "$ROOT/VERSION")"
APK_SRC="$BUILD_ANDROID/android/app/build/outputs/apk/release/app-release.apk"
if [ ! -f "$APK_SRC" ]; then
  APK_SRC="$BUILD_ANDROID/android/app/build/outputs/apk/release/app-release-unsigned.apk"
fi
mkdir -p "$ROOT/dist"
APK_OUT="$ROOT/dist/NierTV_${VER}_android_universal.apk"
cp "$APK_SRC" "$APK_OUT"
sha256sum "$APK_OUT" | awk '{print $1}' > "${APK_OUT}.sha256"
echo "=== Packaged universal Android APK ==="
ls -lh "$APK_OUT"

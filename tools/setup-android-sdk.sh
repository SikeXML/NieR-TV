#!/usr/bin/env bash
set -euo pipefail

ANDROID_SDK="${ANDROID_HOME:-$HOME/android-sdk}"
NDK_VER="${ANDROID_NDK_VERSION:-27.2.12479018}"

if ! command -v java >/dev/null 2>&1 || ! command -v unzip >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq openjdk-17-jdk-headless unzip
fi

mkdir -p "$ANDROID_SDK/cmdline-tools"
if [ ! -x "$ANDROID_SDK/cmdline-tools/latest/bin/sdkmanager" ]; then
  TMP_ZIP="$(mktemp /tmp/cmdline-tools-XXXX.zip)"
  trap 'rm -f "$TMP_ZIP"' EXIT
  curl -fsSL "https://dl.google.com/android/repository/commandlinetools-linux-11076708_latest.zip" -o "$TMP_ZIP" \
    || curl -fsSL "https://dl.google.com/android/repository/commandlinetools-linux-15859902_latest.zip" -o "$TMP_ZIP"
  rm -rf "$ANDROID_SDK/cmdline-tools/latest" "$ANDROID_SDK/cmdline-tools/cmdline-tools"
  unzip -q "$TMP_ZIP" -d "$ANDROID_SDK/cmdline-tools"
  mv "$ANDROID_SDK/cmdline-tools/cmdline-tools" "$ANDROID_SDK/cmdline-tools/latest"
fi

export ANDROID_HOME="$ANDROID_SDK"
export ANDROID_SDK_ROOT="$ANDROID_SDK"
SDKM="$ANDROID_SDK/cmdline-tools/latest/bin/sdkmanager"

yes | "$SDKM" --sdk_root="$ANDROID_SDK" --licenses >/dev/null || true
"$SDKM" --sdk_root="$ANDROID_SDK" \
  "platform-tools" \
  "platforms;android-35" \
  "build-tools;35.0.0" \
  "ndk;$NDK_VER"

echo "=== Android SDK & NDK ready at $ANDROID_SDK ==="
ls -la "$ANDROID_SDK/ndk/$NDK_VER/toolchains/llvm/prebuilt/linux-x86_64/bin" | head -n 10

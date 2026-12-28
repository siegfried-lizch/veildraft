#!/usr/bin/env bash
# Rust archives for iOS (link OrtGetApiBase from the embedded ORT framework)
# and the JNI host's shared library for Android (bundle libonnxruntime.so).
set -euo pipefail
cd "$(dirname "$0")/.."
target=${1:?pass a Rust mobile target triple}
case "$target" in
    aarch64-apple-ios|aarch64-apple-ios-sim)
        export IPHONEOS_DEPLOYMENT_TARGET=${IPHONEOS_DEPLOYMENT_TARGET:-13.0}
        kind=staticlib
        ;;
    aarch64-linux-android)
        ndk=${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}
        case "$(uname -s)" in
            Darwin) host=darwin-x86_64 ;;
            Linux) host=linux-x86_64 ;;
            *) echo "unsupported NDK host" >&2; exit 1 ;;
        esac
        bin="$ndk/toolchains/llvm/prebuilt/$host/bin"
        export CC_aarch64_linux_android="$bin/aarch64-linux-android${ANDROID_API:-26}-clang"
        export AR_aarch64_linux_android="$bin/llvm-ar"
        export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
        kind=cdylib
        ;;
    *) echo "unsupported target: $target" >&2; exit 1 ;;
esac
CARGO_ENCODED_RUSTFLAGS=$(python3 scripts/release_paths.py rustflags)
export CARGO_ENCODED_RUSTFLAGS
cargo rustc --offline --locked --release -p veildraft-mobile --target "$target" --crate-type "$kind"

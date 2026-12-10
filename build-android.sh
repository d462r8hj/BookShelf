#!/usr/bin/env bash
# Builds the Rust core for Android and generates its Kotlin bindings.
# Needs: rustup targets aarch64-linux-android armv7-linux-androideabi x86_64-linux-android,
# cargo-ndk (cargo install cargo-ndk) and ANDROID_NDK_HOME.
# Then: cd android && gradle assembleDebug
set -euo pipefail
cd "$(dirname "$0")"

JNI=android/app/src/main/jniLibs
KOTLIN=android/app/src/main/java
PROFILE=${PROFILE:-release}

cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o "$JNI" build -p bookshelf-core --profile "$PROFILE"

# Bindings come from an unstripped host build, which carries UniFFI's metadata.
cargo build -p bookshelf-core
case "$(uname)" in
  Darwin) HOST_LIB=target/debug/libbookshelf_core.dylib ;;
  *) HOST_LIB=target/debug/libbookshelf_core.so ;;
esac
rm -rf "$KOTLIN/uniffi"
cargo run -p uniffi-bindgen --bin uniffi-bindgen -- \
  generate --library "$HOST_LIB" --language kotlin --out-dir "$KOTLIN" --no-format

echo "Native libraries in $JNI, bindings in $KOTLIN/uniffi"

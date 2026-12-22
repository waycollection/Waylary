#!/usr/bin/env bash
# Builds Waylary for Android; with "install", puts it on the phone that's plugged in and starts it.
set -euo pipefail
cd "$(dirname "$0")"; root=$PWD
sdk=${ANDROID_HOME:-$HOME/Android/Sdk}; tools=$sdk/build-tools/unpack-35.0.0/android-15; jar=$sdk/platforms/unpack-android-35/android-35/android.jar
ndk=$sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/bin; out=$root/target/apk; waykit=$root/../waykit-phone/android/java
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$ndk/aarch64-linux-android30-clang CC_aarch64_linux_android=$ndk/aarch64-linux-android30-clang CXX_aarch64_linux_android=$ndk/aarch64-linux-android30-clang++ AR_aarch64_linux_android=$ndk/llvm-ar
export CARGO_TARGET_DIR=$root/target
nice -n 19 cargo build --release --target aarch64-linux-android -j "${JOBS:-6}"
mkdir -p "$out/lib/arm64-v8a" "$out/classes"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/release/libwaylary.so" "$out/lib/arm64-v8a/"
[ -f "$out/debug.keystore" ] || keytool -genkeypair -keystore "$out/debug.keystore" -storepass android -keypass android -alias debug -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Waylary test" 2>/dev/null
"$tools/aapt2" compile --dir android/res -o "$out/res.zip"
"$tools/aapt2" link -o "$out/base.apk" --manifest android/AndroidManifest.xml -I "$jar" "$out/res.zip"
javac --release 17 -Xlint:-options -classpath "$jar" -d "$out/classes" $(find android/java "$waykit" -name '*.java')
"$tools/d8" --min-api 30 --lib "$jar" --output "$out" $(find "$out/classes" -name '*.class')
(cd "$out" && zip -q -0 base.apk lib/arm64-v8a/libwaylary.so && zip -q base.apk classes.dex)
"$tools/zipalign" -f -P 16 4 "$out/base.apk" "$out/waylary.apk"
"$tools/apksigner" sign --ks "$out/debug.keystore" --ks-pass pass:android "$out/waylary.apk"
ls -la "$out/waylary.apk" | awk '{print $5/1e6 " MB"}'
if [ "${1:-}" = install ]; then
    adb install -r "$out/waylary.apk"
    adb shell am start -n io.github.waycollection.waylary/.Main
fi

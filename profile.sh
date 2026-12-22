#!/usr/bin/env bash
# Where the time goes while the library is flicked through. Build with names first:
# CARGO_PROFILE_RELEASE_STRIP=none ./run.sh install
cd "$(dirname "$0")"; N=$HOME/Android/Sdk/ndk/28.2.13676358/simpleperf/bin; R=$N/linux/x86_64/simpleperf; A=io.github.waycollection.waylary
adb push $N/android/arm64/simpleperf /data/local/tmp/ >/dev/null 2>&1; adb shell chmod +x /data/local/tmp/simpleperf
(for i in 1 2 3 4 5 6; do adb shell input swipe 540 1900 540 700 90; sleep 0.7; done) &
adb shell rm -f /data/local/tmp/perf.data; adb shell "cd /data/local/tmp && ./simpleperf record --app $A -g --duration 4 -f 1500 -o perf.data" 2>&1 | grep -iE "error|fail|samples" ; wait
rm -f target/perf.data; adb pull /data/local/tmp/perf.data target/perf.data >/dev/null 2>&1; adb shell rm -f /data/local/tmp/perf.data
sed "s#^so=.*#so='target/aarch64-linux-android/release/libwaylary.so'#; s#libwaykit_phone#libwaylary#g; s#'waykit_phone'#'libwaylary'#" ../waykit-phone/names.py > target/names.py
$R report -i target/perf.data --sort comm 2>/dev/null | grep -E "^[0-9]" | head -6
echo "== the drawing thread's own"; $R report -i target/perf.data --comms android_main --sort symbol 2>/dev/null | grep -E "^[0-9]" | python3 target/names.py self 12
echo "== with what they call"; $R report -i target/perf.data --comms android_main --children --sort symbol 2>/dev/null | grep -E "^[0-9]" | python3 target/names.py all 90 | grep -vE "core::|std::|__pthread|start_thread|android_main|rust_|jni::|<gpui::element" | head -30

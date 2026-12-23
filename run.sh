#!/usr/bin/env bash
# Builds Waylary for Android; with "install", puts it on the phone that's plugged in and starts it.
# waykit has to be beside this folder. What else it needs is in waykit/android/apk.sh.
cd "$(dirname "$0")" && exec ../waykit/android/apk.sh waylary io.github.waycollection.waylary "$@"

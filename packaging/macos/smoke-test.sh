#!/usr/bin/env bash
# Installs Chat App from its disk image, opens it and takes a screenshot.
# Usage: smoke-test.sh <disk image> <screenshot file>
set -euo pipefail

image="$1"
shot="$2"
mount="$(mktemp -d)"
hdiutil attach "$image" -nobrowse -readonly -mountpoint "$mount"
rm -rf "/Applications/Chat App.app"
cp -R "$mount/Chat App.app" /Applications/
hdiutil detach "$mount"

log="$(mktemp)"
"/Applications/Chat App.app/Contents/MacOS/chat-app" > "$log" 2>&1 &
app=$!
sleep 20
screencapture -x "$shot" || echo "No screenshot"
cat "$log"
if ! kill -0 "$app" 2>/dev/null; then
    echo "Chat App closed by itself" >&2
    exit 1
fi
echo "Chat App is running."
kill "$app"

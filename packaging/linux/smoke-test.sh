#!/usr/bin/env bash
# Opens an installed Chat App on a virtual screen and takes a screenshot.
# Usage: smoke-test.sh <screenshot file> <command that starts the app...>
set -euo pipefail

shot="$1"
shift
Xvfb :99 -screen 0 1280x800x24 &
screen=$!
export DISPLAY=:99 GDK_BACKEND=x11
sleep 2
log="$(mktemp)"
dbus-run-session -- "$@" > "$log" 2>&1 &
app=$!
sleep 20
import -window root "$shot" || echo "No screenshot"
cat "$log"
if ! kill -0 "$app" 2>/dev/null; then
    echo "Chat App closed by itself" >&2
    exit 1
fi
echo "Chat App is running."
kill "$app" "$screen" || true

#!/usr/bin/env bash
# Builds Chat App and installs it for the current user (in ~/.local by default),
# with its menu entry and icon. Run with --uninstall to remove it again.
set -euo pipefail

APP_ID=io.github.bobvasic.ChatApp
PREFIX="${PREFIX:-$HOME/.local}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

BIN="$PREFIX/bin/chat-app"
DESKTOP="$PREFIX/share/applications/$APP_ID.desktop"
ICON="$PREFIX/share/icons/hicolor/scalable/apps/$APP_ID.svg"
SYMBOLIC="$PREFIX/share/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg"

refresh_caches() {
  command -v update-desktop-database >/dev/null && update-desktop-database -q "$PREFIX/share/applications" || true
  command -v gtk4-update-icon-cache >/dev/null && gtk4-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" 2>/dev/null || true
}

if [[ "${1:-}" == "--uninstall" ]]; then
  rm -f "$BIN" "$DESKTOP" "$ICON" "$SYMBOLIC"
  refresh_caches
  echo "Chat App was removed from $PREFIX."
  exit 0
fi

cd "$ROOT"
cargo build --release --locked
install -Dm755 target/release/chat-app "$BIN"
install -Dm644 "data/icons/hicolor/scalable/apps/$APP_ID.svg" "$ICON"
install -Dm644 "data/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg" "$SYMBOLIC"
# The menu entry points at the installed binary, so it works even when
# ~/.local/bin is not on the desktop session's PATH.
install -d "$(dirname "$DESKTOP")"
sed "s|^Exec=chat-app$|Exec=$BIN|" "data/$APP_ID.desktop" > "$DESKTOP"
chmod 644 "$DESKTOP"
refresh_caches
echo "Chat App is installed. Start it from your applications menu or run: $BIN"

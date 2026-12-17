#!/usr/bin/env bash
# Installs the system libraries needed to build Chat App. Needs sudo.
set -euo pipefail

if command -v apt-get >/dev/null; then
  sudo apt-get update
  sudo apt-get install -y build-essential pkg-config libgtk-4-dev libadwaita-1-dev
elif command -v dnf >/dev/null; then
  sudo dnf install -y gcc pkgconf-pkg-config gtk4-devel libadwaita-devel
elif command -v pacman >/dev/null; then
  sudo pacman -S --needed --noconfirm base-devel gtk4 libadwaita
elif command -v zypper >/dev/null; then
  sudo zypper install -y gcc pkg-config gtk4-devel libadwaita-devel
else
  echo "Unknown package manager. Install the development files for GTK 4.14+ and libadwaita 1.5+." >&2
  exit 1
fi

if ! command -v cargo >/dev/null; then
  echo "Also install the Rust toolchain from https://rustup.rs" >&2
fi

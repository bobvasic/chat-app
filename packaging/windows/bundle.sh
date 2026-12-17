#!/usr/bin/env bash
# Gathers Chat App with every library and data file it needs into
# dist/windows, ready for the installer. Runs in an MSYS2 UCRT64 shell after
# `cargo build --release`.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
prefix="${MINGW_PREFIX:?run this in an MSYS2 UCRT64 shell}"
dist="$root/dist/windows"
loaders="lib/gdk-pixbuf-2.0/2.10.0"

rm -rf "$dist"
mkdir -p "$dist/bin" "$dist/$loaders/loaders" "$dist/share/glib-2.0/schemas" "$dist/share/icons"

# Copies the libraries a program or library needs from the MSYS2 prefix,
# and the ones those need in turn.
copy_libraries() {
    ntldd -R "$1" | tr -d '\r' \
        | sed -n 's/^[[:space:]]*[^[:space:]]* => \(.*\) (0x[0-9a-fA-F]*)$/\1/p' \
        | while IFS= read -r path; do
            unix="$(cygpath -u "$path")"
            case "${unix,,}" in
                "${prefix,,}/bin/"*) cp -n "$unix" "$dist/bin/" ;;
            esac
        done
}

cp "$root/target/release/chat-app.exe" "$dist/bin/"
copy_libraries "$dist/bin/chat-app.exe"
# GLib starts other programs through these helpers.
cp "$prefix"/bin/gspawn-win64-helper*.exe "$dist/bin/"

# The SVG image loader, for icons, and its entry in the loader list. The
# list names it relative to the install folder, so it works wherever the
# app is installed.
svg_loader="$(ls "$prefix/$loaders/loaders/"*svg*.dll | head -n 1)"
cp "$svg_loader" "$dist/$loaders/loaders/"
copy_libraries "$svg_loader"
awk -v RS= -v ORS='\n\n' -v name="$(basename "$svg_loader")" 'index($0, name)' \
    "$prefix/$loaders/loaders.cache" \
    | sed '1s#^"[^"]*\(lib[\\/]\{1,2\}gdk-pixbuf-2\.0\)#"\1#' > "$dist/$loaders/loaders.cache"
grep -q "$(basename "$svg_loader")" "$dist/$loaders/loaders.cache"

# Settings schemas GTK reads, and the icon themes.
cp "$prefix"/share/glib-2.0/schemas/org.gtk.gtk4.*.gschema.xml "$dist/share/glib-2.0/schemas/"
glib-compile-schemas "$dist/share/glib-2.0/schemas"
cp -r "$prefix/share/icons/Adwaita" "$dist/share/icons/"
if [ -d "$prefix/share/icons/hicolor" ]; then
    cp -r "$prefix/share/icons/hicolor" "$dist/share/icons/"
fi
rm -rf "$dist/share/icons/Adwaita/cursors"
gtk4-update-icon-cache -q -t -f "$dist/share/icons/Adwaita"

echo "Gathered $(find "$dist" -type f | wc -l) files, $(du -sh "$dist" | cut -f1)"
cat "$dist/$loaders/loaders.cache"

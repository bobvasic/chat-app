#!/usr/bin/env bash
# Builds "Chat App.app" with the libraries and files GTK needs inside it,
# and a disk image to install it from. Runs on a Mac with Homebrew after
# `cargo build --release`. Usage: bundle.sh <disk image file name>
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
image="${1:?name of the disk image to make}"
brew="$(brew --prefix)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)"
# Libraries from this Mac's packages need at least its macOS version.
minimum="$(sw_vers -productVersion | cut -d. -f1).0"
dist="$root/dist/macos"
app="$dist/Chat App.app"
contents="$app/Contents"
frameworks="$contents/Frameworks"
resources="$contents/Resources"
loaders="$resources/lib/gdk-pixbuf-2.0/2.10.0"

rm -rf "$dist"
mkdir -p "$contents/MacOS" "$frameworks" "$loaders/loaders" \
    "$resources/share/glib-2.0/schemas" "$resources/share/icons"

cp "$root/target/release/chat-app" "$contents/MacOS/chat-app"
sed -e "s/@VERSION@/$version/g" -e "s/@MINIMUM@/$minimum/g" \
    "$root/packaging/macos/Info.plist" > "$contents/Info.plist"
cp "$root/data/icons/macos/ChatApp.icns" "$resources/"

# Copies the libraries a file needs into the bundle and points it at them.
bundle_libraries() {
    dylibbundler --overwrite-files --bundle-deps --create-dir \
        --fix-file "$1" --dest-dir "$frameworks" \
        --install-path @executable_path/../Frameworks/ \
        --search-path "$brew/lib" < /dev/null
}
bundle_libraries "$contents/MacOS/chat-app"

# The SVG image loader, for icons. Its entry in the loader list gets the
# bundle's folder filled in when the app starts (see src/main.rs).
svg_loader="$(find "$brew/lib/gdk-pixbuf-2.0" -name '*svg*.so' | head -n 1)"
if [ -z "$svg_loader" ]; then
    echo "No SVG image loader found" >&2
    exit 1
fi
cp "$svg_loader" "$loaders/loaders/"
bundle_libraries "$loaders/loaders/$(basename "$svg_loader")"
gdk-pixbuf-query-loaders "$svg_loader" \
    | sed "s#$(dirname "$svg_loader")#@LOADERS_DIR@#g" > "$loaders/loaders.cache.in"
grep -q "@LOADERS_DIR@/$(basename "$svg_loader")" "$loaders/loaders.cache.in"

# Settings schemas GTK reads, and the icon themes.
cp "$brew"/share/glib-2.0/schemas/org.gtk.gtk4.*.gschema.xml "$resources/share/glib-2.0/schemas/"
glib-compile-schemas "$resources/share/glib-2.0/schemas"
cp -RL "$brew/share/icons/Adwaita" "$resources/share/icons/"
if [ -d "$brew/share/icons/hicolor" ]; then
    cp -RL "$brew/share/icons/hicolor" "$resources/share/icons/"
fi
rm -rf "$resources/share/icons/Adwaita/cursors"
gtk4-update-icon-cache -q -t -f "$resources/share/icons/Adwaita"

# Changed files need fresh signatures to run on Apple chips: libraries
# first, then the app itself.
find "$app" -type f \( -name '*.dylib' -o -name '*.so' \) -exec codesign --force --sign - {} \;
codesign --force --sign - "$contents/MacOS/chat-app"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

# The disk image: the app beside a shortcut to Applications to drag it onto.
stage="$(mktemp -d)"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -volname "Chat App" -srcfolder "$stage" -ov -format UDZO "$root/dist/$image"
echo "Made $image: $(du -sh "$root/dist/$image" | cut -f1), app $(du -sh "$app" | cut -f1), minimum macOS $minimum"

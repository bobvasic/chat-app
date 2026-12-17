#!/usr/bin/env python3
"""Makes the Windows (.ico) and Mac (.icns) app icons from the SVG icon.

Needs the GdkPixbuf introspection data with its SVG loader, and Pillow.
Run it again whenever data/icons/hicolor/scalable/apps/*.svg changes.
"""
import io
import pathlib

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf  # noqa: E402
from PIL import Image  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
SVG = ROOT / "data/icons/hicolor/scalable/apps/io.github.bobvasic.ChatApp.svg"


def render(size: int) -> Image.Image:
    pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_size(str(SVG), size, size)
    ok, png = pixbuf.save_to_bufferv("png", [], [])
    assert ok
    return Image.open(io.BytesIO(png)).convert("RGBA")


ico_sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
render(256).save(
    ROOT / "data/icons/windows/io.github.bobvasic.ChatApp.ico",
    sizes=[(s, s) for s in ico_sizes],
    append_images=[render(s) for s in ico_sizes],
)
render(1024).save(ROOT / "data/icons/macos/ChatApp.icns")
print("icons written")

#!/bin/sh
# Regenerates the PNG icons from the SVG sources (needs Inkscape).
# Tray icons are 64x64: sharp enough for a 192 dpi panel, scaled down on 96 dpi.
set -eu
cd "$(dirname "$0")"
for name in ok running warning error paused; do
  inkscape "svg/$name.svg" --export-type=png --export-filename="tray-$name.png" -w 64 -h 64 >/dev/null 2>&1
done
inkscape svg/app.svg --export-type=png --export-filename=icon.png -w 512 -h 512 >/dev/null 2>&1

#!/bin/sh
# Makes AppIcon.icns from icon.svg. Only needed after changing the drawing.
# Chrome draws it, as nothing that comes with macOS draws an SVG's shadows.

set -eu
cd "$(dirname "$0")"

chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
[ -x "$chrome" ] || { echo "icon: Google Chrome is needed to draw icon.svg" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
{ echo '<style>html,body{margin:0;background:transparent}svg{display:block}</style>'; cat icon.svg; } > "$work/icon.html"
"$chrome" --headless=new --disable-gpu --hide-scrollbars --default-background-color=00000000 \
    --user-data-dir="$work/profile" --window-size=1024,1024 --screenshot="$work/1024.png" "file://$work/icon.html" 2> /dev/null

mkdir "$work/AppIcon.iconset"
for size in 16 32 128 256 512; do
    sips -z $size $size "$work/1024.png" --out "$work/AppIcon.iconset/icon_${size}x${size}.png" > /dev/null
    sips -z $((size * 2)) $((size * 2)) "$work/1024.png" --out "$work/AppIcon.iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil --convert icns --output AppIcon.icns "$work/AppIcon.iconset"
echo "icon: AppIcon.icns"

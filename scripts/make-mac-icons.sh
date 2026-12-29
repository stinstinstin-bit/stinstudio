#!/bin/sh
# Mac-only brand assets, derived from the single vector master. No dependencies or installed app edits.
set -eu
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
ICONS="$ROOT/app/icons"
WORK="$ROOT/target/stin-brand-assets"
SET="$WORK/StinStudio.iconset"
mkdir -p "$SET"
sips -s format png "$ICONS/stinstudio-logo.svg" --out "$WORK/master.png" >/dev/null
cp "$WORK/master.png" "$ICONS/source.png"
cp "$WORK/master.png" "$ICONS/icon.png"
resize() { sips --resampleHeightWidth "$1" "$1" "$WORK/master.png" --out "$2" >/dev/null; }
resize 32 "$ICONS/32x32.png"
resize 128 "$ICONS/128x128.png"
resize 256 "$ICONS/128x128@2x.png"
resize 64 "$ROOT/ui/public/favicon.png"
for n in 16 32 128 256 512; do
  resize "$n" "$SET/icon_${n}x${n}.png"
  resize "$((n*2))" "$SET/icon_${n}x${n}@2x.png"
done
iconutil -c icns "$SET" -o "$ICONS/icon.icns"
echo "StinStudio Mac icon and favicon regenerated from one SVG."

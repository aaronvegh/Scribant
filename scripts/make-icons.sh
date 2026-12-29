#!/usr/bin/env bash
# Renders the app icon at every size Tauri and macOS take (decision 0195), from the SVGs that
# docs/brand/draw_icon.py draws: the PNGs in tauri.conf.json, icon.icns with a drawing
# for each size, the simpler one at 32 pixels and below, and the iOS app's icon set (apps/ios).
#
#   scripts/make-icons.sh
#
# Needs rsvg-convert (`brew install librsvg`) and macOS's iconutil.
set -euo pipefail
cd "$(dirname "$0")/../apps/client/src-tauri/icons"

render() { rsvg-convert -w "$2" -h "$2" "source/$1" -o "$3"; }

render icon-small.svg 32 32x32.png
render icon.svg 128 128x128.png
render icon.svg 256 128x128@2x.png
render icon.svg 1024 icon.png

set_dir=$(mktemp -d)/icon.iconset
mkdir -p "$set_dir"
for size in 16 32 128 256 512; do
  double=$((size * 2))
  small=icon.svg; [[ $size -le 32 ]] && small=icon-small.svg
  large=icon.svg; [[ $double -le 32 ]] && large=icon-small.svg
  render "$small" "$size" "$set_dir/icon_${size}x${size}.png"
  render "$large" "$double" "$set_dir/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$set_dir" -o icon.icns

# The iPhone's and iPad's: the full square, which iOS rounds, at each size Contents.json names.
ios=../../../ios/App/Assets.xcassets/AppIcon.appiconset
python3 - "$ios" <<'PY' | while read -r file px; do rsvg-convert -w "$px" -h "$px" -b "#2E1437" source/icon-ios.svg -o "$ios/$file"; done
import json, sys
for image in json.load(open(sys.argv[1] + "/Contents.json"))["images"]:
    size = float(image["size"].split("x")[0])
    scale = int(image["scale"].rstrip("x"))
    print(image["filename"], round(size * scale))
PY
echo "Icons written to $(pwd)"

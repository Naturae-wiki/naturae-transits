#!/bin/sh
# Makes the app icon and the menu-bar template images from the brand mark
# (crates/naturae-app/assets/mark.svg) and writes them to
# crates/naturae-app/assets/icon/:
#
#   icon.icns               the macOS app icon, 16 to 1024 pixels
#   icon-1024.png           the same drawing, for other platforms' packages
#   tray-template.png       the mark in black with transparency, 18 pixels
#   tray-template@2x.png    the same, 36 pixels
#
# and docs/design/prototype/icon/preview.png, the icon at 1024, 128 and 32
# pixels on one sheet. The drawing is done by the crate's own example
# (examples/icon.rs); only cargo and macOS's iconutil are needed.
#
#   tools/package/icon.sh
#
# Run it again after the mark changes, and commit what it writes.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target/package/plain}
work=$target/icon
assets=$root/crates/naturae-app/assets/icon

if ! command -v iconutil >/dev/null 2>&1; then
    echo "error: iconutil is needed (it comes with macOS)" >&2
    exit 1
fi

rm -rf "$work"
mkdir -p "$work" "$assets" "$root/docs/design/prototype/icon"
(cd "$root" && CARGO_TARGET_DIR=$target cargo run --locked --release -p naturae-app --example icon ${ICON_FEATURES:+--features "$ICON_FEATURES"} -- "$work")
iconutil --convert icns --output "$assets/icon.icns" "$work/icon.iconset"
cp "$work/icon.iconset/icon_512x512@2x.png" "$assets/icon-1024.png"
cp "$work/tray-template.png" "$work/tray-template@2x.png" "$assets/"
cp "$work/preview.png" "$root/docs/design/prototype/icon/preview.png"
rm -rf "$work"
echo "icon: $assets"

#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
cd "$(dirname "$0")/.."

export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --release --locked --bin switchyard
target=${CARGO_TARGET_DIR:-target}/release
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml)
arch=$(uname -m)
dmg_name="Switchyard-${version}-${arch}.dmg"
sign_identity="${SWITCHYARD_SIGN_IDENTITY:--}"
work=$(mktemp -d "$target/switchyard.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
app="$work/Switchyard.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" "$work/Switchyard.iconset"
install -m755 "$target/switchyard" "$contents/MacOS/switchyard"
ln -s switchyard "$contents/MacOS/switchyard-native-host"
sed "s/@VERSION@/$version/g" macos/Info.plist >"$contents/Info.plist"
plutil -lint "$contents/Info.plist"

icon=data/icons/hicolor/scalable/apps/io.github.alyraffauf.Switchyard.svg
for size in 16 32 128 256 512; do
  base="$work/Switchyard.iconset/icon_${size}x$size"
  sips -s format png -z "$size" "$size" "$icon" --out "$base.png" >/dev/null
  sips -s format png -z "$((size * 2))" "$((size * 2))" "$icon" --out "$base@2x.png" >/dev/null
done
iconutil -c icns "$work/Switchyard.iconset" -o "$contents/Resources/Switchyard.icns"

if [ "$sign_identity" = "-" ]; then
  codesign --force --sign - "$app"
else
  codesign --force --options runtime --timestamp --sign "$sign_identity" "$app"
fi
codesign --verify --strict --verbose "$app"

dmg_stage="$work/dmg"
mkdir -p "$dmg_stage"
ditto "$app" "$dmg_stage/Switchyard.app"
ln -s /Applications "$dmg_stage/Applications"

# Retry because Spotlight or Disk Arbitration on CI runners can hold the temporary image busy.
for attempt in 1 2 3; do
  if hdiutil create \
    -volname "Switchyard" \
    -srcfolder "$dmg_stage" \
    -ov \
    -format UDZO \
    -imagekey zlib-level=9 \
    "$work/$dmg_name"; then
    break
  fi
  if [ "$attempt" -eq 3 ]; then
    exit 1
  fi
  rm -f "$work/$dmg_name"
  sleep 2
done

if [ "$sign_identity" != "-" ]; then
  codesign --force --timestamp --sign "$sign_identity" "$work/$dmg_name"
  codesign --verify --strict --verbose "$work/$dmg_name"
fi
hdiutil verify "$work/$dmg_name"

rm -rf "$target/Switchyard.app"
rm -f "$target"/Switchyard-*.dmg
mv "$app" "$work/$dmg_name" "$target/"
echo "Built $target/Switchyard.app and $target/$dmg_name"

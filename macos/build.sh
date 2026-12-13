#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
cd "$(dirname "$0")/.."

export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --release --locked --bin switchyard
target=${CARGO_TARGET_DIR:-target}/release
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml)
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
codesign --force --sign "${SWITCHYARD_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict --verbose "$app"
ditto -c -k --keepParent "$app" "$work/Switchyard.zip"
rm -rf "$target/Switchyard.app"
mv "$app" "$work/Switchyard.zip" "$target/"
echo "Built $target/Switchyard.app and $target/Switchyard.zip"

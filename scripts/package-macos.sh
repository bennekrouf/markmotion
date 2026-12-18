#!/usr/bin/env bash
# Builds MarkMotion.app and dist/markmotion-macos-<arch>.dmg from a release build.
#
#   scripts/package-macos.sh            unsigned: to try the bundle on this Mac
#   SIGNING_IDENTITY="Developer ID Application: …" scripts/package-macos.sh
#                                        signed with the hardened runtime
#   … plus APP_STORE_KEY_ID, APP_STORE_ISSUER_ID and APP_STORE_KEY_PATH (.p8)
#                                        notarized and stapled, ready to hand out
#
# The bundle identifier must never change once released: macOS keys permissions and
# the person's settings to it.
set -euo pipefail
cd "$(dirname "$0")/.."
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH=$(uname -m)
APP=dist/MarkMotion.app
DMG=dist/markmotion-macos-$ARCH.dmg

cargo build --release -p markmotion

# The .icns from the committed 1024 px icon.png (scripts/icons.sh renders it from the SVG):
# sips and iconutil come with macOS, so CI needs nothing installed.
SET=$(mktemp -d)/icon.iconset
mkdir -p "$SET" dist
for z in 16 32 128 256 512; do
  sips -z $z $z crates/app/assets/icon.png --out "$SET/icon_${z}x${z}.png" >/dev/null
  sips -z $((z * 2)) $((z * 2)) crates/app/assets/icon.png --out "$SET/icon_${z}x${z}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o dist/icon.icns

rm -rf "$APP" "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/markmotion "$APP/Contents/MacOS/markmotion"
cp dist/icon.icns "$APP/Contents/Resources/icon.icns"
cp LICENSE TRADEMARK.md "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>markmotion</string>
  <key>CFBundleIdentifier</key><string>ch.mayorana.markmotion</string>
  <key>CFBundleName</key><string>MarkMotion</string>
  <key>CFBundleDisplayName</key><string>MarkMotion</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VER</string>
  <key>CFBundleVersion</key><string>$VER</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST

if [ -n "${SIGNING_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp \
    --entitlements installer/macos-entitlements.plist \
    --sign "$SIGNING_IDENTITY" --deep "$APP"
  codesign --verify --strict --verbose=2 "$APP"
else
  # Ad hoc, so it runs on this Mac; anyone else's Mac refuses it.
  codesign --force --deep --sign - "$APP"
fi

STAGE=$(mktemp -d)
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname MarkMotion -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null

if [ -n "${SIGNING_IDENTITY:-}" ]; then
  codesign --force --timestamp --sign "$SIGNING_IDENTITY" "$DMG"
  if [ -n "${APP_STORE_KEY_ID:-}" ]; then
    xcrun notarytool submit "$DMG" --key "$APP_STORE_KEY_PATH" \
      --key-id "$APP_STORE_KEY_ID" --issuer "$APP_STORE_ISSUER_ID" --wait
    xcrun stapler staple "$DMG"
    xcrun stapler validate "$DMG"
  fi
fi
shasum -a 256 "$DMG" > "$DMG.sha256"
echo "$DMG"

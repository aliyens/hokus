#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
APP="$ROOT/target/release/Hokus.app"
ICONSET_ROOT=$(mktemp -d "${TMPDIR:-/tmp}/hokus-iconset.XXXXXX")
ICONSET="$ICONSET_ROOT/AppIcon.iconset"
mkdir "$ICONSET"
trap 'rm -rf "$ICONSET_ROOT"' EXIT HUP INT TERM

cd "$ROOT"
mkdir -p target/release
APP_BINARY="$APP/Contents/MacOS/hokus"
SETTINGS_BINARY="$APP/Contents/MacOS/hokus-settings"
blood build hokus.main -o target/release/hokus-settings
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/hokus-settings "$SETTINGS_BINARY.new"
mv -f "$SETTINGS_BINARY.new" "$SETTINGS_BINARY"
chmod +x "$SETTINGS_BINARY"
clang -O2 -fobjc-arc -Wall -Wextra \
  -I "$ROOT/native" \
  "$ROOT/native/background_helper.m" "$ROOT/native/macos_shim.m" \
  -framework AppKit -framework ApplicationServices -framework CoreGraphics \
  -framework CoreFoundation -framework IOKit -framework ServiceManagement \
  -o "$APP_BINARY.new"
mv -f "$APP_BINARY.new" "$APP_BINARY"
chmod +x "$APP_BINARY"

sips -Z 36 assets/menubar.png --out "$APP/Contents/Resources/menubar.png" >/dev/null
sips -Z 256 assets/icon.png --out "$APP/Contents/Resources/icon.png" >/dev/null
for spec in \
  "16 16x16" "32 16x16@2x" \
  "32 32x32" "64 32x32@2x" \
  "128 128x128" "256 128x128@2x" \
  "256 256x256" "512 256x256@2x" \
  "512 512x512" "1024 512x512@2x"
do
  set -- $spec
  sips -z "$1" "$1" assets/icon.png --out "$ICONSET/icon_$2.png" >/dev/null
done
iconutil -c icns -o "$APP/Contents/Resources/AppIcon.icns" "$ICONSET"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>hokus</string>
  <key>CFBundleIdentifier</key><string>com.user.hokus</string>
  <key>CFBundleName</key><string>Hokus</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
touch "$APP"
codesign --force --deep --sign - "$APP"
printf 'Created %s\n' "$APP"

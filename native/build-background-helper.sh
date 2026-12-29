#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
APP="$ROOT/target/prototype/HokusBackgroundHelper.app"
BIN="$APP/Contents/MacOS/HokusBackgroundHelper"
SETTINGS="$APP/Contents/MacOS/hokus-settings"

mkdir -p "$(dirname -- "$BIN")"
blood build hokus.main -o "$SETTINGS"
clang -O2 -fobjc-arc -Wall -Wextra \
  -I "$ROOT/native" \
  "$ROOT/native/background_helper.m" "$ROOT/native/macos_shim.m" \
  -framework AppKit -framework ApplicationServices -framework CoreGraphics \
  -framework CoreFoundation -framework IOKit -framework ServiceManagement \
  -o "$BIN"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>HokusBackgroundHelper</string>
  <key>CFBundleIdentifier</key><string>com.user.hokus.background-helper</string>
  <key>CFBundleName</key><string>Hokus Background Helper</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSUIElement</key><true/>
</dict></plist>
PLIST
codesign --force --deep --sign - "$APP"
printf 'Created %s\n' "$APP"

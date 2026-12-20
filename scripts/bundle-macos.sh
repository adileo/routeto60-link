#!/usr/bin/env bash
# Builds "RouteTo60 Link.app" from a release binary. It lives in the menu bar: no Dock icon (LSUIElement).
# Usage: scripts/bundle-macos.sh [binary] [output dir]
set -euo pipefail
BIN="${1:-target/release/routeto60-link}"
OUT="${2:-target/bundle}"
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
APP="$OUT/RouteTo60 Link.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/routeto60-link"
cp assets/icon/RouteTo60Link.icns "$APP/Contents/Resources/RouteTo60Link.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>RouteTo60 Link</string>
  <key>CFBundleDisplayName</key><string>RouteTo60 Link</string>
  <key>CFBundleIdentifier</key><string>com.routeto60.link</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleExecutable</key><string>routeto60-link</string>
  <key>CFBundleIconFile</key><string>RouteTo60Link</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
</dict>
</plist>
PLIST
echo "$APP"

#!/usr/bin/env bash
# Build "Agent Studio GPUI.app" — the Rust app for side-by-side daily use with
# the installed Agent Studio (Electron) app. macOS only.
#
#   app-rs/scripts/package-macos.sh            # -> app-rs/target/macos/Agent Studio GPUI.app
#   OUT_DIR=/some/dir app-rs/scripts/package-macos.sh
#   MAC_SIGN_IDENTITY="<cert name>" app-rs/scripts/package-macos.sh   # sign with a certificate
#
# - Own name and bundle id (co.uk.wolflogic.agentstudio.gpui), so both apps can
#   be installed; its data lives in ~/Library/Application Support/agent-studio-rs
#   (the Electron app's is .../agent-studio) and its log in
#   ~/Library/Logs/Agent Studio GPUI/app.log.
# - No engine inside: it uses the installed Electron app's engine (README,
#   "Trying the Rust app").
# - Signed like the Electron build (build/mac/sign.cjs): MAC_SIGN_IDENTITY if
#   set, else ad-hoc. Not notarised.
set -euo pipefail

APP_RS="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$APP_RS/.." && pwd)"
OUT_DIR="${OUT_DIR:-$APP_RS/target/macos}"
NAME="Agent Studio GPUI"
BUNDLE_ID="co.uk.wolflogic.agentstudio.gpui"
BIN="agent-studio-gpui"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "package-macos.sh: macOS only" >&2
  exit 1
fi

VERSION="$(grep -m1 '^version' "$APP_RS/Cargo.toml" | cut -d'"' -f2)"
COMMIT="$(git -C "$REPO" rev-parse --short HEAD 2>/dev/null || echo unknown)"

echo "• cargo build --release ($VERSION, $COMMIT)"
(cd "$APP_RS" && cargo build --release -p agent-studio-gpui)

APP="$OUT_DIR/$NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$APP_RS/target/release/$BIN" "$APP/Contents/MacOS/$BIN"
cp "$REPO/build/mac/icon.icns" "$APP/Contents/Resources/icon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key><string>$BIN</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION+$COMMIT</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST

IDENTITY="${MAC_SIGN_IDENTITY:--}"
if [[ "$IDENTITY" == "-" ]]; then echo "• signing with an ad-hoc signature"; else echo "• signing with \"$IDENTITY\""; fi
codesign --force --deep --sign "$IDENTITY" "$APP"
codesign --verify --deep --strict "$APP"

SIZE="$(du -sh "$APP" | cut -f1)"
echo "• built $APP ($SIZE)"
echo "  install: quit it if running, then drag it into /Applications (or: ditto \"$APP\" \"/Applications/$NAME.app\")"

#!/usr/bin/env bash
# Build Nephele.app, a macOS app bundle with the Nephele icon, so Finder,
# Launchpad, the Dock and Desktop aliases show it.
#
#   tools/bundle-macos.sh              -> target/bundle/Nephele.app
#   tools/bundle-macos.sh --install    also copy it to ~/Applications
#
# The icon comes from docs/logo/nephele-icon.svg (rendered with Quick Look,
# packed with iconutil: both ship with macOS).
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || { echo "macOS only" >&2; exit 1; }

INSTALL=0
for a in "$@"; do
  case "$a" in
    --install) INSTALL=1 ;;
    *) echo "unknown option: $a" >&2; exit 2 ;;
  esac
done

cargo build --release --bin nephele
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

APP=target/bundle/Nephele.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/nephele "$APP/Contents/MacOS/Nephele"

# icon: SVG -> 1024px PNG -> every iconset size -> .icns
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
qlmanage -t -s 1024 -o "$TMP" docs/logo/nephele-icon.svg >/dev/null 2>&1
SRC="$TMP/nephele-icon.svg.png"
[ -f "$SRC" ] || { echo "could not render the icon" >&2; exit 1; }
SET="$TMP/Nephele.iconset"
mkdir "$SET"
for s in 16 32 128 256 512; do
  sips -z $s $s "$SRC" --out "$SET/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d "$SRC" --out "$SET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/Nephele.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleDevelopmentRegion</key><string>English</string>
  <key>CFBundleExecutable</key><string>Nephele</string>
  <key>CFBundleIconFile</key><string>Nephele</string>
  <key>CFBundleIdentifier</key><string>audio.nephele.synth.app</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Nephele</string>
  <key>CFBundleDisplayName</key><string>Nephele</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
printf 'APPL????' > "$APP/Contents/PkgInfo"
# ad-hoc signature so a local build opens
codesign --force --sign - "$APP" >/dev/null 2>&1 || true
echo "built $APP"

if [ "$INSTALL" = 1 ]; then
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/Nephele.app"
  cp -R "$APP" "$HOME/Applications/"
  echo "installed ~/Applications/Nephele.app"
fi

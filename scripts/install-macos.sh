#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
dest="${1:-$HOME/Applications}"
ffmpeg="${GIFNOTJIF_FFMPEG:-$(command -v ffmpeg || true)}"
if [[ ! -x "$ffmpeg" || ! -f "$ffmpeg" ]]; then
    echo "Install FFmpeg or set GIFNOTJIF_FFMPEG to its executable." >&2
    exit 1
fi
"$ffmpeg" -version >/dev/null
cargo build --release --locked

mkdir -p "$dest"
stage="$(mktemp -d "$dest/.gifnotjif.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/gifnotjif.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "${CARGO_TARGET_DIR:-target}/release/gifnotjif" "$app/Contents/MacOS/"
install -m 644 assets/tray.png "$app/Contents/Resources/"
install -m 755 "$ffmpeg" "$app/Contents/MacOS/ffmpeg"
version=$(awk -F '"' '/^version = /{print $2; exit}' Cargo.toml)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>gifnotjif</string>
  <key>CFBundleIdentifier</key><string>dev.gifnotjif.app</string>
  <key>CFBundleName</key><string>gifnotjif</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>gifnotjif.icns</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>15.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSScreenCaptureUsageDescription</key><string>Record the area you select as an animated GIF.</string>
</dict></plist>
PLIST

icons="$stage/gifnotjif.iconset"
mkdir "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/logo.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" assets/logo.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/gifnotjif.icns"
codesign --force --sign - "$app/Contents/MacOS/ffmpeg"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
"$app/Contents/MacOS/ffmpeg" -version >/dev/null

if [[ -e "$dest/gifnotjif.app" ]]; then
    mv "$dest/gifnotjif.app" "$stage/previous.app"
fi
if ! mv "$app" "$dest/"; then
    if [[ -d "$stage/previous.app" ]]; then
        mv "$stage/previous.app" "$dest/gifnotjif.app"
    fi
    exit 1
fi
echo "Installed $dest/gifnotjif.app"

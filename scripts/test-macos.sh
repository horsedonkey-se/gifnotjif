#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
temp="$(mktemp -d)"
trap 'rm -rf "$temp"' EXIT
clang -mmacosx-version-min=15.0 -fobjc-arc -fblocks -Inative/macos \
    -framework AppKit -framework ScreenCaptureKit -framework CoreGraphics \
    -framework CoreMedia -framework ImageIO tests/macos.m -o "$temp/test"
"${GIFNOTJIF_FFMPEG:-ffmpeg}" -v error -f lavfi -i testsrc2=size=480x260:rate=12 \
    -t 2 "$temp/clipboard test.gif"
"$temp/test" "$temp/clipboard test.gif"

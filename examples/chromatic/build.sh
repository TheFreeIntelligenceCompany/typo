#!/bin/sh
# Run from the Typo root. All build outputs stay in target/chromatic.
set -eu
src=examples/chromatic
out=target/chromatic
mkdir -p "$out"
python3 "$src/tiles.py" > "$out/tiles.h"
"${GBDK:?Set GBDK to the GBDK 4.6.0 directory}/bin/lcc" -Wm-yC -Wm-ynTYPO -Wl-m \
    -I"$out" -o "$out/Typo.gbc" "$src/rom.c"
if test "${1:-}" = rom; then exit 0; fi

"$src/fetch-core.sh" "$out"
: "${WHISPER_CLI:?Set WHISPER_CLI to a statically linked whisper-cli executable}"
: "${WHISPER_MODEL:?Set WHISPER_MODEL to ggml-base.en-q5_1.bin}"
printf '%s  %s\n' 4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f "$WHISPER_MODEL" | shasum -a 256 -c -
export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --locked --release --example chromatic
xcrun swiftc -O -swift-version 5 -target arm64-apple-macos14.0 \
    "$src/App.swift" "$src/Media.swift" "$src/Session.swift" -o "$out/TypoChromatic"

stage=$(mktemp -d "$out/.package.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/Typo Chromatic.app"
bin="$app/Contents/MacOS"
res="$app/Contents/Resources"
mkdir -p "$res" "$bin"
cp "$src/Info.plist" "$app/Contents/"
cp "$out/TypoChromatic" "$bin/"
cp target/release/examples/chromatic "$bin/typo-host"
cp "$WHISPER_CLI" "$bin/whisper-cli"
cp "$WHISPER_MODEL" "$res/ggml-base.en-q5_1.bin"
cp LICENSE THIRD_PARTY_NOTICES.md "$src/NOTICES.txt" "$GBDK/licenses/LICENSE_GPLV2_LE" "$GBDK/licenses/LICENSE_SDCC" "$res/"
python3 "$src/package.py" "$out" "$res"
codesign --force --sign - "$bin/typo-host"
codesign --force --sign - "$bin/whisper-cli"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$stage/Typo-Chromatic-macOS-arm64.zip"
mv "$stage/Typo-Chromatic-macOS-arm64.zip" "$out/"
shasum -a 256 "$out/Typo.gbc" "$out/Typo-Chromatic-macOS-arm64.zip"

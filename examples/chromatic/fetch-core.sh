#!/bin/sh
# GB Studio 4.3.2, the Binjgb release used by ModRetro's Chromatic CLI.
set -eu
dest=${1:?Usage: fetch-core.sh destination}
base=https://raw.githubusercontent.com/chrismaltby/gb-studio/ccb891b2670134ba8237416772eea4ed09d34e1e/appData/wasm/binjgb
mkdir -p "$dest"
tmp=$(mktemp -d "$dest/.binjgb.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT HUP TERM

fetch() {
    file=$1
    hash=$2
    if test -f "$dest/$file" && test "$(shasum -a 256 "$dest/$file" | cut -d' ' -f1)" = "$hash"; then
        return
    fi
    curl -fsSL --proto '=https' --connect-timeout 10 --max-time 60 "$base/$file" -o "$tmp/$file"
    (cd "$tmp" && printf '%s  %s\n' "$hash" "$file" | shasum -a 256 -c -)
    mv "$tmp/$file" "$dest/$file"
}
fetch binjgb.js   0d8d628de318d0867f223797e16e8d598760ccf7f2c5a23aad12d4e46bc18cac
fetch binjgb.wasm 69aa17be45fec5fde585af4f39ed850b5d64107ec094a6482f316fef2fe7c945

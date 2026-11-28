#!/bin/sh
# Regenerate vendor/pi-ai/assistant-message-frame.mjs from the pinned Pi 1.0.0
# sources. Usage: scripts/vendor-assistant-message-frame.sh [upstream-checkout]
#
# The upstream checkout must be the pinned v1.0.0 tree with installed
# dependencies (default /tmp/pi-v100-tag-current). ESBUILD overrides the
# esbuild binary; by default the checkout's own copy is used so the pinned
# toolchain produces the artefact. Source hashes are checked before bundling,
# so a moved upstream checkout fails instead of silently vendoring new code.
set -eu

upstream=$(CDPATH= cd -- "${1:-/tmp/pi-v100-tag-current}" && pwd)
esbuild=${ESBUILD:-"$upstream/node_modules/.bin/esbuild"}
output=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)/vendor/pi-ai/assistant-message-frame.mjs

hash_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

check() {
    path=$upstream/$1
    expected=$2
    actual=$(hash_file "$path")
    if [ "$actual" != "$expected" ]; then
        echo "pinned source changed: $path" >&2
        echo "  expected $expected" >&2
        echo "  found    $actual" >&2
        exit 1
    fi
}

check packages/ai/src/utils/assistant-message-frame.ts \
    e3db9eb5fb4a56f6c45b43ff6a5ef87347c8c19f28b0cbdf389b1ddf1928a6e9
check packages/ai/src/utils/json-parse.ts \
    828440b19a64773f696ced9461166913ddaddd8479697fbde32d3f298872b153
check node_modules/partial-json/dist/index.js \
    23f750aa1170c830b7ef180135852317886cc58ce7d2597e5eeee044539072c7
check node_modules/partial-json/dist/options.js \
    779b2aded6d4e2ec6171ea9d5d5d97551e8c3258b6e78a01d2e9fc6235865b36

version=$("$esbuild" --version)
if [ "$version" != 0.28.2 ]; then
    echo "unexpected esbuild version: $version (pinned 0.28.2)" >&2
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

(cd "$upstream" && "$esbuild" packages/ai/src/utils/assistant-message-frame.ts \
    --bundle \
    --format=iife \
    --global-name=__PI_ASSISTANT_MESSAGE_FRAMES__ \
    --platform=node \
    --target=node24 \
    --legal-comments=none \
    --outfile="$tmp/bundle.mjs")

{
    cat <<'EOF'
// Vendored from earendil-works/pi v1.0.0 (MIT) and promplate/partial-json
// v0.1.7 (MIT); generated verbatim by scripts/vendor-assistant-message-frame.sh.
// Do not edit by hand.
//
// This is the upstream assistant-message frame encoder and reducer, the exact
// implementation behind the public @earendil-works/pi-ai exports:
//   - packages/ai/src/utils/assistant-message-frame.ts
//     sha256 e3db9eb5fb4a56f6c45b43ff6a5ef87347c8c19f28b0cbdf389b1ddf1928a6e9
//   - packages/ai/src/utils/json-parse.ts (parseStreamingJson dependency)
//     sha256 828440b19a64773f696ced9461166913ddaddd8479697fbde32d3f298872b153
//   - partial-json 0.1.7 dist/index.js, dist/options.js
//     sha256 23f750aa1170c830b7ef180135852317886cc58ce7d2597e5eeee044539072c7,
//            779b2aded6d4e2ec6171ea9d5d5d97551e8c3258b6e78a01d2e9fc6235865b36
//
// The bundle keeps esbuild's CommonJS interop helpers inside an IIFE so they
// cannot collide with the surrounding extension-host module, and exports the
// two public frame APIs on __PI_ASSISTANT_MESSAGE_FRAMES__. The extension host
// reads those exports directly; this file has no imports, spawns no process
// and keeps no event history of its own.
//
// Licenses: vendor/pi-ai/LICENSE (Pi), vendor/pi-ai/LICENSE.partial-json.
EOF
    cat "$tmp/bundle.mjs"
} >"$output"

echo "wrote $output"

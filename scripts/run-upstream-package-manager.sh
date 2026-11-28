#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
upstream="${1:-/tmp/pi-v100-tag-current}"
# Keep this checkout's artifacts out of the shared target root: several
# worktrees build the same crate name and would otherwise overwrite the
# test executable while the suite is running.
queue_target="${CARGO_TARGET_DIR:-$root/../target}"
export CARGO_TARGET_DIR="$queue_target/$(basename "$root")"
work="$(mktemp -d)"
metadata="$work/cargo.json"
trap 'rm -rf "$work"' EXIT
cd "$root"
cargo test --locked --bin pi-port --no-run --message-format=json >"$metadata"
bin="$(python3 - "$metadata" <<'PY'
import json,sys
for line in open(sys.argv[1]):
    try: message=json.loads(line)
    except json.JSONDecodeError: continue
    target=message.get("target",{})
    if (message.get("reason")=="compiler-artifact"
            and target.get("name")=="pi-port"
            and message.get("profile",{}).get("test")
            and message.get("executable")):
        print(message["executable"])
        break
PY
)"
test -n "$bin"
# Copy before invoking: the shared target is visible to other worktrees.
install -m 755 "$bin" "$work/pi-port-test"
"$work/pi-port-test" --list >"$work/tests.txt"
grep -q '^upstream_test_adapter::upstream_package_suite_server:' "$work/tests.txt"
PI_PM_ADAPTER_BIN="$work/pi-port-test" \
    node "$root/tests/reference/upstream-suites/package-manager.mjs" \
    "$upstream" "$upstream/node_modules/.bin/vitest"

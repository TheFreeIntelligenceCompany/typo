# SessionManager public-SDK differential fixture

`tests/reference/session-manager-sdk.py` stages the pinned Pi 1.0.0 suites

- `packages/coding-agent/test/session-manager/file-operations.test.ts`
- `packages/coding-agent/test/session-manager/tree-traversal.test.ts`

and runs their original test bodies against `@earendil-works/pi-coding-agent`
in both the official `pi` binary and the Rust `pi-port` binary.

Only each file's import block is rewritten (to this harness, the public SDK, and
local utilities). The 18 cases whose bodies call `loadEntriesFromFile` or
`findMostRecentSession` are skipped by title because those helpers are internal
to Pi's session-manager module (`Exported for testing`) and are **not** exported
by the public package entry point. They are reported as `blocked`, not verified.
The remaining 46 cases run unmodified. Six supplemental cases also run against
both hosts to cover public constructors and methods the pinned suites do not
exercise (`forkFrom`, `findById`, `continueRecent`, `appendUsage`, session
names, labels, custom entries, context edits, `listAll` progress/cancellation,
and in-memory legacy-entry migration).

The runner first executes both unmodified Vitest suites in the built pinned checkout and verifies each case title and verdict. Set `PI_UPSTREAM` to that checkout for the command below. The wrapper probes both hosts and records that `SessionManager` is exported
while the two helpers are absent. A run passes only when both binaries report
the same 70 case names, 46 pinned passes, 18 skips, and 6 supplemental passes.

```sh
python3 tests/reference/session-manager-sdk.py \
  /tmp/pi-v100-darwin-reference/pi/pi \
  target/debug/pi-port --upstream "$PI_UPSTREAM"
```

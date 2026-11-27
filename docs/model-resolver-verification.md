# Model resolver comparison

The pinned Pi 1.0.0 model resolver suite has 51 tests. All 51 passed in the
built upstream checkout. The Rust comparison verified 47 of those titles.
The first worker run used a checkout with stale generated catalogs and
reported ten missing provider defaults. The built checkout used for the
coordinator rerun contains the defaults, and the catalog comparison passed.

The fixture runs 60 input variations through the TypeScript and Rust
resolvers. All 60 outputs matched. Twelve additional RPC comparisons used
fresh profiles for each executable. They compared model IDs, providers,
thinking levels, warnings, and error text. The comparison strips the
leading `Error: ` on executable errors. That formatting difference remains
open.

Four upstream assertions remain pending. The Rust adapter derives the
fields of structured SDK diagnostics from warning strings. Three other
cases exercise persisted model scoping through `AgentSession.setModel`.
Their exact titles, source locations and remaining evidence are recorded in
`tests/reference/upstream-suites/D2.json`.

## Reproduction

Use the built checkout of Pi at
`a13d35a742c6ef8462812a28fbe1d8c8b7431c32` and the official Pi 1.0.0 binary.

```sh
python3 tests/reference/run-reviewed-suites.py --upstream "$PI_UPSTREAM" \
  --pi "$PI_EXECUTABLE" --output /tmp/pi-resolver-results D2
```

The output directory contains a per-title comparison in `D2.log` and the
overall duration in `summary.json`.

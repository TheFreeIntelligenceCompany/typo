# Public resource-loader SDK differential fixture

`../resource-loader-sdk.py` runs the pinned Pi 1.0.0
`packages/coding-agent/test/resource-loader.test.ts` suite against both the
official binary and the Rust port, using only the public extension SDK surface
(`DefaultResourceLoader`, `SettingsManager`, `ExtensionRunner`,
`loadProjectContextFiles`, and `createSyntheticSourceInfo`).

The upstream test file is read-only. The script replaces only its import block
and stages these fixture files in a throwaway project:

- `harness.ts` – a small Vitest-compatible `describe` / `it` / `expect` / `vi`
  implementation and JSON reporter.
- `dummies.ts` – host-owned `AuthStorage`, `SessionManager`, and model-registry
  stand-ins that the loader only passes through.
- `wrapper.ts` – an extension exposing `/rl-suite`, which imports the staged
  suite, runs it, and writes the report through `PI_RL_REPORT`.

Each run gets a private `HOME`, agent directory, cwd, and `TMPDIR`, plus
`PI_OFFLINE=1`. The suite is invoked through RPC (`--mode rpc --no-session
-e wrapper.ts`); no provider or network calls are made.

Run it with the pinned source in its default location:

```sh
python3 tests/reference/resource-loader-sdk.py \
  /tmp/pi-v100-darwin-reference/pi/pi \
  target/debug/pi-port
```

Set `PI_V100_SOURCE` to use another checkout of the pinned tree. The script
fails unless both binaries pass all 50 cases with identical test names and
statuses. On failure it keeps both fixture roots and prints their paths.

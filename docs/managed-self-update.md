# Managed Rust self-update

This document covers the installer-managed branch of `pi-port update --self`.
It is separate from the Cargo self-update path and from the upstream
JavaScript/npm managed installer.

The original reconciliation ledger (`tests/reference/upstream-suites/S9ad47f43fb.json`,
`docs/upstream-case-reconciliation.md`, and `docs/unverified-upstream-cases.txt`)
is unchanged. New evidence is in `tests/reference/managed-self-update.py` and
`tests/reference/managed-self-update-report.json`.

## Scope and safety boundary

- The managed branch runs only when `PI_MANAGED_INSTALL_ROOT` is set and the
  running executable **and** its package directory are under
  `<root>/releases`.
- Neither the executable nor the package directory may be inside `node_modules`. This deliberately
  refuses the upstream JavaScript managed layout rather than replacing it with
  a Rust release.
- If those checks fail, the executable keeps the existing Cargo self-update
  path. An inherited managed root therefore cannot capture a Cargo or
  npm-installed binary.
- Cargo self-update remains intact. The managed code is selected first, but
  only after positive managed detection.
- Every update must use Rust-owned release artifacts. There is no fallback to
  npm, `node_modules`, or a JavaScript descriptor.

The marker at `<root>/managed-install.json` must be exactly:

```json
{
  "kind": "pi-managed-install",
  "schemaVersion": 1,
  "layout": "releases-v1"
}
```

Extra marker fields are ignored. Missing, unreadable, malformed, or mismatched
markers fail closed with an error naming the marker path. Detection does not
fall back to Cargo after a managed root has been positively identified.

## Update flow

1. Reject `--force` before any fetch:
   `Managed pi installations do not support --force; rerun the installer to repair this installation.`
2. Read the latest version from `PI_LATEST_VERSION_URL` (default
   `https://api.github.com/repos/dennisonbertram/pi-port/releases/latest`), retrying up to three times. The JSON
   response accepts a GitHub release `tag_name` of `v<semver>` or a custom installer’s `version` field.
3. If the latest version is not newer, print
   `pi-port is already up to date (v<current>)` and stop.
4. Acquire `<root>/update.lock` as a directory. A fresh lock fails with
   `Another managed Pi update is already running.` A lock older than 10
   seconds is stale and is removed. The owner refreshes the lock every 5
   seconds, and removes its own lock on drop.
5. Remove only abandoned `staging/update-*` entries.
6. If `<root>/releases/<latest>` already exists, verify its executable and
   activate it without downloading.
7. Otherwise create a private `staging/update-*` directory, then fetch a
   release manifest from the first available URL:
   - `<api-base>/<version>/manifest.json` (aggregate)
   - `<api-base>/<version>/pi-port-<version>-<target>.manifest.json`
8. Download the archive, check the declared SHA-256 and optional size, extract
   it into the staging payload, reject symlinks, verify the binary at
   `bin/pi-port` (or `bin/pi-port.exe`), and run it with `--version` before
   activation.
9. Rename the staged payload to `<root>/releases/<latest>`, then replace
   `<root>/current-version` through a temporary file and rename. If replacing the pointer fails, the previous pointer stays in place. If activation
   fails, remove the newly installed release and leave the previous release
   active.
10. Print `Updated pi-port from <current> to <latest>`.

By default the updater looks for release assets at `https://github.com/dennisonbertram/pi-port/releases/download/v<version>/`. A self-hosted `PI_INSTALLER_API_BASE` uses the existing `<api-base>/<version>/` layout.
`PI_LATEST_VERSION_URL` is the corresponding override for the latest-version
endpoint.

## Manifest and archive contract

Per-target manifests emitted by `scripts/package_distribution.py` are accepted
directly. A practical server layout is:

```text
<api-base>/<version>/pi-port-<version>-<target>.manifest.json
<api-base>/<version>/pi-port-<version>-<target>.tar.gz
<api-base>/<version>/pi-port-<version>-<target>.zip
```

Example per-target manifest:

```json
{
  "name": "pi-port-0.1.0-aarch64-apple-darwin",
  "version": "0.1.0",
  "target": "aarch64-apple-darwin",
  "binary": "bin/pi-port",
  "archive": "pi-port-0.1.0-aarch64-apple-darwin.tar.gz",
  "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "size_bytes": 12345678
}
```

An aggregate `manifest.json` may use `kind`, `product`, `schemaVersion`, and a
map under `artifacts` keyed by target. If present, those values must match
`schemaVersion: 1`, `kind: "pi-port-managed-release"`, `product: "pi-port"`,
the requested version, and the running target. `binary` defaults to the
platform Rust binary name. `stripComponents` defaults to `1`; archives are
expected to contain one top-level directory.

Supported archive names are `.tar.gz`, `.tgz`, `.tar`, and `.zip`. Extraction
uses the system `tar`; on Windows the bundled bsdtar handles `.zip`. A missing
`tar` should be reported as an updater prerequisite, not treated as a
successful update.

## Evidence

Unit tests:

```text
CARGO_TARGET_DIR=../.cargo-target cargo test --bin pi-port managed_update
6 passed
```

The focused unit tests cover marker validation, artifact path containment,
per-target manifest parsing, rejection of JavaScript binary paths, version
comparison, and stale/live lock behavior.

The isolated fixture runner starts a loopback HTTP server, creates a separate
`releases-v1` root for each case, and runs a copied Rust executable:

```text
python3 tests/reference/managed-self-update.py \
  --rust ../.cargo-target/debug/pi-port \
  --upstream /tmp/pi-v100-tag-current \
  --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --output tests/reference/managed-self-update-report.json
```

The committed report records 9 Rust cases with 52 passing checks and all five
official managed case titles passing through the pinned TypeScript oracle
(`a13d35a742c6ef8462812a28fbe1d8c8b7431c32`). The Rust cases are:

| Case | Checks |
| --- | ---: |
| Staged immutable release, including stale-lock recovery, abandoned staging cleanup, PAX long paths, checksum, smoke test, and atomic activation | 13 |
| Concurrent update rejection | 7 |
| Forced reinstall rejection before fetch | 5 |
| Extraction failure keeps the active release | 6 |
| Downloaded executable verification before activation | 5 |
| Invalid marker fails closed | 4 |
| Windows-style `.zip` artifact extraction through bsdtar | 4 |
| Inherited managed root does not capture another installation | 4 |
| Package directory outside `releases` is not managed | 4 |

The official leg reports 33 cases: 31 passed and 2 blocked TUI cases, matching
the pre-existing reconciliation. The official executable is recorded as
version `1.0.0`, SHA-256
`64abe2cd05b1ebab085934ce8bd31c49e26ac4e2aa658739d8f5100235ebe0a8`.

### Why the five adapter cases remain reported as divergent

The adapter executes a standalone Rust binary against the upstream
JavaScript-managed fixture. The upstream test injects `fetch` through Vitest
and prepares a `node_modules` payload with npm mocks. Those hooks are
process-local and cannot be installed into a spawned Rust process. The fixture
also describes a JavaScript payload, which this updater intentionally refuses.

The adapter rerun after this change is unchanged: **19 verified, 11 divergent,
2 blocked, 1 TS-only**. The five managed titles remain in the divergent set:

- `updates installer-managed Pi through a staged immutable release`
- `rejects a concurrent managed update`
- `rejects forced managed reinstalls`
- `keeps the managed release active when its update fails`
- `keeps npm self-updates non-managed when the managed environment is inherited`

Their original assertions are exercised by the Rust fixtures above, while the
pinned TypeScript source is exercised by the official oracle leg. This is an
adapter limitation, not a missing product behavior for Rust-managed installs.

## Platform limitations

- **Rust releases only.** A JavaScript/npm managed installation is not converted
  to Rust. Such an executable must be updated by its original installer.
- **`tar` is required.** Unix uses the system `tar`; Windows relies on the
  bsdtar shipped with current Windows versions. The tests ran on
  `aarch64-apple-darwin`; Windows activation and bsdtar behavior were exercised
  only at the archive-format level, not on a Windows runner.
- **HTTPS plus manifest SHA-256, not repository signatures.** The manifest is
  trusted from the configured API over HTTPS; the archive integrity check uses
  the manifest hash. No additional signature or transparency layer is added.
- **No automatic rollback after activation.** Failed extraction, verification,
  or activation leaves the previous `current-version` active. Once
  `current-version` has been replaced, a later failure is outside this
  updater's rollback window.
- **External activation pointer.** The updater writes `current-version`; the
  installer/launcher remains responsible for how that pointer is consumed.
- **Single target artifact.** The updater selects `PI_PORT_TARGET`, compiled
  into the binary by `build.rs`. Universal or cross-target bundles are not
  selected automatically.

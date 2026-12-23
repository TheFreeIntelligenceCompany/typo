# Managed Rust self-update

This document covers the installer-managed branch of `pi-port update --self`.
It is separate from the Cargo self-update path and from the upstream
JavaScript/npm managed installer.

The package-command comparison retains the results from its JavaScript-managed
fixture. The Rust distribution checks run separately in
`tests/reference/managed-self-update.py`. The genuine-package results cover
both macOS arm64 and Linux x86-64.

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
   `https://api.github.com/repos/TheFreeIntelligenceCompany/typo/releases/latest`), retrying up to three times. The JSON
   response accepts a GitHub release `tag_name` of `v<semver>` or a custom installer’s `version` field.
3. If the latest version is not newer, print
   `pi-port is already up to date (v<current>)` and stop.
4. Acquire `<root>/update.lock` as a directory. A fresh lock fails with
   `Another managed Pi update is already running.` A lock older than 10
   seconds is stale and is removed. The owner refreshes the lock every 5
   seconds, and removes its own lock on drop.
5. Remove only abandoned `staging/update-*` entries.
6. If `<root>/releases/<latest>` already exists, reuse it only when it is a
   real directory and its `bin/pi-port` (or `bin/pi-port.exe`) is a real file.
   A symlinked release directory or a symlinked executable fails closed with
   `Refusing to reuse managed release <version>: <path> is a symlink`; the
   updater never adopts a payload it did not download and verify in this run.
   A real release is verified with `--version` and activated without
   downloading. A real, symlink-free release that fails that check is not in
   use (`<latest>` is newer than the running release), so it is removed and
   downloaded again.
7. Otherwise create a private `staging/update-*` directory, then fetch a
   release manifest from the first available URL:
   - `<api-base>/<version>/manifest.json` (aggregate)
   - `<api-base>/<version>/pi-port-<version>-<target>.manifest.json`
8. Download the archive to the fixed staging name `staging/update-*/archive`.
   The archive URL, its redirects, and its query string never choose the local
   filename; the extraction format comes from the manifest `archive` name.
   Check the declared SHA-256 and optional size, extract the archive into the
   staging payload, reject symlinks, verify the binary at `bin/pi-port` (or
   `bin/pi-port.exe`), and run it with `--version` before activation.
9. Rename the staged payload to `<root>/releases/<latest>`, then replace
   `<root>/current-version` through a temporary file and rename. If replacing the pointer fails, the previous pointer stays in place. If activation
   fails, remove the newly installed release and leave the previous release
   active.
10. Print `Updated pi-port from <current> to <latest>`.

By default the updater looks for release assets at `https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v<version>/` (populated automatically by `.github/workflows/distribution.yml` and installed by `install.sh` / `install.ps1`). A self-hosted `PI_INSTALLER_API_BASE` uses the existing `<api-base>/<version>/` layout.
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

Supported archive names are `.tar.gz`, `.tgz`, `.tar`, and `.zip`. The
updater picks the extraction mode from this manifest name, never from the
downloaded file or a redirect target, and always writes the download to the
fixed local name `archive` inside its private staging directory. An absolute
`archive` URL is accepted when its final path segment still ends in one of
those suffixes. Extraction uses the system `tar`; on Windows the bundled
bsdtar handles `.zip`. A missing `tar` should be reported as an updater
prerequisite, not treated as a successful update.

## Evidence

Unit tests:

```text
CARGO_TARGET_DIR=../.cargo-target cargo test --bin pi-port managed_update
10 passed
```

The focused unit tests cover marker validation, artifact path containment,
per-target manifest parsing, rejection of JavaScript binary paths, the
manifest-declared archive kind, the fixed staging filename, version comparison,
stale/live lock behavior, and refusal to reuse symlinked releases or
executables.

The isolated fixture runner starts a loopback HTTP server, creates a separate
`releases-v1` root for each case, and runs a copied Rust executable:

```text
python3 tests/reference/managed-self-update.py \
  --rust ../.cargo-target/debug/pi-port \
  --upstream /tmp/pi-v100-tag-current \
  --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --distribution-manifest /path/to/dist/pi-port-0.1.1-<target>.manifest.json \
  --output tests/reference/managed-self-update-report.json
```

`--distribution-manifest` is optional. Without it the runner records a note and
the synthetic cases still run.

The committed report records 14 Rust cases with 99 passing checks and all five
official managed case titles passing through the pinned TypeScript oracle
(`a13d35a742c6ef8462812a28fbe1d8c8b7431c32`). The Rust cases are:

| Case | Checks |
| --- | ---: |
| Staged immutable release, including stale-lock recovery, abandoned staging cleanup, PAX long paths, checksum, smoke test, and atomic activation | 14 |
| Cleanup of abandoned update staging on managed startup | 4 |
| Concurrent update rejection | 7 |
| Forced reinstall rejection before fetch | 5 |
| Extraction failure keeps the active release | 6 |
| Downloaded executable verification before activation | 5 |
| Invalid marker fails closed | 4 |
| Windows-style `.zip` artifact extraction through bsdtar | 4 |
| Inherited managed root does not capture another installation | 4 |
| Package directory outside `releases` is not managed | 4 |
| Download to a fixed staging filename, with an absolute archive URL whose basename differs from the manifest name | 9 |
| Release reuse refuses a symlinked release | 6 |
| Release reuse refuses a symlinked executable | 4 |
| Genuine `scripts/package_distribution.py` archive installed over the 0.1.0 executable | 23 |

The fixed-staging case serves a non-archive payload from
`/releases/9.9.16/real-payload.tgz`, declared in the manifest as an absolute
archive URL. The extraction error must name
`staging/update-*/archive`, so the archive URL demonstrably does not choose the
local filename. The two symlink cases prepare a release directory (or its
executable) as a symlink and require exit status 1, an error naming the symlink,
no manifest/archive download, and an unchanged `current-version`.

### Distribution package leg

The genuine-package leg starts from the real 0.1.0 executable
(sha256 `76486fad3e532908f8544015365485c12653d2ed3d1e9810151ab42eb97537a2`,
as recorded in the report),
serves a GitHub-style `{"tag_name": "v0.1.1"}` latest-version response, then the
matching per-target manifest and the archive byte-for-byte as the packager
wrote them (sha256
`615a86124ad30aa73459eb470370ddf19d100f607a61fe4c9caec2a9928f4056`). It asserts:

- the GitHub v-tag lookup is the first request, the per-target manifest follows
  the aggregate 404, and the archive is fetched after the manifest;
- every file recorded in the distribution manifest exists in the activated
  release with its exact SHA-256 and size, and the release holds no extra files
  (198 files for this package);
- the previous 0.1.0 executable is unchanged and its release stays in place;
- the installed `bin/pi-port` is a real file that reports `0.1.1`;
- `current-version` becomes `0.1.1`, staging is empty, and the update lock is
  released;
- a second launch of the activated executable reports
  `pi-port is already up to date (v0.1.1)`, fetches only the version pointer,
  installs nothing, and leaves `current-version` unchanged.

Build that package from a scratch snapshot so the checked-in crate version
stays `0.1.0`:

```text
rsync -a --exclude .git --exclude target --exclude dist \
  ./ ../DF101-scratch-0.1.1/
# set version = "0.1.1" in ../DF101-scratch-0.1.1/Cargo.toml
cd ../DF101-scratch-0.1.1
CARGO_TARGET_DIR=../.cargo-target cargo build --bin pi-port
python3 scripts/package_distribution.py \
  --binary ../.cargo-target/debug/pi-port \
  --target aarch64-apple-darwin \
  --pinned-coding-agent /tmp/pi-v100-tag-current/packages/coding-agent \
  --pinned-root /tmp/pi-v100-tag-current \
  --out-dir dist --source-root . \
  --source-revision 0ba976ba563c4e4dbfe79e0e119ad8eb1733c05a
```

Both builds share `../.cargo-target`, so the scratch build replaces
`debug/pi-port`; rebuild the worktree binary afterwards before running the
harness. The manifest must match the host target and be newer than the running
version. Supplying an invalid manifest fails the verification run.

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
- **Distribution verification by platform.** The macOS arm64 and Linux x86-64
  gates both installed a scratch 0.1.1 release. Native Windows activation
  remains open. The scratch release was served by a local HTTP fixture.

On Linux x86-64, the 0.1.0 executable at `1bc189c` installed a 198-file
archive built by the project packager from `0ba976b` with its version changed
to 0.1.1. All 23 assertions in the genuine-package case passed, including
installed file hashes and sizes, retention of the original executable, and
a second launch that fetched only the latest-version pointer. The full
Linux driver passed 13 cases. GNU tar on that host skipped the optional
zip extraction check. [Linux distribution test result](../tests/reference/managed-self-update-linux-x86_64.json)

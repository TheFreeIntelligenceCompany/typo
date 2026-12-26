# Distribution and attribution

Independent Rust port of Pi 1.0.0 (upstream credit: Mario Zechner and the
Pi contributors; reference tag `v1.0.0`, pinned commit
`a13d35a742c6ef8462812a28fbe1d8c8b7431c32`). This file covers installable
artifacts, staged docs/examples and notices, and clean-install verification.

The `/changelog` command reads `CHANGELOG.md` from the same package directory
as the bundled docs. A standalone binary without release notes displays
“No changelog entries found.” The archive ships the Rust project's own
release notes as `CHANGELOG.typo.md`.

On interactive startup the compatibility marker in `lastChangelogVersion`
tracks the pinned Pi release (1.0.0). The Rust binary and archive retain
their own version. Fresh installs record the marker silently. Upgrades show
new release notes in regular and fullscreen layouts. Resumed sessions and
noninteractive commands leave the marker alone. Read-only settings allow the
editor to open. The install telemetry preference is stored locally.

## Supported matrix and artifacts

| Target | Runner (native) | Archive | Notes |
| --- | --- | --- | --- |
| `aarch64-apple-darwin` | `macos-15` (ARM64) | `typo-<version>-aarch64-apple-darwin.tar.gz` | Native macOS Apple Silicon |
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` (X64) | `typo-<version>-x86_64-unknown-linux-gnu.tar.gz` | Portable glibc ≥ 2.35 (Ubuntu 22.04+/Debian bookworm+) |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` (ARM64) | `typo-<version>-aarch64-unknown-linux-gnu.tar.gz` | glibc ≥ 2.39 (Ubuntu 24.04+/Debian trixie+) |
| `x86_64-unknown-linux-musl` | `ubuntu-24.04` (X64) | `typo-<version>-x86_64-unknown-linux-musl.tar.gz` | Static Linux X64: Alpine, Homebrew, and glibc older than the gnu build needs |
| `aarch64-unknown-linux-musl` | `ubuntu-24.04-arm` (ARM64) | `typo-<version>-aarch64-unknown-linux-musl.tar.gz` | Static Linux ARM64: Alpine, Homebrew, and glibc older than the gnu build needs |
| `x86_64-pc-windows-msvc` | `windows-2025` (X64) | `typo-<version>-x86_64-pc-windows-msvc.zip` | Native Windows X64 |

Every archive is built on its native runner architecture — no emulation is claimed as native evidence. `.github/workflows/distribution.yml` runs on `freepi-v*` tag pushes and manual `workflow_dispatch`:

1. Builds, tests, packages, and clean-install-verifies each target archive with `.sha256` and `.manifest.json`.
2. Runs `scripts/assemble_release_manifest.py` to generate the aggregate `manifest.json` (`kind: "typo-managed-release"`, consumed by `install.sh`, `install.ps1`, and `typo update --self`) plus `SHA256SUMS.txt`.
3. Runs `scripts/render_homebrew_formula.py` to generate `free-typo-code.rb` from the verified digests (template in `packaging/homebrew/typo-code.rb`).
4. Publishes the `freepi-v<version>` GitHub Release (including `install.sh`, `install.ps1`, `manifest.json`, `SHA256SUMS.txt`, `free-typo-code.rb`, and all target archives), and pushes `Formula/free-typo-code.rb` to `TheFreeIntelligenceCompany/homebrew-tap` automatically when `HOMEBREW_TAP_TOKEN` is configured.
5. Publishes `free-typo-code` to npm automatically via OIDC Trusted Publishing (`publish-npm` job, `id-token: write`, `npm publish --provenance --access public`) once `TheFreeIntelligenceCompany/typo` (`distribution.yml`) is linked under Trusted Publisher on npmjs.com. Existing GitHub Releases can also be published to npm via `workflow_dispatch` with `npm_only_tag=freepi-vX.Y.Z`.
6. `[package.metadata.binstall]` in `Cargo.toml` describes the release archives for `cargo binstall`. `cargo binstall free-typo-code` works only after the crate is published to crates.io.

**Windows coverage:** the `acp_and_mcp_server`, `context_budget` and `features_v2` integration suites use script-based fake `curl` fixtures and run on Unix only.

**Naming:** the Cargo package, npm package, and Homebrew formula are `free-typo-code`, because `typo` belongs to unrelated projects on crates.io and npm. The command, Rust library crate, and release archive names stay `typo`.

The installers and managed updater accept both legacy `v<version>` and current `freepi-v<version>` release tags. When the latest-release response includes `tag_name`, the updater uses that exact tag. A bare semantic-version pin tries legacy `v<version>` first, then `freepi-v<version>` if no manifest is found; a pin containing either tag prefix uses that tag exactly. Custom installer API bases continue to receive the semantic version as their path segment. `cargo binstall free-typo-code` uses the current `freepi-v<version>` release family.

Managed binaries shipped before tag-aware updates, including `v0.1.4`, cannot repair this transition themselves. Rerun the current installer to replace them; the old executable is not retroactively fixed.

Staged layout (the layout `src/package_docs.rs` discovers, `bin/` form):

```
typo-<version>-<target>/
  bin/typo[.exe]         README.md (Pi 1.0.0)   docs/ (Pi 1.0.0, whole)
  examples/ (Pi 1.0.0, whole)                   LICENSE (this project)
  LICENSE.pi (Pi 1.0.0 MIT)                     NOTICE
  LICENSE.get-east-asian-width                  LICENSE.partial-json
  LICENSE.typebox
  README.typo.md (this project)                 CHANGELOG.typo.md
  CHANGELOG.md (Pi 1.0.0 release notes)
```

Payload is copied only from the pinned tag (version-checked `1.0.0` in
`scripts/package_distribution.py`), never a floating checkout. Archives are
reproducible: sorted entries, pinned timestamps/owners, so re-packaging the
same binary and payload yields the same SHA-256.

## Commands

```sh
cargo build --locked --release
python3 scripts/package_distribution.py --binary target/release/typo \
  --target aarch64-apple-darwin \
  --pinned-coding-agent /tmp/pi-v100-tag-current/packages/coding-agent \
  --pinned-root /tmp/pi-v100-tag-current --out-dir dist \
  --source-revision "$(git rev-parse HEAD)"
python3 scripts/verify_installed.py dist/typo-*-aarch64-apple-darwin.tar.gz \
  --reference /tmp/pi-v100-darwin-reference/pi/pi
python3 benchmarks/verify_release.py /tmp/pi-v100-darwin-reference/pi/pi \
  target/release/typo --candidate-revision "$(git rev-parse HEAD)" --strict
python3 -m unittest scripts.test_package_distribution benchmarks.test_verify_release
python3 scripts/test_distribution_pipeline.py
```

`scripts/test_distribution_pipeline.py` installs the built binary with
`install.sh` and updates it with `typo update --self`. It needs
`target/release/typo` or `target/debug/typo`; `distribution.yml` runs it after
the native release build on macOS and Linux.

`scripts/verify_installed.py` extracts to a fresh directory and, from the
installed artifact alone, checks: archive hash against `.sha256` and every
file hash against the manifest; `LICENSE`/`LICENSE.pi`/`NOTICE` ownership;
every prompt-advertised path exists on disk; `--version` and `--help`;
`bin/` path discovery; the system-prompt docs section and token estimate
(Pi heuristic, ceil UTF-16 units / 4); login help; standalone executable-relative
paths; and, with `--reference`, byte equality of the docs section and
normalized full prompt plus token equality against Pi 1.0.0 pointed at the
same staged package.

## Intentional observable differences

1. **Version string.** Installed `typo --version` prints the crate version;
   Pi 1.0.0 prints `1.0.0`.
2. **Help text.** `typo --help` is this project's own text (`src/help.txt`);
   Pi's help is headed "pi - AI coding assistant…". Command/flag surface is
   compatibility-tested elsewhere.
3. **Product name in prompt.** The system prompt says "operating inside
   Typo," where Pi says "pi,". Prompt comparisons normalize only this and the
   install path.
4. **Standalone binary.** Copied without the archive's files, `typo` uses its
   built-in guide instead of naming doc paths. Set `PI_PACKAGE_DIR` to use
   another installation.
5. **Upstream README placement.** The archive's `README.md` is Pi 1.0.0's
   (the prompt-advertised path); this project's README ships as
   `README.typo.md`. Ownership is stated in `NOTICE`.

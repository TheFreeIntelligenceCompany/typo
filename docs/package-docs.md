# Packaged documentation — shipping Pi 1.0.0 docs/examples with pi-port

Independent Rust port of Pi 1.0.0 (upstream credit: Mario Zechner and the
Pi contributors; reference tag `v1.0.0`). This file owns the packaged-docs
deliverable: how the release archive ships the pinned documentation so the
default system prompt points at real local files. It is a proposal for the
release lane, not an artifact gate — the multi-platform archive matrix,
signing, and upload stay with the release/platform lanes.

Base for this note: `d7255f7803da8ff4879358257d65eb878f119469`.

## What the binary already does (integrated at the base)

`src/package_docs.rs` mirrors upstream `config.ts` `getPackageDir()`:

1. `PI_PACKAGE_DIR` (non-empty, home-expanded, made absolute) wins and is
   trusted as-is, exactly like upstream.
2. Otherwise the executable's directory, or its parent when the binary is
   under `bin/`, is used if it contains `README.md`, `docs/`, and
   `examples/`.
3. Otherwise the prompt and provider login help fall back to the pinned
   online docs (`https://github.com/earendil-works/pi/tree/v1.0.0/...`).

One deliberate divergence: standalone Pi (Bun) emits its own directory's
paths even when no docs exist there — verified against the reference
binary copied alone, it points at a nonexistent `README.md`. The Rust
fallback avoids dangling paths; upstream parity resumes as soon as docs
are installed or `PI_PACKAGE_DIR` is set.

## Verification (new, executable level)

`tests/reference/package-docs.py <pi-1.0.0> <pi-port>` stages a synthetic
package and captures each binary's saved system message — no provider or
network (unreachable loopback, retries disabled):

```sh
python3 tests/reference/package-docs.py /path/to/pi-v1.0.0 target/debug/pi-port
```

Measured on macOS arm64 against the official binary and a debug build at
the base revision (token = ceil(UTF-16 units / 4), Pi's heuristic):

| Case | Pi tokens | Rust tokens | Normalized |
| --- | ---: | ---: | ---: |
| `PI_PACKAGE_DIR` override (shared path) | 709 | 710 | 654 = 654 |
| Rust colocated (binary beside docs) | — | 716 | docs match |
| Rust `bin/` layout | — | 713 | docs match |
| Pi colocated (installed `/tmp/.../pi`) | 684 | — | docs match |
| Rust standalone (online fallback) | — | 419 | fallback text |

Raw counts differ only by the `pi-port`/`pi` preamble (5 chars) and path
or cwd length; after normalizing those, matched layouts are token-equal
and the docs sections are byte-equal. Login help matches exactly under
the override and uses the pinned online `providers.md`/`models.md` URLs
standalone. The final published archives must rerun this fixture against
their staged trees (paths inside the archive, not a synthetic package).

## Existing release packaging (inspected)

- `.github/workflows/platform-matrix.yml` only tests and builds; it
  uploads no artifacts. No `cargo-dist`, tarball, or installer config
  exists, and `Cargo.toml` has no `repository`/`homepage` metadata.
- The reference Pi 1.0.0 standalone dist ships beside the binary:
  `README.md`, `CHANGELOG.md`, `package.json`, `docs/`, `examples/`,
  `theme/`, `assets/`, `export-html/`, `photon_rs_bg.wasm`. The Rust
  binary embeds its themes/export assets, so only the docs payload below
  needs to be colocated for prompt parity.
- Upstream `copy-binary-assets` (`package.json`) is the model: it copies
  `README.md`, `docs/`, and `examples/` next to the compiled binary. The
  pinned source tree matches the reference dist byte-for-byte here
  (`diff -qr` on `docs/`, `examples/`, and `README.md`: no differences).

## Proposal: stage the pinned payload next to the binary

Source of truth is the pinned tag, never a floating checkout:

```sh
# In the release job, after `cargo build --locked --release`:
PIN=/path/to/pi-v1.0.0/packages/coding-agent   # tag v1.0.0, version-checked
test "$(node -p "require('$PIN/package.json').version")" = "1.0.0"
ARCHIVE=pi-port-<version>-<target>              # naming owned by release lane
mkdir -p "$ARCHIVE/bin" "$ARCHIVE/docs" "$ARCHIVE/examples"
cp target/release/pi-port "$ARCHIVE/bin/"       # bin/ layout, verified above
cp "$PIN/README.md" "$ARCHIVE/README.md"        # exact prompt-advertised path
cp -R "$PIN/docs/." "$ARCHIVE/docs/"
cp -R "$PIN/examples/." "$ARCHIVE/examples/"
cp LICENSE "$ARCHIVE/LICENSE"                   # this project (dennisonbertram)
cp "$PIN/../../LICENSE" "$ARCHIVE/LICENSE.pi"   # Pi 1.0.0 MIT (Mario Zechner)
cat > "$ARCHIVE/NOTICE" <<'EOF'
pi-port is an independent Rust project owned by dennisonbertram.
The README.md, docs/, and examples/ files in this archive are
from Pi 1.0.0 (MIT, Mario Zechner and the Pi contributors):
https://github.com/earendil-works/pi/tree/v1.0.0
EOF
python3 tests/reference/package-docs.py /path/to/pi-v1.0.0 "$ARCHIVE/bin/pi-port"
```

Payload size at the pin: `docs/` 45 files / ~2.8 MiB (includes
`images/*.png` and `docs.json`), `examples/` 142 files / ~1.3 MiB,
`README.md` ~2.4 KiB. Ship them whole — the prompt advertises individual
files (`docs/extensions.md`, `examples/extensions/`, …), so pruning
breaks advertised paths. Keep the upstream README at the exact
prompt-advertised `<package>/README.md` (what Pi ships and what the model
is told to read); if the project's own README is included, name it
 distinctly (e.g. `README.pi-port.md`). Do not overwrite the upstream
README with project branding: the prompt path must resolve to the Pi
documentation the model expects. Attribution in `NOTICE` should then
refer to `docs/`, `examples/`, and `README.md` by those shipped names.

A `cargo install` (no archive) keeps the online fallback; document that
in the release notes rather than embedding docs in the binary, which
would change prompt token counts versus Pi.

## Left to the release lane

- Running the staging above per target (macOS/Linux/Windows archive
  layouts, `.exe` name, signing/notarization, upload, checksums).
- Rerunning `tests/reference/package-docs.py` against each published
  archive's binary in place, plus the benchmark/attribution rerun matrix
  in [RELEASE_AUDIT.md](../RELEASE_AUDIT.md).
- Deciding the archive name/version string (binary `--version` is the
  crate version `0.1.0`, not `1.0.0` — a known observable difference to
  confirm as intended before release claims).

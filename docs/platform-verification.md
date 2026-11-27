# Platform verification

Independent Rust port of Pi 1.0.0 (upstream credit: Mario Zechner and the Pi
contributors; reference tag `v1.0.0`). This file owns item 4 of the parity
plan: native platforms and migrations. It records what was actually run,
where, and whether the run was native or emulated. Historical results from
`HANDOFF.md` are labelled as such and are not re-claimed as fresh evidence.

Base for this run: `ce40c7680b04102d40ee7406d6f05d185101a961`.

## Host and tool inventory (this run)

| Host / route | OS / arch | Native? | Status this run |
|---|---|---|---|
| This Mac (M1 Pro) | macOS 26.6.2, arm64 | Native | Ran (see below) |
| instabox templates | Linux x86_64 only (`ci`, `minimal`, `agent-browser`, …) | Native if created | Not run: sandbox refused `instabox create` |
| instabox `macos` template | macOS arm64, paid 24 h Mac lease | Native | Not provisioned (paid host) |
| Colima/Docker on this Mac | Linux arm64 VM (would be native) | Native if started | Not run: sandbox refused Colima config write |
| Windows host | Windows x86-64 | Native | Unavailable; no host, no Wine |
| Windows GNU cross-check | Compile on macOS | Cross-compilation only | Blocked: no MinGW linker |

Local tools observed: Rust/Cargo 1.92.0, Node v24.21.0, Python 3.14.7,
ripgrep, and `gh`.
Installed Rust targets: `aarch64-apple-darwin`, `x86_64-pc-windows-gnu`,
`x86_64-pc-windows-gnullvm`, `x86_64-pc-windows-msvc`. No CI existed in the
repo before this change; `.github/workflows/platform-matrix.yml` is new.

Disk constraint: the coordinator-owned shared Cargo cache is read-only from
this worktree's sandbox, so local builds used a scratch target under `/tmp`
with `CARGO_PROFILE_DEV_DEBUG=0`. No `cargo clean` was run and no cache
files were deleted.

## Fresh evidence (this run)

### macOS arm64, native

Command (scratch target because the shared cache is read-only here):

```sh
CARGO_TARGET_DIR=/tmp/pi-target CARGO_INCREMENTAL=0 \
  CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --no-fail-fast
```

Result: 670 passed, 43 failed, 2 ignored (live OpenRouter, opt-in).

- Unit tests (`src/main.rs`): 208 passed.
- `agent` 2, `arguments` 90, `auth_command` 10, `events` 116,
  `mcp_login` 3, `packages` 9, `resources` 66, `rpc` 133, `sessions` 30,
  plus 2 passing tests in `terminal`.
- All 43 failures are one environmental cause: the sandbox denies PTY
  allocation. Each failing fixture dies in Python at `pty.openpty()` with
  `OSError: out of pty devices`, reproduced directly outside the test suite;
  `sysctl kern.tty.ptmx_max` reports 511, so the host is not out of PTYs.
  Affected targets: `terminal` (41 of 43), `package_config` (1 of 2),
  `llama_router` (1 of 1). These tests passed on this platform in the
  `HANDOFF.md` history and must be re-run outside the sandbox to count as a
  gate; the CI matrix runs them on a native `macos-15` runner.

Reference sanity: `/tmp/pi-v100-darwin-reference/pi/pi --version` prints
`1.0.0`; the locally built `pi-port --version` prints `0.1.0` (crate
version, expected).

### Linux x86-64 and Linux arm64

Not executed this run. Exact blockers:

- `instabox create` fails in this sandbox:
  `chmod /Users/dennison/.config/instabox: operation not permitted`.
  Read-only instabox calls (`ls`, `templates`, `exec` to already-running
  boxes) work, and all Linux templates are `x86_64`; there is no arm64
  Linux template. Already-running boxes belong to other work and were not
  used.
- `colima start` fails in this sandbox:
  `error writing yaml file: open /Users/dennison/.colima/default/colima.yaml:
  operation not permitted`. Colima is not running, so Docker is down.

Historical (not fresh) evidence in `HANDOFF.md`: Linux arm64 and Linux
x86-64 Cargo suites passed at `0f49246`/`076d0ee` in a Debian Bookworm
container; the x86-64 binaries there were cross-built and run under QEMU
user emulation, so that x86-64 result is emulated, not native.

Repeatable native plan (also encoded in CI):

```sh
# Native Linux arm64 host or ubuntu-24.04-arm runner:
cargo test --locked --no-fail-fast

# Native Linux x86-64 host or ubuntu-24.04 runner:
cargo test --locked --no-fail-fast
```

On an instabox box: create a `ci` sandbox, `instabox push` this worktree,
then run the command above and `instabox rm` the box. Record the box arch
from `uname -m` in the result; `x86_64` output is the native proof.

### Windows x86-64

Native run unavailable: no Windows host in this environment and Wine is
not installed (`ls /opt/homebrew/bin/wine*` finds nothing). The historical
Wine result in `HANDOFF.md` (193 unit tests at `a26a0b2`, emulated) is not
a native result.

Cross-compile check attempted and blocked:

```sh
cargo check --locked --target x86_64-pc-windows-gnu
# error occurred in cc-rs: failed to find tool
# "x86_64-w64-mingw32-gcc": No such file or directory
```

The `windows-gnu-cross-check` CI job installs `gcc-mingw-w64-x86-64` and
runs exactly this check on a Linux runner; treat it as compile-only
coverage, never as a native Windows pass.

#### Prioritized native-Windows checklist

Run on a real Windows terminal (record terminal and shell), in this order:

1. Session, prompt, and credential migration: start the Rust CLI with a
   legacy profile (JSONL directly under the agent dir, legacy `commands/`,
   legacy auth sources) and compare against Pi 1.0.0 behaviour, including
   the known upstream Windows quirk where the session migration constructs
   an invalid destination and leaves the original transcript in place.
   The existing session and resource integration suites are Unix-only.
   Reproduce those migration checks on Windows and use `cargo test --locked
   --test auth_command` for the portable auth command cases.
2. Legacy extension-directory acknowledgment: interactive single-key
   prompt; verify terminal input flags after exit.
3. Shell: Git Bash discovery, `shellPath` override, PowerShell tool,
   cancellation of a running command, exit-code reporting.
4. Drive and UNC paths: `C:` relative paths, rooted `\path`, `\\server\share`,
   repeated separators, `file://` URLs (unit tests exist under
   `#[cfg(windows)]` in `src/path_input.rs` and `src/session.rs`; they only
   execute on Windows).
5. Ctrl+C, resize, and paste in the interactive editor; terminal
   restoration after exit and after a foreground command.
6. RPC mode end to end (`get_state`, prompt, abort) as the non-PTY control.

## CI matrix

`.github/workflows/platform-matrix.yml` runs `cargo test --locked
--no-fail-fast` natively on `macos-15` (arm64), `ubuntu-24.04-arm` (Linux
arm64), `ubuntu-24.04` (Linux x86-64), and `windows-2025`, with ripgrep
on macOS and Linux and Node 24 for fixtures. It verifies each runner's
architecture, builds and runs the release executable, and checks the Windows
GNU target separately. The workflow runs on demand with
`gh workflow run platform-matrix.yml --ref main`.

At revision `59682c2`, all three Unix jobs passed 713 tests each, including
43 terminal tests, and skipped the two opt-in live tests. Each job built the
release executable and ran its version command. Native Windows passed the
legacy credential consolidation test but failed the competing session import
and config CLI diagnostics tests. Its release build was skipped. The separate
Windows GNU compilation check passed. [Native workflow run](https://github.com/dennisonbertram/pi-port/actions/runs/46040323780)

## Remaining gaps

- Fix both Windows failures and rerun the native matrix on the integrated revision.
- Run the Windows interactive checklist above, including Ctrl+C, paste, resize,
  and terminal restoration. The Unix PTY tests exercise different operating systems.
- Verify the final release artifacts and run the provider and performance checks
  listed in the handoff.

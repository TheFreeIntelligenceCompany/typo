# Platform verification

## Native fixes and installable artifacts at `08c9d2f`

The complete Rust suite passed on all four native runners. Windows x86-64 passed 826 tests with 16 ignored. Linux x86-64 and arm64 each passed 1,400 with 17 ignored, including mandatory Xvfb and Weston clipboard acceptance. macOS arm64 passed 1,380 with 16 ignored. The distribution workflow built and verified a clean installation from each of the four archives and uploaded them with their checksums and manifests. [Platform matrix](https://github.com/dennisonbertram/pi-port/actions/runs/46162639502) · [All four packaged artifacts](https://github.com/dennisonbertram/pi-port/actions/runs/46162691931)

## Native GitHub runners at `5031a56`

On November 28, the full Rust suite passed on Linux x86-64 (1,399 passed, 17 ignored), Linux arm64 (1,399 passed, 17 ignored), and macOS arm64 (1,379 passed, 16 ignored). All three native jobs built the release binary and verified the first-use search downloads and offline cache reuse. The Windows GNU cross-compile also passed. [Platform matrix](https://github.com/dennisonbertram/pi-port/actions/runs/46161918429)

Native Windows x86-64 reported 818 passed, six failed, and 16 ignored across all test executables. The six failures covered footer path spelling and separators, the platform clipboard shortcut, the executable path in a release manifest, the directory handle used to age a test lock, and the Windows path decoded from a file URL. Both the platform and distribution workflows reproduced all six. Commit `08c9d2f` addresses these failures and adds drive-letter and UNC regressions. The Linux jobs on this revision also require the X11 and Wayland fixture dependencies so that missing displays cannot silently skip clipboard acceptance. [Original Windows job](https://github.com/dennisonbertram/pi-port/actions/runs/46161918429/job/141030903622) · [Follow-up matrix](https://github.com/dennisonbertram/pi-port/actions/runs/46162639502) · [Follow-up packages](https://github.com/dennisonbertram/pi-port/actions/runs/46162691931)

Independent Rust port of Pi 1.0.0 (upstream credit: Mario Zechner and the Pi
contributors; reference tag `v1.0.0`). This file owns item 4 of the parity
plan: native platforms and migrations. It records what was actually run,
where, and whether the run was native or emulated. Historical results from
`HANDOFF.md` are labelled as such and are not re-claimed as fresh evidence.

The Windows ConPTY run on the same revision completed 76 checks with zero failures and no semantic differences from the pinned official binary. It exercised regular and fullscreen input, paste, resize, cancellation, editor handoff, and console mode restoration. The session and prompt migration driver passed all 31 official and 32 Rust assertions (one Rust-specific diagnostic). All 11 credential migration cases matched. The remaining manual check covers a physical keyboard, clipboard paste and window drag-resize in Windows Terminal. [Native console and migration run](https://github.com/dennisonbertram/pi-port/actions/runs/46161992873)

The distribution workflow on this revision built and verified clean installs on Linux x86-64, Linux arm64, and macOS arm64. The Windows artifact was blocked by the six unit failures above. [Distribution jobs](https://github.com/dennisonbertram/pi-port/actions/runs/46161992762)

## Managed update and MCP integration at `1bc189c`

On macOS arm64 the full default Rust suite passed 1,367 tests. On native Linux x86-64 and Linux arm64 it passed 1,368 on each. All three runs ignored 16 tests.

The macOS managed-update checks passed 13 Rust fixture cases and five original managed-update assertions. Linux x86-64 installed and ran a genuine 198-file package through a controlled HTTP endpoint. The six live MCP catalog comparisons and eight replacement comparisons passed on macOS. Four upstream-suite drivers reproduced their recorded outcomes across 100 reviewed literal cases. Native Windows verification and the two MCP registry differences documented in the catalog report remain open. [Linux package result](../tests/reference/managed-self-update-linux-x86_64.json) · [MCP catalog behavior](mcp-catalog-visibility.md)

At `a111fe3` the tool path suite passed all 13 pinned cases on macOS arm64. The native CLI and the public extension tool factories also passed the same behavioral probes on Linux x86-64 with the integrated SDK change. The checks include both letter cases of the macOS screenshot suffix, Unicode normalization on a case-sensitive Linux filesystem, percent-encoded file URLs, a file URL as the base directory, and rejection of an encoded path separator. [Tool path comparison](../tests/reference/tool-path-suite.py)

## Native test and release checks at `4d65113`

The full default Rust suite passed on native Linux x86-64 and Linux arm64 at `4d65113` (1,354 passed on each) and on native macOS arm64 at `fb8038b` (1,353 passed). Each run ignored 16 tests. The difference between those revisions is limited to three documentation and coverage files. Native Windows verification remains open.

On Linux x86-64, the clean install verified all manifest file hashes, attribution, the installed documentation and the full normalized system prompt. Both CLIs reported an estimated 644 tokens for the normalized prompt. The archive SHA-256 was `a74301fdee9c2ac3cf316c43f2fbf7b3e12f20943e1b756b6e7dd61d170095a3`. The strict artifact check passed with one version warning. The Rust project reports `0.1.0` and the reference reports `1.0.0`. The coordinator verified the source SHA on GitHub separately from the isolated benchmark VM. [Artifact report](../benchmarks/results/linux-x86_64-4d65113-artifacts.json)

| Linux x86-64 workload | Official Pi median | Rust median | Official peak RSS median | Rust peak RSS median |
|---|---:|---:|---:|---:|
| Version | 326.39 ms | 2.23 ms | 129.94 MiB | 5.92 MiB |
| HTML export | 336.82 ms | 6.12 ms | 137.23 MiB | 10.86 MiB |
| RPC startup and state | 418.98 ms | 7.43 ms | 134.53 MiB | 14.50 MiB |
| Resume and read 20,000 messages | 490.84 ms | 149.70 ms | 171.18 MiB | 99.45 MiB |
| Loopback read-tool turn | 473.33 ms | 24.01 ms | 136.31 MiB | 13.18 MiB |

These measurements use the extracted executable, 11 samples for small workloads and five for heavy workloads. The tool turn uses a local provider. All five workload correctness checks passed. [Raw samples and binary hashes](../benchmarks/results/linux-x86_64-4d65113.json)

## Terminal rendering verification at `31f588e`

All 68 reviewed upstream suites passed together on macOS arm64, covering 1,754 literal cases. An earlier run at `2e91270` saw the official CLI return an empty key once for the shell-command credential fixture. That case passed on its own, the repeated 87-case registry suite passed, and the complete run at `31f588e` passed.

The default Rust suite passed 1,174 tests on macOS arm64 at `31f588e` and 1,175 on Linux arm64 at `fb6403b`, with 14 ignored on each. Only documentation and the named-theme comparison changed between those revisions. All 82 mock dogfood checks passed at `fb6403b`. In a real macOS PTY with `NO_COLOR=1`, both executables rendered the dark user-message foreground as RGB (222, 224, 225) and the light foreground as (59, 63, 65). [Named-theme comparison](../tests/reference/named-theme-parity.py)

## Native arm64 and provider verification at `bbe205e`

The complete default Rust suite passed on macOS arm64 (1,170 tests) and Linux arm64 (1,171 tests), with 14 ignored on each. The separate live OpenRouter run passed both tests for text, streamed tool use and resumed sessions. All 68 reviewed upstream suites passed together on macOS, covering 1,754 literal cases in that run. The broader ledger records 2,023 of 5,044 cases reviewed.

The x86-64 Windows GNU/LLVM executable cross-built at the same revision. GitHub declined to allocate a native Windows runner because of the repository's Actions budget. The native console and migration checks remain open. [Windows ConPTY run](https://github.com/dennisonbertram/pi-port/actions/runs/46132629759)

## Native Linux x86-64 verification at `2ec1970`

On November 28, the complete default Rust suite passed **1,157 tests** and ignored 12 on an Instabox Ubuntu 24.04.5 x86-64 VM. The run used Rust 1.99.0, Node 24.11.1, ripgrep 14.1.0 and fd 10.4.2. Run `cargo test --locked --no-fail-fast -- --test-threads=3` from this revision. At the preceding revision, the SSH session exposed two PTY test fixtures that expected a local 10 ms Escape timeout. The updated fixtures exercise that local timing independently of the host's SSH environment. The CLI still uses Pi's 100 ms SSH default.

The release build was packaged, extracted, compared byte-for-byte with the built executable and checked with `benchmarks/verify_release.py --strict`. The archive includes the Pi and port licenses, notice, documentation and examples. The installed executable reported version `0.1.0`. Its SHA-256 was `229a89d9dddd7b2009c369625ed2cb78ba719a780297bbd9e8f6fb703ae20be3`. The coordinator verified the full revision through the GitHub API from the authenticated host. The isolated benchmark machine had no access to the private GitHub repository.

| Linux x86-64 workload | Official Pi median | Rust median | Official peak RSS median | Rust peak RSS median |
|---|---:|---:|---:|---:|
| Version | 320.83 ms | 1.74 ms | 130.10 MiB | 5.84 MiB |
| HTML export | 321.27 ms | 5.97 ms | 137.48 MiB | 11.10 MiB |
| RPC startup and state | 379.23 ms | 6.33 ms | 134.46 MiB | 14.31 MiB |
| Resume and read 20,000 messages | 435.61 ms | 124.49 ms | 175.21 MiB | 99.54 MiB |
| Loopback read-tool turn | 400.94 ms | 16.34 ms | 141.02 MiB | 12.88 MiB |

The benchmark alternates executable order and uses 11 timing samples for each small workload and five for each heavy workload. Peak RSS is measured separately. The release gate found no correctness failures in these workloads. The loopback tool turn measures harness overhead with a local provider. [Raw samples, revision and binary hashes](../benchmarks/results/linux-x86_64-2ec1970.json)

The extracted `2ec1970` package passed the 87 registry cases and 33 plan-mode cases against the official executable, plus the live-editor and managed-search gates. Its archive SHA-256 was `4c198afdb2fba6673a6908576389fdec55ae4e6187ffe49a150b20978b66f79d`.

At `7bfe479`, official Pi 1.0.0 and the Rust release executable both passed all three managed-search phases on this VM. Both installed ripgrep 16.0.0 and fd 10.5.2 and reused them offline. Both also passed the live-editor comparison in regular and fullscreen modes. The complete default Rust suite at that revision passed on macOS arm64 (1,156 tests) and Linux arm64 (1,157), each with 12 ignored. The Windows x86-64 executable cross-built at `2ec1970`. Native Windows verification on the integrated revision remains open.

## Historical platform inventory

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

#### First native Windows job and follow-up fixes

The first native run (GitHub run `46040323780`, job `140646135569`,
`windows-2025`, starting from `d7255f7`) ran `cargo test --locked
--no-fail-fast` and failed two targets; all other targets passed:

- `session::discovery_tests::competing_import_preserves_existing_file_and_checks_the_next_destination`
  panicked with `Os { code: 5, kind: PermissionDenied }` from
  `Session::import`. The import publishes with a hard link as a
  no-clobber claim; Windows reports an existing destination with
  `ERROR_ACCESS_DENIED` (5) where Unix reports `AlreadyExists`.
  `Session::copy_import` now treats a destination that appeared during
  the import as a collision (`Ok(None)`, try the next suffix) regardless
  of the raw kind, and only propagates the error when no destination
  exists. The test now reports the source, directory, attempted targets,
  directory listing, and raw error on failure.
- `package_config::config_help_and_errors_follow_the_subcommand_parser`
  failed an assertion with no case context. Only the
  `config -l --approve -na` case reaches resource loading; it expected
  `Project is not trusted.` but the agent directory could not be
  resolved. `resources::agent_dir()` required `$HOME`, which the native
  PowerShell runner does not set. Home lookup now preserves explicit
  precedence — `PI_CODING_AGENT_DIR` (with `~` expansion), then a
  non-empty `$HOME`, then the platform home (`std::env::home_dir()`,
  which resolves `USERPROFILE`/`HOMEDRIVE`+`HOMEPATH` on Windows and the
  passwd entry on Unix) — via `path_input::home_dir()`. The same helper
  now backs `~` expansion and the default `~/.agents` roots in
  `path_input`, `resources`, `resource_paths`, `editor_completion`,
  `mcp::stdio`, `package_config`, `interactive::startup`, and `search`.
  The CLI test now reports args, status, stdout, stderr, and the
  `HOME`/`USERPROFILE`/`PI_CODING_AGENT_DIR` values for whichever case
  fails.

Migration overlap: `agent_dir()` is the shared entry point for the
startup migrations, so the home fix also unblocks them when `HOME` is
absent on Windows: legacy sessions directly under the agent directory
(`session::migrate_agent_root_sessions`), legacy `commands/` →
`prompts/` and managed `tools/` → `bin/` (`resources`), legacy
credential consolidation (`legacy_auth`), empty `auth.json`
initialisation, and the default per-project session directory
(`Session::default_directory`). Behaviour is otherwise unchanged: the
session migration retains its deliberate Windows quirk (it creates the
per-project sessions directory but leaves the original transcript in
place, matching Pi 1.0.0 under Windows path handling), and Unix and
explicit-environment results are preserved. The Windows workflow runs
`tests/reference/session-storage.py` against both release executables
with an isolated profile. It checks session ID and parent linkage, reopening,
legacy root files and collisions, global and project prompt migration, and
notice ordering and streams in text, JSON and RPC modes.

Still interactive-only on Windows (not covered by the non-interactive
CI runner, which has no terminal): the legacy extension-directory
single-key acknowledgment and terminal-flag restoration after it, the
`config` resource TUI success path (CI covers only its help/parser/
trust-error paths), and shell cancellation from an interactive session.
These remain open until a person runs the checklist below in a real
Windows terminal and records the terminal and shell used. The separate
ConPTY workflow (`windows-conpty.yml`, below) now drives the interactive
editor's startup, typing, paste, resize, Ctrl+C, and console-mode
restoration against `pi-port.exe`. It does not replace the physical
keyboard, clipboard, window-drag, or foreground-shell checks.

#### Prioritized native-Windows checklist

Run on a real Windows terminal (record terminal and shell), in this order:

1. Session, prompt, and credential migration: start the Rust CLI with a
   legacy profile (JSONL directly under the agent dir, legacy `commands/`,
   legacy auth sources) and compare against Pi 1.0.0 behaviour, including
   the known upstream Windows quirk where the session migration constructs
   an invalid destination and leaves the original transcript in place.
   Use the session and prompt differential in the Windows workflow and
   `cargo test --locked --test auth_command` for the portable auth command cases.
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

`.github/workflows/windows-conpty.yml` is a separate manual gate that runs
the native Windows ConPTY driver and session storage differential. It runs separately from the matrix. See
"Native Windows ConPTY driver" below for its coverage and dispatch command.

At revision `59682c2`, all three Unix jobs passed 713 tests each, including
43 terminal tests, and skipped the two opt-in live tests. Each job built the
release executable and ran its version command. Native Windows passed the
legacy credential consolidation test but failed the competing session import
and config CLI diagnostics tests. Its release build was skipped. The separate
Windows GNU compilation check passed. [Native workflow run](https://github.com/dennisonbertram/pi-port/actions/runs/46040323780)

## Remaining gaps

- Verify both Windows fixes by rerunning the native matrix on the integrated revision.
- Run the Windows interactive checklist above, including physical-console
  Ctrl+C, clipboard paste, window-drag resize, and terminal restoration.
  The Unix PTY tests exercise different operating systems; the ConPTY driver
  covers the console API path but not physical input devices.
- Verify the final release artifacts and run the provider and performance checks
  listed in the handoff.

## Windows assignment follow-up (74acea4 base)

Host this run: macOS 26.6.2 arm64 (M1 Pro), shell `/bin/zsh`, Rust 1.92.0.
Reference: `/tmp/pi-v100-darwin-reference/pi/pi --version` prints `1.0.0`;
pinned source `/tmp/pi-v100-tag-current`. No native Windows host was
available in this worktree and no remote dispatch was performed; the
coordinator owns native CI and live credentials.

CI run `46045179417` (head `b9edcc3`, dispatched before `74acea4`)
ended `cancelled`: the Windows x86-64, Linux x86-64, and Linux arm64
jobs were cancelled before completing, the Windows GNU cross-check
passed, and the macOS job failed to compile the test binary. That
macOS failure is reproduced at the `74acea4` base and fixed here:

- `path_input::tests::home_lookup_prefers_explicit_home_and_falls_back_to_the_platform_home`
  moved `fallback` twice (`E0382`); the final assertion now clones.
- `agent::run_parallel` inferred the element type of
  `deferred_sequential` only from a later push (`E0282` with Rust
  1.92); the `VecDeque<NestedToolRequest>` type is now explicit.
  Both errors blocked every platform's test build, not only Windows.

Reproducible Windows coverage that no longer needs a Windows runner:

- `windows_file_url` and the session verbatim-cwd strip
  (`canonical_windows_cwd`) are now pure helpers exercised under
  `#[cfg(any(windows, test))]`. Their drive, `C|` pipe, percent-decoded,
  UNC host, and `\\?\` / `\\?\UNC\` cases run on macOS and Linux.
- `windows_shell_paths_match_upstream_conversion_table` mirrors the
  upstream `normalizeWindowsShellPath` table in
  `packages/coding-agent/test/paths.test.ts`, including unchanged
  forms (`C:/`, `C:\`, `//server/share`, `/tmp/file`, `/ab/work`).
- `git_bash_candidates_follow_upstream_search_order` pins the
  ProgramFiles → ProgramFiles(x86) Git Bash search order and the
  empty-value skip from upstream `getShellConfig`.

Checks run (shared warm target, no cold build):
`cargo test --locked --bin pi-port` — 219 passed on macOS arm64.
The filtered Windows set (7 tests above plus shell-drive, home, and
legacy-WSL cases) passes. Native Windows, interactive Ctrl+C / paste /
resize / restoration, extension acknowledgment in a real terminal, and
final-artifact benchmarks remain outstanding and require the
coordinator's Windows host and final artifacts; they are not claimed
here.

## Native Windows ConPTY driver (this assignment)

Host this run: macOS 26.6.2 arm64 (M1 Pro), shell `/bin/zsh`, Python 3.14.7,
Rust/Cargo 1.92.0. Base revision: `2f360a4`. No native Windows host was
available in this worktree (no Windows machine, no Wine), and the coordinator
owns CI dispatch. Nothing below is claimed as a native Windows pass.

Added files:

- `tests/windows/conpty_driver.py` — creates a Windows pseudoconsole with
  `CreatePseudoConsole`, starts a small Python probe on it with
  `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`, and drives the real `pi-port.exe`
  through that console. Input is injected as synthesized console key events
  via the probe, because ConPTY's VT input parser consumes bracketed-paste
  markers; resize uses `ResizePseudoConsole` and output is observed from the
  ConPTY pipe. It uses an isolated `HOME`/`USERPROFILE`/
  `PI_CODING_AGENT_DIR`/`TEMP` tree, a loopback fixture provider in
  `models.json`, and `--offline`; no credentials or network are used.
- `tests/windows/console_mode_probe.py` — opens the attached console with
  `CONIN$`/`CONOUT$` so redirected stdio cannot hide the real console handles,
  starts the executable with those console handles, samples `GetConsoleMode`
  before, during, and after the child run,
  and writes an atomic JSON result. It also writes a sidecar marker when the
  input mode first changes, so the driver can wait for the editor's raw-mode
  handshake instead of guessing from screen contents. With `--control`/`--ack`
  it also injects exact characters with `WriteConsoleInputW` (a zero virtual
  key passes the character through conhost's VT input translation), which
  preserves bracketed-paste markers that the ConPTY input parser would drop.
  This makes restoration of console input/output modes directly observable
  after the editor exits.
- `.github/workflows/windows-conpty.yml` — `workflow_dispatch` only,
  `windows-2025`/X64, builds `target/release/pi-port.exe`, runs the driver
  self-test and driver, and uploads the JSON report plus raw ConPTY logs.
  Optional input `reference_path` supplies an official Pi executable for the
  differential comparison.

Scenarios:

- `fullscreen-ctrl-c`: wait for the raw-input handshake and an idle first
  frame, inject `typed-text`, paste 11 lines and check the
  `[paste #1 +11 lines]` marker, resize from 80x24 to 100x31 and
  check for a redraw, press Ctrl+U and check the draft is cleared, press
  Ctrl+C once and check the process survives, then press Ctrl+C twice and
  check a clean exit. Checks alternate-screen enter/leave, bracketed-paste
  enable/disable, cursor show, and input/output console-mode restoration.
- `regular-quit` sends a draft to a real foreground editor through Ctrl+G. The child reads the draft, samples its console handles, and writes an edited draft. The driver checks the returned text and samples the TUI input mode again before clearing the draft and quitting.

The driver also records these as `pending`, never as passes:

- `physical_terminal_manual` — real keyboard, clipboard paste, and
  window-drag resize in Windows Terminal or a console window.
- `interactive_shell_cancellation` covers Escape during a running `!shell` command. The foreground editor check exercises a separate process handoff.
- `official_pi_reference` — only pending when `--reference` is absent. A
  supplied reference must exist and complete both scenarios, otherwise the
  comparison is a failure.

Local, safe verification on the macOS host (no native Windows execution):

```sh
python3 -m py_compile tests/windows/conpty_driver.py tests/windows/console_mode_probe.py
python3 tests/windows/conpty_driver.py --selftest
python3 tests/windows/conpty_driver.py --dry-run --exe target/debug/pi-port.exe
```

Results: `py_compile` passed; self-test 23/23 passed; dry run printed the
planned Rust/reference scenarios and isolated/offline configuration. On a
non-Windows host the actual driver prints a skip unless `--require-windows`
is set, which exits 2; the workflow uses `--require-windows` so a runner
misconfiguration cannot silently skip.

Dispatch the native gate with:

```sh
gh workflow run windows-conpty.yml --ref pi-morph-queue-AUo9Ig/C2
# optional official Pi executable already on the runner:
gh workflow run windows-conpty.yml --ref pi-morph-queue-AUo9Ig/C2 \
  -f reference_path='C:\path\to\pi.exe'
```

The report and raw logs are uploaded as `windows-conpty-report`. Physical
checks remain open until a person records the terminal and shell used.

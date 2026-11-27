# Extensions, packages, and SDK parity — Pi 1.0.0 (assignment 6)

Same fixture package run against official Pi 1.0.0
(`/tmp/pi-v100-darwin-reference/pi/pi`) and the Rust port, base
`74acea4a22954981a0ab93d840508980b963b27d`.

## New reproducible coverage

[extension-package-parity.py](../tests/reference/extension-package-parity.py):

```sh
python3 tests/reference/extension-package-parity.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
# RESULT: PASS
```

One fixture package (`package.json` `pi` manifest + `index.ts` extension
registering a command, a tool, `session_start`/`before_agent_start`/`input`
hooks, one skill, one prompt, one theme) compared across both binaries:
install (user + project scope), `list`, `update --extension`, `remove`,
settings.json contents, RPC `get_commands` discovery, trust gating
(`--approve` loads project package, `--no-approve` does not), extension
command execution, hook log, saved-session entry types after the command's
custom message, and errors (missing install path, removing an uninstalled
package, malformed package manifest, extension that throws on load).

## Fixes from this differential

| Divergence | Pi 1.0.0 | Rust before | Fix |
| --- | --- | --- | --- |
| Install missing-path error | `Error: Path does not exist: …` | bare message | [cli.rs](../src/packages/cli.rs) prefixes thrown install errors with `Error: ` (remove's no-match stays bare, as in Pi) |
| Extension load failure | `Error: Failed to load extension "<path>": Failed to load extension: boom-load` + hint, exit 1 | single prefix, no `Error: ` | [host.cjs:1513](../src/extensions/host.cjs:1513) adds the inner prefix; [extensions.rs](../src/extensions.rs) prefixes host load diagnostics with `Error: ` |
| Base build (rustc 1.92) | — | E0282 at `src/agent.rs:1953` | Annotate `VecDeque::<NestedToolRequest>` |

## Recorded Pi defect (not reproduced)

With a malformed `package.json` in a sibling directory of the working
directory, Pi 1.0.0 crashes in `collectExtensionPackageWarnings` with a Bun
`SyntaxError` stack instead of reporting the extension load failure. The
Rust port reports the load failure cleanly. The differential isolates the
malformed-manifest case so this upstream crash does not mask other cases.

## Public API still needing implementation / not applicable

- **TypeScript SDK** (`createAgentSession`, `AgentSession`, session/model
  managers, stream-option objects in `packages/coding-agent/src/core/sdk.ts`
  and `docs/sdk.md`): Pi's SDK is an in-process TypeScript library. The Rust
  port exposes no TS SDK; observable equivalents are the CLI package
  commands and RPC, covered above and in [packages.rs](../tests/packages.rs).
  TS-only by construction; no Rust implementation planned in this lane.
- **Extension API surface**: the executable B7 inventory is
  [extension-api-surface.md](extension-api-surface.md). Its fixture
  ([extension-api-surface.py](../tests/reference/extension-api-surface.py))
  compares Pi 1.0.0 and the port method by method and event by event. The
  name-level audit this bullet replaces was incomplete: it did not test
  `ctx.compact`, the command-context session actions, six
  `ctx.modelRegistry` methods, native provider objects, `resources_discover`,
  or `ui_prompt_start`/`ui_prompt_end`. String-name provider registration,
  tool/command/flag registration, hook payloads, mutations, and registration
  diagnostics (apart from the native-provider-object case) do match and are
  covered there.
- **Custom rendering** (`renderCall`/`renderResult`, custom editors,
  headers/widgets/dialogs): exercised only by the PTY fixtures in
  [terminal.rs](../tests/terminal.rs). This sandbox has no PTY devices
  (`OSError: out of pty devices`), so no fresh PTY pass was run here; the
  reconciler must re-run `cargo test --locked --test terminal` on a host
  with PTYs.

## Exact checks run (this worktree, macOS, rustc 1.92)

| Command | Result |
| --- | --- |
| `cargo build --locked` | ok after the two base toolchain fixes below |
| `python3 tests/reference/extension-package-parity.py <pi> target/debug/pi-port` | **PASS** |
| `cargo test --locked --test packages` | 9 passed |
| `cargo test --locked --test resources` | 66 passed |
| `cargo test --locked --test events` | 124 passed |
| `cargo test --locked --test rpc` | 139 passed |
| `cargo test --locked --no-fail-fast` | 691 passed, 43 failed — every failure is `OSError: out of pty devices` in this sandbox (41 in `tests/terminal.rs`, `config_toggles…`, `native_router_login…`); PTY suites need a host with PTY devices |

## Outstanding dependencies

- Native Windows verification: GitHub Actions run `46045179417`
  (coordinator/native CI; not dispatched from this worktree).
- Final benchmarks require final release artifacts (assignment 10).
- PTY rendering pass and full-suite re-run on the integrated revision.

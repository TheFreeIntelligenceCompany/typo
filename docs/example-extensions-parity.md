# Official Pi 1.0.0 example extensions

The dogfood report at `fe958d3` identified missing SDK imports. Its table named 14 examples. The earlier `VERSION` fix restored `custom-header.ts`; the other 13 needed coding-agent or TUI exports.

| Missing export / helper | Example(s) |
| --- | --- |
| `createBashTool` | `bash-spawn-hook.ts`, `ssh.ts` |
| `createBashToolDefinition` plus tool definition helpers | `built-in-tool-renderer.ts`, `minimal-mode.ts` |
| `BorderedLoader` | `handoff.ts`, `qna.ts` |
| `convertToLlm` | `custom-compaction.ts` |
| `VERSION` | `custom-header.ts` |
| `withFileMutationQueue` | `tool-override.ts` |
| `DEFAULT_MAX_BYTES` / truncation helpers | `truncated-tool.ts` |
| pi-tui `Input`, `Markdown`, `SettingsList`, `fuzzyFilter` | `overlay-qa-tests.ts`, `summarize.ts`, `tools.ts`, `github-issue-autocomplete.ts` |

## Reproduce

Use the official Pi 1.0.0 executable and the examples directory from the same distribution. The comparison runs with a loopback model provider and a local substitute for `gh`. The truncated-tool example requires ripgrep on the test host.

```sh
cargo build --locked
python3 tests/reference/example-extensions-matrix.py "$PI_BINARY" target/debug/pi-port "$PI_EXAMPLES_DIR"
```

The fixture checks RPC startup, module diagnostics and registered commands for all 14 examples. A deliberately broken extension checks that a missing import counts as a failure even when the CLI still answers RPC requests.

## Exercised behavior

| Example / case | Behavior checked |
| --- | --- |
| `bash-spawn-hook.ts/spawn-hook-env` | `PI_SPAWN_HOOK` and the shell profile are visible to the spawned bash tool |
| `ssh.ts/local-fallback` | the extension's delegated read/bash path works without SSH |
| `built-in-tool-renderer.ts/delegated-tools` | delegated read/write/edit/bash tool definitions execute |
| `minimal-mode.ts/builtin-definitions` | the exposed coding tool definitions read and write real files |
| `custom-compaction.ts/manual-compaction` | RPC manual compaction reaches the extension hook and preserves its summary/usage |
| `tool-override.ts/audit-and-block` | the `withFileMutationQueue` path logs allow/block decisions and blocks `.env` |
| `truncated-tool.ts/no-matches` | truncated grep tool output for zero matches |
| `truncated-tool.ts/truncates-head` | head truncation over more than 2,000 lines |
| `github-issue-autocomplete.ts/preload-issues` | `session_start` resolves the git remote and invokes the fake `gh issue list` |

## Interactive follow-up

These six examples receive RPC load checks in this fixture. The existing [custom-header terminal comparison](../tests/fixtures/extension_header.py) also exercises the header where available.

| Example | Interaction to verify |
| --- | --- |
| `handoff.ts` | `/handoff` needs TUI custom UI, editor, and fork UI |
| `qna.ts` | `/qna` needs TUI custom UI and editor access |
| `custom-header.ts` | the header is installed only when `mode === "tui"` |
| `overlay-qa-tests.ts` | every command opens a TUI overlay via `ctx.ui.custom` |
| `summarize.ts` | the summary viewer is a TUI custom component |
| `tools.ts` | `/tools` returns early unless `mode === "tui"` |

## Scope

The module runs inside the JavaScript compatibility host. The extension factories use search executables already present in the agent directory or on PATH. The native Rust tools also support downloading missing binaries. Separate processes currently use separate mutation queues. Cross-process ordering of extension and native writes needs verification.

Four other official examples require separately installed npm dependencies. They include `with-deps`, `sandbox`, `gondolin` and `custom-provider-anthropic`. They are outside this fixture.

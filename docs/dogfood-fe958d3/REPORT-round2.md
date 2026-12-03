# Dogfood round two: pi-port `5bcb865`

Date: 2026-11-27. macOS arm64, Node 24.21.0.

Built with `cargo build --release --locked` from a `git archive` export of
`5bcb865`, so no uncommitted work is included. Copy:
`target/dogfood/5bcb865/pi-port`, sha256
`0286a56d483b79b76b322e60be69ecdea0d6810c756fe219cac4c9537a1cb86a`.

Expected behaviour comes from the Pi `v1.0.0` docs and source. TypeScript Pi was
not run side by side.

## Results

| Run | Model | Result | Log |
|---|---|---|---|
| Round two, 82 new cases | local mock server | 78 pass, 4 fail | `evidence/round2/suite2.txt` |
| Round one, 24 cases | Morph (live) | 17 pass, 7 fail | `evidence/round2/suite1-on-5bcb865.txt` |
| Official extension examples | none | 60 load, 19 do not | `evidence/round2/extension-matrix.json` |

The round-one failures and the extension load counts match `fe958d3`.

## Commits after the tested one

These landed on `main` during the run and are **not verified here**. Their titles
suggest they address items below.

- `5bb55f9` Handle interactive /debug locally
- `298eb03` Restore Pi SDK version for custom headers and track dogfood regressions
- `bf8107b` Record Pi's distinct Esc and Ctrl+C behavior during streaming
- `dbf28c5` Set Pi agent identity for child tools and extension hosts

Rebuild from current `main` and rerun both suites to confirm.

## Failures new in round two

### A. Child processes do not get Pi's identity markers (`tool_shell_environment`)

With the variables unset in the parent, a `bash` tool call sees
`AI_AGENT=[] PI_CODING_AGENT=[]`. With a parent `AI_AGENT`, it is inherited
unchanged. Pi sets `AI_AGENT=pi` and `PI_CODING_AGENT=true`
(`cli/setup.ts:6-7`, `environment-variables.md`). `PI_PROVIDER`, `PI_MODEL`,
`PI_REASONING_LEVEL` and `PI_SESSION_ID` are correct. See `dbf28c5`.

### B. `ctx.executeTool` is missing (`ext_execute_tool_nested`)

An extension tool calling `ctx.executeTool("bash", ...)` gets
`ctx.executeTool is not a function`. Documented in `extensions.md` (Tools) and
declared in `core/extensions/types.ts:394`. Extensions that wrap or orchestrate
other tools cannot work. The built-in `codemode` tool does work.

### C. No retry status in the interactive UI (`tui_retry_is_visible_and_cancellable`)

While retrying a 503, the transcript shows repeated `Error: 503` lines and no
attempt count, delay or cancel hint. Pi shows a retry status indicator and binds
Escape to cancel it (`interactive-mode.ts:3675`). Retries themselves work in
print mode, including `maxRetries` and `enabled: false`.

### D. Escape does not stop a streaming reply (`tui_escape_aborts_stream`)

Same defect as round one, now reproduced without a live model: three seconds
after Escape the provider connection is still open. RPC `abort` closes it. The
terminal input rewrite in `5bcb865` did not change this. See `bf8107b`.

## Still failing from round one

| Case | Gap |
|---|---|
| `tui_escape_aborts_turn` | no abort during a running tool |
| `tui_editor_visible_while_busy` | editor and typed text hidden during a turn |
| `tui_footer_shows_model_and_usage` | no default footer |
| `tui_debug_command` | `/debug` sent to the model |
| `tui_theme_setting` | no theme entry in `/settings` |
| `extension_public_exports` | missing exports (list in `REPORT.md`) |
| `search_tools` | `grep` fails without `rg` installed; Pi downloads it |

For `grep`: a stand-in executable at `<agent-dir>/bin/rg` is picked up
(`tool_grep_with_managed_rg`), so installing a real binary there should work.
That was not tried with real ripgrep.

## What passed in round two

All against the mock server, so these are deterministic.

- **Providers:** `${VAR}` and `!command` values and header precedence; credential
  order (`--api-key`, `auth.json`); invalid `models.json` reporting;
  `modelOverrides`; retry on 500 and 429; no retry on quota; retry limits and
  disable; idle timeout; malformed and unterminated streams; truncated tool calls
  not executed; compaction on overflow and on threshold; Anthropic Messages and
  OpenAI Responses (single text reply each).
- **Command line:** `--`; `:thinking` suffix and `--thinking`; fuzzy `--model`
  and `--list-models`; `--models` startup choice; `--name`, `--session-id`,
  `--fork` and conflicting flags; `-nbt`, `-xt`, `-nt`; `defaultTools`; default
  export name with script text escaped; RPC rejecting `@file`; clean JSON stdout;
  session directory precedence; `auth check` and `print-api-key`.
- **Tools:** read paging; bash truncation with full-output file; timeout and exit
  code; edit errors; CRLF and BOM preserved; three edits to one file in a batch;
  Unicode paths; `shellPath` and `shellCommandPrefix`; codemode parallel calls;
  image attachment and `blockImages`.
- **Resources:** context file hierarchy and override; `SYSTEM.md` /
  `APPEND_SYSTEM.md` precedence; `defaultProjectTrust`; template argument forms;
  skill visibility; explicit paths with discovery off; project packages, filters
  and `uninstall`.
- **MCP:** HTTP transport, header interpolation, hidden tools, resource read,
  `mcp add --url` flags, `list --json`.
- **Extensions:** flags; `tool_call` and `tool_result` hooks; system prompt
  change; `registerProvider`; virtual models; `appendEntry`;
  `registerMcpServer`; thrown errors in tools and handlers.
- **Sessions and RPC:** two upstream Pi session fixtures export and continue
  (with `cwd` rewritten); damaged last line; SIGTERM during a tool (exit 143, no
  orphan); RPC abort during streaming.
- **Interactive:** prompt history; kill ring and undo; large paste marker; wide
  characters; escape sequences from model output did not set the terminal title;
  double Escape; tree labels; session rename and delete; Ctrl+S defaults; scoped
  model and settings persistence; `/reload` of context, templates and keys;
  SIGTERM restores the screen; `quietStartup`; resume hint on exit; `--use-theme`
  changes output; thinking toggle.

## Weak checks

- `tui_user_message_distinguished` only checks that the user message row contains
  some ANSI styling. It does not compare it with Pi's background colour.
- `tui_theme_colours` only checks that dark and light differ.
- `tui_resume_rename_delete` checks that the renamed session file is gone.
- Mock streams are simpler than real provider streams.

## Corrected during this round

Four first-run failures were mistakes in the test, not the product: a malformed
test image; upstream fixtures whose recorded folder does not exist; expecting
exit 143 after SIGTERM in interactive mode (Pi exits 0); and waiting for a
header that `quietStartup` hides. An earlier run was also discarded because the
mock server crashed.

## Not tested

TypeScript Pi comparison, `/share`, `/bug`, OAuth logins, llama.cpp, SDK, git and
npm package sources, MCP OAuth, WebSocket transports, mouse input, transcript
search, inline images, Windows and Linux.

## Rerun

```sh
cd docs/dogfood-fe958d3/scripts
# mock server, no key needed
PI_FIXTURES=/path/to/pi-v1.0.0/packages/coding-agent/test/fixtures \
  python3 suite2.py /path/to/pi-port [name-filter]
# live model
MORPH_API_KEY="$(cat ~/.config/pi-port-dogfood/morph.key)" python3 suite.py /path/to/pi-port
```

Needs tmux. Without `PI_FIXTURES`, `session_load_upstream_fixtures` fails.

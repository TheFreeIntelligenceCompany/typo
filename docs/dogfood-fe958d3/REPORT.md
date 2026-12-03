# Dogfood report: pi-port `fe958d3`

Date: 2026-11-27. macOS arm64, Node 24.21.0.
Binary: `target/dogfood/fe958d3/pi-port` (`--version` prints 0.1.0),
sha256 `615a3672c623b08454f6bd46be841571b1145655247b7c27bcbcab7f2c91b36d`.

Expected behaviour comes from the official Pi docs and source at tag `v1.0.0`.
The TypeScript Pi was not run side by side (installing it was blocked in this
session), so "differs from Pi" below means "differs from its docs or source".

`main` moved past `fe958d3` while testing ran, and another agent had
uncommitted compaction work in the checkout. The commits up to `eee561b` do not
change `src/interactive.rs` or `src/terminal.rs`.

## Setup flow

1. The handoff command uses OpenRouter. The key supplied was a Morph key, so
   OpenRouter returned 401 with a clear message.
2. Added a custom provider in `$PI_CODING_AGENT_DIR/models.json`:

```json
{
  "providers": {
    "morph": {
      "baseUrl": "https://api.morphllm.com/v1",
      "api": "openai-completions",
      "apiKey": "$MORPH_API_KEY",
      "models": [
        { "id": "morph-dsv41flash", "reasoning": true, "contextWindow": 200000, "maxTokens": 16384 },
        { "id": "morph-kimik31", "reasoning": true, "contextWindow": 200000, "maxTokens": 16384 }
      ]
    }
  }
}
```

   `contextWindow` and `maxTokens` are placeholders chosen for testing, not
   published limits.

3. `settings.json`: `{"defaultProvider":"morph","defaultModel":"morph-dsv41flash"}`
4. Run from the project directory:

```sh
export MORPH_API_KEY=...
PI_CODING_AGENT_DIR="$PWD/.pi-agent" /Users/dennison/develop/pi-port/target/dogfood/fe958d3/pi-port
```

Subcommands (`install`, `mcp`, ...) must come first. Putting `--provider`
before them fails with `--provider requires --model`.

### Model access

| Model ID | Result |
|---|---|
| `morph-dsv41flash` | works; used for most tests |
| `morph-kimik31` | works |
| `morph-dsv41flash-abliterated` | 403, "requires privileged access" |
| `morph-kimik31-fast` | not in Morph's model list. pi-port returned a Morph 500; direct curl returned 402 "Monthly quota exceeded" |
| `morph-kimik3-fast` | one 137-token curl probe. K3, so possibly outside the flat plan. Not used again |

No ID for "Kimi K3.1 Pro Fast" was found in `/v1/models`.

## Defects, most serious first

### 1. No input is handled while a model turn runs (interactive)

- Escape and Ctrl+C do not abort. A running `sleep` stayed alive and a
  1500-line streamed reply ran to the end.
- The editor disappears. Typed text is not shown.
- Steering (Enter) and follow-up (Alt+Enter) do not queue as documented.
  Keystrokes sit in the terminal buffer and are submitted as a new prompt after
  the turn ends. Alt+Up cannot dequeue.
- A buffered Escape can swallow the next typed character ("Use" arrived as "se").
- Expected (`usage.md`, "Change direction"): all four actions work mid-turn.
- Works: Escape cancels a `!` command; RPC `abort`, `steer` and `follow_up`
  work; extension dialogs raised mid-turn accept input.
- Likely cause: `BashInput` (`src/terminal.rs:158`) is the only busy-state input
  reader, and it is activated only for user bash (`src/shell.rs:620`,
  `src/extensions.rs:1452`). `agent.prompt` in `src/interactive.rs` runs without
  one.

### 2. No default footer

Pi shows folder, session, model, context use and cost under the editor. pi-port
shows nothing, so context use and cost are visible only through `/session`.
Extension footers (`custom-footer.ts`) and status text (`plan-mode`) do render.
`docs/upstream-tui-extension-parity.md` already notes related layout gaps.

### 3. `/debug` is missing and is sent to the model

Pi writes `pi-debug.log`. pi-port treats `/debug` as a prompt. In testing the
model then ran several shell commands, including `find /`, and with defect 1 it
could not be stopped from the keyboard.

### 4. `/settings` is much shorter

11 entries: auto-compact, auto-resize images, block images, terminal progress,
steering mode, follow-up mode, cache warming, transport, HTTP idle timeout, hide
thinking, editor padding. Missing entries found in Pi's
`settings-selector.ts` include theme, TUI mode, default project trust,
double-escape action, tree filter mode, skill commands, show images, quiet
startup, output padding and the fullscreen options.

### 5. Extension API exports are missing

13 of the official examples fail to load:

| Missing export | Examples |
|---|---|
| `createBashTool` | bash-spawn-hook, ssh |
| `createBashToolDefinition` | built-in-tool-renderer, minimal-mode |
| `BorderedLoader` | handoff, qna |
| `convertToLlm` | custom-compaction |
| `VERSION` | custom-header |
| `withFileMutationQueue` | tool-override |
| `DEFAULT_MAX_BYTES` | truncated-tool |
| pi-tui `Input` / `Markdown` / `SettingsList` / `fuzzyFilter` | overlay-qa-tests / summarize / tools / github-issue-autocomplete |

Each import fails at the first missing name, so these files may need more than
the one listed.

### 6. `grep` fails without ripgrep installed

With no `rg` binary on the search path, every `grep` call returns
`Failed to run ripgrep: No such file or directory (os error 2)` (3 of 3 runs on
this Mac). Pi downloads `rg` and `fd` when they are missing
(`ensureTool` in `grep.ts` and `interactive-mode.ts`). The pi-port README states
the requirement. Putting `rg` in the agent directory's `bin/` or on `PATH`
should avoid it; not verified. `find` and `ls` worked.

### 7. Smaller items

- The dogfood binary has no `docs/` or `examples/` beside it, so the system
  prompt points at GitHub. Asked to build its own tool, the agent ran `find /`
  and used a leftover temp-directory copy of Pi's docs. Shipping the docs or
  setting `PI_PACKAGE_DIR` avoids that.
- A refused connection reports `Stream ended without finish_reason`, which does
  not say the server was unreachable.
- Local packages whose `package.json` lacks `"type": "module"` print a Node
  `MODULE_TYPELESS_PACKAGE_JSON` warning on each run.
- Loading a TypeScript extension directory can print Node's
  `stripTypeScriptTypes` experimental warning.

### Probably inherited from Pi: `reload-runtime.ts` loops

The example's `reload_runtime` tool queues `/reload-runtime` with
`sendUserMessage`. The text reaches the model as a user message, the model calls
the tool again, and this repeats until aborted (reproduced in RPC mode, three
calls). Pi 1.0.0 `sendUserMessage` defaults `expandPromptTemplates` to false
(`agent-session.ts:2343`), so TypeScript Pi appears to do the same. Not run on
TypeScript Pi.

## Self-extension

| Step | Result |
|---|---|
| Ask the agent to build a `word_count` extension | wrote a valid `.pi/extensions/word-count.ts` |
| `/reload` in the same session | asked for project trust, then loaded the tool |
| Call the tool | correct |
| Agent edits the tool, `/reload` | new behaviour live |
| Add a syntactically broken extension, `/reload` | clear error; previous tools kept working |
| Agent writes a JS tool and reloads itself | tool file correct; self-reload loops (above) |
| Manual `/reload-runtime`, then call the new tool | works |

## Coverage

### Works

- Print, JSON and RPC modes; stdin plus `@file`; several message arguments.
- Tools read, bash, edit, write, find, ls (not grep, see defect 6); `-nt`; `-t`.
- `--system-prompt`, `--append-system-prompt`, context files and `-nc`,
  thinking levels off, high and max.
- Sessions: `-c`, `--session`, `--session-id`, `--fork`, `-r` picker, HTML and
  JSONL export, `/import`.
- Slash commands: settings, model, thinking, scoped-models, login (menu),
  logout, llama (hint), new, resume, name, session, tree (with navigation),
  fork, clone, compact, copy, export, import, trust, reload, hotkeys,
  changelog, quit, mcp.
- Editor: `@` completion, Tab path completion, Ctrl+J and backslash newlines,
  `!` and `!!`, external editor, custom `keybindings.json`.
- Shift+Tab, Ctrl+P, Ctrl+L, Ctrl+O, Ctrl+T, PageUp, resize, Ctrl+D, double
  Ctrl+C. Markdown tables, headings and code fences render.
- Prompt templates, skills, `-a` / `-na`, local package install, list, remove.
- MCP stdio with direct, codemode and deferred exposure; `mcp list` failures.
- RPC: all commands run by `scripts/rpc_check.py`, including abort and steering.
- Extensions: 60 of 79 example entries loaded. Run interactively:
  permission-gate, question, todo, custom-footer, snake, timed-confirm,
  plan-mode, preset, send-user-message.

Of the other 19, 13 are defect 5, 4 need npm dependencies that were not
installed (with-deps, sandbox, gondolin, custom-provider-anthropic), 1 expects
`/tmp/agent-trigger.txt` to exist (file-trigger), and 1 has no entry point. See
`evidence/extension-matrix.json` for the exact status of each. "Loaded" does not
mean every feature of that example was exercised.

### Not tested

`/share` and `/bug` (they upload data), real OAuth logins, llama.cpp, images and
clipboard paste, themes from files, MCP over HTTP, SDK, virtual models, custom
provider extensions, Ctrl+Z suspend, mouse input, transcript search, Windows and
Linux, git and npm package sources, `auth` subcommands.

## Rerun

```sh
cd docs/dogfood-fe958d3/scripts
MORPH_API_KEY=... python3 suite.py /path/to/pi-port           # everything
MORPH_API_KEY=... python3 suite.py /path/to/pi-port tui_      # name filter
```

Last run: 17 passed, 7 failed. The failures are `search_tools` (defect 6),
`tui_escape_aborts_turn` and `tui_editor_visible_while_busy` (1),
`tui_footer_shows_model_and_usage` (2), `tui_debug_command` (3),
`tui_theme_setting` (4) and `extension_public_exports` (5).

Open defects show as FAIL and should turn to PASS when fixed. Results come from
a live model, so rerun a single failure before treating it as a regression.
Last run: `evidence/suite.txt`.

Other scripts: `tui.py` (step-by-step tmux driver), `ext_matrix.py` (load every
example extension without model calls), `rpc_check.py`.

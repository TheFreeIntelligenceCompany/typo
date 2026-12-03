# Walk Report: STORY-033 (`TMP-06-2`) — Restrict Model Tool Visibility with CLI Filtering Flags (`-t`, `-xt`, `-nt`, `-nbt`)

- **Story ID:** `STORY-033` (`TMP-06-2`)
- **Status:** `pass` (with 1 low-severity error-handling finding)
- **Walk Mode:** Automated headless CLI integration test (`--mode json` + `--session` JSONL inspection + HTTP request `tools` & system prompt verification against local `MockOpenAIServer`)
- **Environment:** Isolated `TYPO_AGENT_DIR` with `mock/mock-model` and one enabled stdio MCP server (`docs`, default `exposure: "codemode"`) in `mcp.json`.

---

## Step-by-Step Results

### Baseline — Default Tool Set (no flags)
- **Command:** `typo --mode json --session .../s-default.jsonl -p "List your available tools."`
- **Capture:** [step-1-default_no_flags.txt](screens/step-1-default_no_flags.txt)
- **Observed:** Exit `0`. HTTP request declared `["read", "bash", "edit", "write", "codemode"]`. Session JSONL `toolsAdded` matched the exact 5 tools; `<tools>` and `<rules>` in the system prompt listed those exact 5 tools.
- **Geometry audit:** N/A (headless JSON mode).

### Step 1 — Explicit Read-Only Allowlist (`-t read,grep`)
- **Command:** `typo --mode json --session .../s-allow.jsonl -t read,grep -p "List your available tools."`
- **Capture:** [step-2-allowlist_read_grep.txt](screens/step-2-allowlist_read_grep.txt)
- **Observed:** Exit `0`. HTTP `tools` array contained strictly `["read", "grep"]`. `bash`, `edit`, `write`, `find`, `ls`, `codemode`, and `tool_search` were all absent. System prompt `<tools>` listed only `read` and `grep` (and `<rules>` omitted `bash`/`edit`/`write`/`codemode` guidance).

### Step 2 — Targeted Exclusion (`-xt bash`)
- **Command:** `typo --mode json --session .../s-exclude.jsonl -xt bash -p "List your available tools."`
- **Capture:** [step-3-exclude_bash.txt](screens/step-3-exclude_bash.txt)
- **Observed:** Exit `0`. HTTP `tools` array contained `["read", "edit", "write", "codemode"]`. `bash` was cleanly excluded from active declarations, session `toolsAdded`, and system prompt `<tools>` / `<rules>`.

### Step 3 — Disable All Default Tools (`-nt` / `--no-tools`)
- **Command:** `typo --mode json --session .../s-nt.jsonl -nt -p "Reply with plain text only."` (and `--no-tools`)
- **Capture:** [step-4-no_tools_nt.txt](screens/step-4-no_tools_nt.txt), [step-12-edge_long_flags_no_tools.txt](screens/step-12-edge_long_flags_no_tools.txt)
- **Observed:** Exit `0`. HTTP request omitted `tools` (`null`); session JSONL omitted `toolsAdded`; system prompt `<tools>` displayed `(none)`. Both `-nt` and `--no-tools` suppressed built-in tools and auto-enabled `codemode`.

### Step 4 — Disable Built-in Coding Tools Only (`-nbt` / `--no-builtin-tools`)
- **Command:** `typo --mode json --session .../s-nbt.jsonl -nbt -p "List your available tools."` (and `--no-builtin-tools`)
- **Capture:** [step-5-no_builtin_tools_nbt.txt](screens/step-5-no_builtin_tools_nbt.txt), [step-13-edge_long_flags_no_builtin.txt](screens/step-13-edge_long_flags_no_builtin.txt)
- **Observed:** Exit `0`. HTTP `tools` array contained strictly `["codemode"]` — all built-in coding tools (`read`, `bash`, `edit`, `write`, `grep`, `find`, `ls`) were removed while the MCP/Code Mode interface remained available.

### Alternate Paths & Edge Cases
- **`-t read,codemode`** ([step-6-alt_allowlist_read_codemode.txt](screens/step-6-alt_allowlist_read_codemode.txt)): Exit `0`, HTTP `tools = ["read", "codemode"]`.
- **`-xt bash,codemode,tool_search`** ([step-7-alt_exclude_bash_codemode_ts.txt](screens/step-7-alt_exclude_bash_codemode_ts.txt)): Exit `0`, HTTP `tools = ["read", "edit", "write"]`.
- **`-nbt -t read,codemode`** ([step-8-alt_nbt_plus_allowlist.txt](screens/step-8-alt_nbt_plus_allowlist.txt)): Exit `0`, HTTP `tools = ["codemode"]` (`-nbt` properly stripped `read`).
- **`-t " read , , grep "`** ([step-9-edge_whitespace_empty_segments.txt](screens/step-9-edge_whitespace_empty_segments.txt)): Exit `0`, trimmed whitespace and ignored empty segments cleanly (`["read", "grep"]`).
- **Unknown flag `-z`** ([step-10-edge_unknown_flag_z.txt](screens/step-10-edge_unknown_flag_z.txt)): Exit `1`, `Error: Unknown option: -z`.
- **Trailing flag `-t` without a value** ([step-11-edge_trailing_flag_t.txt](screens/step-11-edge_trailing_flag_t.txt)): Exit `1`, `Error: Unknown option: -t` (**Finding F-STORY-033-001** — misleading error claims `-t` is an unknown option instead of reporting a missing argument value).

---

## UX Audit Summary

| Criterion | Score | Notes |
|-----------|-------|-------|
| Happy Path Clarity | pass | Flag combinations (`-t`, `-xt`, `-nt`, `-nbt`) behave predictably with zero tool leakage into HTTP schemas or system prompt. |
| Error Handling | warn | Trailing `-t` without value outputs `Error: Unknown option: -t` instead of `Error: Option -t requires a value`. |
| Flow Economy | pass | Non-interactive single-command invocations; actual steps = ideal steps. |

---

## Flow Log
- **Planned vs. Actual Steps:** 4 core + 9 alternate/edge invocations planned; all 13 executed on first try with zero retries.
- **Hesitations / Friction:** Only when inspecting `-p Hi -t`, the error `Error: Unknown option: -t` briefly makes a user doubt whether `-t` is a valid flag rather than realizing they omitted its argument.
- **Duplicated Info / Re-entry:** None.

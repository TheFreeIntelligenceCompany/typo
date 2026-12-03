# Walk Report: STORY-035 (`TMP-06-4`) — Manage Live MCP Servers, Exposure Modes & Reconnect in the Interactive `/mcp` Picker

- **Story ID:** `STORY-035` (`TMP-06-4`)
- **Status:** `fail` (2 high, 2 medium, 1 low finding — `/mcp` navigation, live `mcp.json` persistence, `Tools of docs`, `Disable`/`Enable`, and live crash recovery via `/mcp reconnect` work, but idle startup state, post-picker layout collapse, notification truncation/viewport scroll, `tool_search` cleanup, and picker `Ctrl+U` have real bugs)
- **Walk Mode:** Interactive fullscreen Kitty-protocol PTY (`120×36`) + VT100 verification + non-interactive `-p /mcp`, using local Python stdio MCP servers (`docs`, `analytics` disabled) and a local `401 Unauthorized` HTTP MCP server (`tracker`).

---

## Step-by-Step Results

### Step 1 — Open `/mcp` Picker & Filter
- **Action:** Launched Typo with `docs` (enabled, `codemode`), `analytics` (`enabled: false`), and `tracker` (401 HTTP OAuth), waited 2s (and in verification 5s idle), then ran `/mcp`.
- **Screens:** [step-1-mcp-picker.txt](screens/step-1-mcp-picker.txt), [step-2-picker-filtered.txt](screens/step-2-picker-filtered.txt)
- **Visual inspection:** `MCP servers` picker opened cleanly with `Search:` prompt and `↑↓ select   Enter open   Esc cancel` footer. Typing `doc` narrowed live to `docs`.
- **Finding F-STORY-035-002 (High):** Even after waiting 5 full seconds while idle (and in non-interactive `typo -p /mcp`), enabled servers stayed stuck at `docs · starting · codemode` and `tracker · starting · codemode` instead of connecting in the background. Because `docs` was still `starting`, opening `MCP server docs` ([step-3-docs-actions.txt](screens/step-3-docs-actions.txt)) omitted `Tools`, showing only `Reconnect`, `Exposure`, `Disable`.
- **Finding F-STORY-035-005 (Low):** Pressing `Ctrl+U` inside the `/mcp` picker failed to clear the `Search:` filter in both Kitty and VT100 protocols.
- **Geometry audit:** Clean inside the picker (`issues: []`).

### Step 2 & Step 3 — Connected `MCP server docs` Actions & `Tools of docs`
- **Action:** Connected `docs` via `/mcp reconnect docs`, then opened `/mcp` → `docs` → `Tools`, then pressed `Esc`.
- **Screens:** [step-12-connected-picker.txt](screens/step-12-connected-picker.txt), [step-13-connected-docs-actions.txt](screens/step-13-connected-docs-actions.txt), [step-14-tools-of-docs.txt](screens/step-14-tools-of-docs.txt), [step-11-after-picker-esc.txt](screens/step-11-after-picker-esc.txt), [step-4-docs-tools.txt](screens/step-4-docs-tools.txt)
- **Visual inspection:** Once connected, `MCP servers` showed `docs · connected · codemode`, `MCP server docs` showed all 4 actions (`Tools`, `Reconnect`, `Exposure`, `Disable`), and `Tools of docs` listed all 4 tools in alphabetical order (`auth_guide`, `get_doc`, `list_endpoints`, `search_docs`).
- **Finding F-STORY-035-001 (High):** Dismissing the `/mcp` picker via `Esc` (`step-11-after-picker-esc.txt`) or completing an action like `Reconnect` (`step-4-docs-tools.txt`) collapsed the fullscreen TUI to rows 1–5/6 at the top of the screen, wiping the Welcome Card/transcript and leaving rows 6–36 completely blank until the next user command!
- **Geometry audit:** Picker screens clean; post-picker screens collapsed to top 5 rows (`after_esc_footer_row: [4]` instead of row 35).

### Step 4 — Switch All Four Exposure Modes (`direct`, `deferred`, `hidden`, `codemode`)
- **Action:** Cycled `docs` through `Exposure` → `direct`, `deferred`, `hidden`, `codemode`, checking `mcp.json` persistence and inspecting exact HTTP `tools` sent to `MockOpenAIServer` after each change.
- **Screen:** [step-5-exposure-picker.txt](screens/step-5-exposure-picker.txt)
- **Observed:**
  - `Exposure of docs` displayed all four modes (`codemode`, `deferred`, `direct`, `hidden`) and persisted each mode immediately to `mcp.json`.
  - `direct`: Exposed `mcp__docs__search_docs`, `mcp__docs__get_doc`, `mcp__docs__list_endpoints`, `mcp__docs__auth_guide` AND `list_mcp_resources`, `list_mcp_resource_templates`, `read_mcp_resource` live without restarting!
  - `deferred`: Withdrew direct `mcp__docs__*` and resource tools, activated `tool_search`.
  - **Finding F-STORY-035-004 (Medium):** Switching `docs` from `deferred` to `hidden` or back to `codemode` never deactivated `tool_search` — `tool_search` remained stuck in the active HTTP `tools` array even with zero `deferred` servers configured.

### Step 5 & Step 6 — Disable `docs` & Enable `analytics`
- **Action:** Disabled `docs` via `/mcp` → `docs` → `Disable`; reopened `/mcp`; selected disabled `analytics` and enabled it.
- **Screens:** [step-6-docs-disabled.txt](screens/step-6-docs-disabled.txt), [step-7-analytics-enable.txt](screens/step-7-analytics-enable.txt)
- **Visual inspection:** `mcp.json` updated `docs.enabled: false`; `/mcp` sorted active/failing servers first (`tracker · needs sign-in · codemode`) and disabled servers last (`analytics · disabled · codemode`, `docs · disabled · codemode`). Selecting disabled `analytics` offered strictly `Enable`, which persisted `enabled: true` cleanly.
- **Geometry audit:** Clean (`issues: []`).

### Step 7 — Live Crash Recovery via `/mcp reconnect docs`
- **Action:** Re-enabled `docs`, killed its stdio Python PID (`65203`) with `SIGKILL`, and ran `/mcp reconnect docs`.
- **Screen:** [step-8-reconnect-docs.txt](screens/step-8-reconnect-docs.txt)
- **Observed:** Typo cleanly tore down the dead peer, spawned a fresh stdio server (new PID `66517`), and printed `Reconnected to MCP server "docs" (connected · 4 tools).`
- **Geometry audit:** Flagged `"Unmatched box borders: top=[], bot=[3]"` — the 4-row `/mcp reconnect docs` command/status strip scrolled the top 4 lines of the Welcome Card off the top of the viewport even though 10 blank lines sat unused in rows 18–27 (**F-STORY-035-003**).

### Step 8 — Edge Cases (`/mcp foo`, `/mcp reconnect ghost`, disabled/hidden reconnect, empty `/mcp`)
- **Screens:** [step-9-edge-errors.txt](screens/step-9-edge-errors.txt), [step-10-empty-mcp.txt](screens/step-10-empty-mcp.txt), [step-15-invalid-subcmd.txt](screens/step-15-invalid-subcmd.txt), [step-16-reconnect-disabled.txt](screens/step-16-reconnect-disabled.txt), [step-17-reconnect-hidden.txt](screens/step-17-reconnect-hidden.txt)
- **Observed:**
  - `/mcp foo` → `Usage: /mcp, /mcp login [server], /mcp logout [server], /mcp reconnect [server]` ✓
  - `/mcp reconnect ghost` → `No MCP server named "ghost".` ✓
  - `/mcp reconnect analytics` (disabled) → `No enabled MCP server to reconnect.` ✓
  - `/mcp reconnect docs` when `exposure: "hidden"` → printed `Reconnected to MCP server "docs" (connected · 4 tools).` instead of warning `MCP server "docs" has no active tool exposure.` (**F-STORY-035-004**).
  - Bare `/mcp` with zero servers configured (`step-10-empty-mcp.txt`): printed `No MCP servers configured. Add them to /var/folders/.../agent-e.` — **hard-clipped mid-word at column 120**, chopping off `/mcp.json or .pi/mcp.json.` (**F-STORY-035-003**), and scrolled the top 2 lines of the Welcome Card off-screen despite 16 blank rows (`geometry_audit()` flagged `"Unmatched box borders: top=[], bot=[5]"`).

---

## UX Audit Summary

| Criterion | Score | Notes |
|-----------|-------|-------|
| Layout Quality & Visual Correctness | fail | Dismissing `/mcp` picker collapses fullscreen TUI to rows 1–5 leaving 30 blank rows (`F-STORY-035-001`); long slash-command notifications clip mid-word and unnecessarily scroll Welcome Card off-screen (`F-STORY-035-003`). |
| Happy Path Clarity & Loading States | fail | Enabled servers stay stuck in `starting` while idle and in non-interactive `/mcp`, hiding the `Tools` action until manually reconnected (`F-STORY-035-002`). |
| Keyboard Navigation | warn | `Ctrl+U` does not clear the `/mcp` picker `Search:` filter (`F-STORY-035-005`). |
| Error Handling & State Cleanup | warn | `tool_search` stays stuck active after leaving `deferred`; reconnecting a `hidden` server omits the no-exposure warning (`F-STORY-035-004`). |

---

## Flow Log
- **Planned vs. Actual Steps:** Required an extra `/mcp reconnect docs` detour before `Tools` appeared in `MCP server docs`, and manual `Backspace` instead of `Ctrl+U` to clear picker search.
- **Hesitations / Friction:** Seeing `docs · starting · codemode` persist indefinitely on startup and watching the entire screen jump to rows 1–5 with 31 empty rows below upon pressing `Esc` were immediate disorienting breaks.
- **Duplicated Info / Re-entry:** None.

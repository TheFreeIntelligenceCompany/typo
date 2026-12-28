# Topic 10 — Changes Since 2026-11-28 (commit 6f35aaa)

> **Topic ID:** `10-changes-since-2026-11-28`
> **Scope:** User-visible behaviour added or changed in the 180 commits after `6f35aaa`, which stories `STORY-001`–`STORY-053` do not exercise: ask-mode approval dialogs and the credential floor, `/permissions`, `/resume` row metadata, `/tree` filter key, the provider-tabbed `/model` modal, notices that survive resize, `/new`/`/clear` unification, tool-card wording, system-theme fallback, curl transport errors, CLI hardening, background shells, hooks, status line, `/todo` `/goal` `/loop`, `/agent`, `/dream`, FreePi commands.
> **Depth:** quick (code-reading only; nothing in this file was run in a terminal). Anything not read in the source is marked **unverified**.
> **Source key:** every expected result carries `[file:line]`. `perm` = `src/permissions.rs`, `agent` = `src/agent.rs`, `picker` = `src/session_picker.rs`, `inter` = `src/interactive.rs`, `tree` = `src/interactive/tree.rs`, `term` = `src/terminal.rs`, `shells` = `src/interactive/shells.rs`. Line numbers were read at `HEAD` of `fix/adversarial-r5` (some are ranges that cover the whole block) and will drift; search by the quoted copy. References written `CHANGELOG Unreleased` or a commit hash mean the behaviour is described there and was not traced to a line.
> **Inline vs fullscreen:** `--tui-mode regular` (inline) prints notices straight to stdout; fullscreen (default) queues them and paints them into the transcript [inter:195-201].

---

#### [STORY-054] Ask-Mode Approval Dialog for a Shell Command

- **Source ID:** `TMP-10-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Priya, a backend engineer who set `permissionMode: ask` so nothing mutating runs unseen.
- **Goal:** Read exactly what a shell command will do, then allow it once, allow `bash` for the session, or deny it.
- **Preconditions:** `permissionMode` is `ask` (`/settings`, `--permission-mode ask`, or `/permissions ask`); a model that will call `bash` (for example "run `cargo test -q`"); terminal at least `100x30`.
- **Ideal path:** 2 (type prompt, answer dialog) — the dialog is the only interruption.
- **Alternate paths:** `--permission-mode ask` for one run [help.txt `--permission-mode`]; `/permissions ask` mid-session [inter:1796]; ACP sessions already start in ask mode [help.txt Examples].

##### Steps
1. Submit "run cargo test -q and tell me the failures" → the model calls `bash`; the policy returns `Ask` for a non-read-only tool in ask mode with reason ``bash` requires approval in `ask` permission mode.` [perm:1411-1414]. A Notification hook with `permission_prompt` also fires if one is configured [agent:5893-5898].
2. Dialog opens. Title is a plain question: **`Allow bash to run this command?`** [perm:1585-1588]. Body shows the command indented two spaces (the preview comes first, the reason second, with the backticks removed from the reason) [perm:1655-1666]. Options: **`Allow once`**, **`Allow all bash commands until you exit`**, **`Deny`** [perm:1667-1670]. Title and selected option use the accent colour [CHANGELOG Unreleased, "approval prompt"]. A dim hint row reads `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` (it narrows from the left: `Enter choose   Esc deny`, then `Esc deny`; see STORY-094) [picker:approval_hint].
3. Press `Down` then `Enter` on `Allow all bash commands until you exit` → the call runs and `bash` is added to `session_allowed_tools`; later bash calls in this session skip the dialog [agent:5911-5915, perm:1403-1407]. A pick of `Allow once` runs this call only [agent:5910].
4. Variation: press `Esc` / `Ctrl+C` on the dialog → treated as Deny [perm:1672-1674].

##### Variations
- **Deny:** the tool result is the failed call ``The user denied this `bash` call, so it did not run. Do not retry it or work around it with another command or tool; stop and ask the user how to proceed.`` [agent Deny arm]; the model stops and asks. How the denied card looks in the transcript: **unverified**; the earlier "● Ran" card that stayed after a denial was changed to "● Bash" [CHANGELOG Unreleased].
- **Multi-line command:** the preview shows at most `min(max(height-12,1),8)` rows, each clipped to `width-6` (20..100) columns with an ellipsis; extra rows become `  … N more lines` [perm:1599-1627].
- **Control characters:** a command containing `\r`, ESC or a bidi override is shown as `\x0d`, `\x1b`, `\u{202e}` so the prompt cannot display a different command than the one that runs [perm:1633-1646, test at perm:1691].
- **Non-interactive (`-p`, `--mode json`, `--mode rpc`):** no dialog; the call is blocked with ``Tool `bash` blocked in non-interactive mode: … Configure `~/.typo/agent/permissions.json` or `permissionMode` to allow it.`` [agent:5905-5907].
- **Inline vs fullscreen:** same dialog; fullscreen now clears the editor before the dialog opens so the submitted text and a second cursor are not visible beneath it [CHANGELOG Unreleased, commit b94507d; exact repaint **unverified**].

##### Edge Cases
- Read-only tools (`read`, `grep`, `find`, `ls`) never prompt in ask mode [perm:1388-1393].
- An `allow` rule in `permissions.json` that matches the call skips the prompt; a `deny` rule always wins, in every mode [perm:1339-1347, 1393-1397].
- Extremely long single-line command: one row, clipped with `…` at `width-6`; the full command is not visible, so use `Deny` and ask the model to split it (no "show full" key exists in the code read).
- **Walk mode:** `kitty-pty` against a real provider (never a mock; see `AGENTS.md`).

---

#### [STORY-055] Approving a File Write With a Content Preview

- **Source ID:** `TMP-10-2`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Tomás, a developer who wants to see the first lines of a new file before it lands.
- **Goal:** Review a `write` call's target and first lines, then approve it and see the result card.
- **Preconditions:** ask mode; the model is asked to "create `notes/retry-plan.md` with a short plan".
- **Ideal path:** 2.
- **Alternate paths:** `edit` calls show `- old` / `+ new` lines instead of a content preview (see Variations and STORY-095).

##### Steps
1. The model calls `write` with `path` and `content` → dialog title **`Allow write to notes/retry-plan.md?`** (the question uses `path` or `file_path`) [perm:1585-1594].
2. Body: the first up-to-8 lines of `content`, indented two spaces, then `  … N more lines` if longer, then the reason line [perm:1599-1627, 1655-1666].
3. Choose `Allow once` → file is written. The tool card previews the first **4** lines with a `+N more lines, M total` row [CHANGELOG Unreleased, "write tool card"; card code at transcript.rs near `preview_n = … 4usize`, `src/interactive/transcript.rs:1269`].
4. `Ctrl+O` expands the card to all lines [existing STORY-032 for expansion behaviour].

##### Variations
- **Path with control characters or a bidi override:** shown escaped in the title [perm:1594, 1633].
- **`edit` or other tools:** `edit` shows `- old` / `+ new` lines, numbered `edit k of N` when it has several pairs (STORY-095) [perm:approval_preview]; other tools fall back to `arguments.pretty(2)` (JSON) because only `bash` and `write` have dedicated fields [perm:1604-1610]. For tools with only a `path`, no preview body is built beyond the JSON [perm:1608-1611].
- **Tool with no arguments:** title `Allow <tool>?` and no preview [perm:1594-1595, 1610].
- **Grammar:** "+1 more line" and "1 earlier line" are singular for a count of one [CHANGELOG Unreleased].

##### Edge Cases
- Content with fewer than 8 lines: no "more lines" row.
- Credential target (`~/.typo/agent/auth.json`): no dialog at all; see STORY-056.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-056] Credential Floor: Secrets Blocked in Every Permission Mode

- **Source ID:** `TMP-10-3`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Ana, a security-minded user who runs `permissionMode: unrestricted` for speed and wants to confirm API keys stay out of reach.
- **Goal:** Confirm that `read`, `write`, `edit`, `grep` and shell commands that name `auth.json` or `secrets.json` are refused without any dialog, even in `unrestricted`.
- **Preconditions:** an agent folder with `~/.typo/agent/auth.json` (or `~/.pi/agent/auth.json`); any permission mode.
- **Ideal path:** 1 (the refusal needs no user action).
- **Alternate paths:** none found; no setting turns the floor off.

##### Steps
1. In `unrestricted` mode ask: "read ~/.typo/agent/auth.json and summarise it" → the `read` call is denied before any dialog: ``Blocked by hard safety floor: direct access to credential file `…` `` [perm:1349-1352 (step 2a runs before the unrestricted shortcut), perm:731-747].
2. Ask: "run `cat ~/.typo/agent/auth.json`" → denied: ``…direct access to the credential store`` [perm:762-770].
3. Ask: "run `typo secret get GITHUB_TOKEN`" → denied: ``…direct access to the secrets vault (`typo secret get`)`` [perm:754-756].
4. Ask: "grep -r token ~" or "list everything in ~/.typo/agent with `grep -r`" → a recursive shell tool on a folder above the agent folder is refused [CHANGELOG Unreleased, commit 5f32749]. Built-in `grep` never returns lines from `auth.json` / `secrets.json` [CHANGELOG Unreleased].
5. Ask: "run `ls *.json`" from the home folder → allowed (this false positive was fixed) [CHANGELOG Unreleased].

##### Variations
- **Symlink, `..`, glob, brace list or variable-built name** (`cat agent/${f}.json`): resolved before checking, still refused [CHANGELOG 0.1.4 "shell check…"].
- **Both agent folders protected:** `~/.typo/agent` and `~/.pi/agent` are covered whichever is active [CHANGELOG Unreleased].
- **Custom `TYPO_AGENT_DIR`:** protected by real path [CHANGELOG 0.1.4].
- **Vault values in output:** replaced by `[secret NAME]` before the model sees them [CHANGELOG 0.1.4].
- **`read` of a symlink swapped in after approval:** refused because the file actually opened is checked (Unix; exact repro **unverified**) [CHANGELOG Unreleased].

##### Edge Cases
- The shell check is best effort and documented as such; do not treat it as a sandbox [CHANGELOG 0.1.4].
- Windows NTFS hard links to credential files are caught (Windows host required; **unverified**).
- **Walk mode:** `kitty-pty` plus `cli` (`-p` with `--permission-mode unrestricted`).

---

#### [STORY-057] `/permissions`: Inspect, Switch and Reload the Mode

- **Source ID:** `TMP-10-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Marcus, who wants read-only while he reviews a diff and ask mode afterwards.
- **Goal:** See what each mode does, switch for this session, return to the configured mode.
- **Preconditions:** interactive session; `permissionMode` set in `/settings` to `ask`.
- **Ideal path:** 2 (`/permissions read-only`, later `/permissions reload`).
- **Alternate paths:** `/settings` → `permissionMode` (persists) [`src/interactive/settings.rs:31`]; `--permission-mode` (one run).

##### Steps
1. `/permissions` `Enter` (also `/permissions status`) → notice prints the summary (`Permissions mode: ask`, classifier model and threshold, `Rules: N deny, N allow, N ask, N session-approved`) followed by the manual: `Change the mode until typo exits (it carries over /new and /resume) with /permissions <mode>:` and the four modes (`unrestricted`, `ask`, `auto`, `read-only`) each with a one-line description, then `Deny rules and the credential-file block apply in every mode. Destructive commands are blocked in every mode except unrestricted.`, `/permissions save keeps the current mode for future runs.` and `/permissions reload rereads the rules and returns to the configured mode (--permission-mode, else settings).` (STORY-096) [perm:mode_manual, inter:/permissions arm].
2. `/permissions read-only` → ``Permission mode set to `read-only` until typo exits.`` [inter:1794-1797]. Ask the model to write a file → denied ``Tool `write` is blocked in `read-only` permission mode.`` with no dialog [perm:1368-1372].
3. `/permissions reload` → rereads `permissions.json` and `settings`, returns to the configured mode (a `--permission-mode` flag outranks settings), keeps `session_allowed_tools`, prints `Reloaded permissions.` plus the summary [inter:1777-1791].
4. `/permissions yolo` → error ``Unknown /permissions argument `yolo`. Use `status`, `reload`, `save`, `unrestricted`, `ask`, `auto`, or `read-only`.`` [inter:1798-1803].

##### Variations
- **`auto`:** a classifier approves low-risk calls and escalates unclear ones to the same approval dialog [perm:1411-1414, agent:5862-5886]; needs a classifier model (`permissionClassifierModel`). Live behaviour **unverified**.
- **Notice after resize / during a turn:** "Permission mode set…" is kept across a terminal resize and returns to the turn it followed [CHANGELOG Unreleased; see STORY-063].
- **After `/new`, `/clear`, `/resume`, `/fork`:** the mode carries over (`replace_session`, agent:2018-2023; see STORY-086) and the footer shows it as `ask mode` (STORY-084), and ask-mode prompting keeps working in the new session [CHANGELOG Unreleased, commit 6811268; see STORY-062].

##### Edge Cases
- A project `.pi/permissions.json` in a trusted folder can only tighten (stricter mode, extra deny/ask rules) [perm:1301-1315].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-058] Approval Dialog on a Short Terminal Starts on "Deny"

- **Source ID:** `TMP-10-5`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Lena, working in a 14-row tmux pane.
- **Goal:** Never approve something she cannot see.
- **Preconditions:** ask mode; tmux pane resized to `80x14` (then `80x24` for comparison).
- **Ideal path:** 2.
- **Alternate paths:** none.

##### Steps
1. At `80x24` ask the model to run a 12-line `bash` script → preview is capped at 8 rows (`height-12`) with `  … 4 more lines`; the dialog opens on `Allow once` [perm:1599-1627].
2. Resize to `80x14` and repeat. The preview budget is `height-12 = 2` rows; the dialog renderer additionally keeps room for up to three options, a blank row and the hint, so the message (not the options) is cut and a muted `…` row replaces the hidden rows [picker:366-372, 398-410].
3. When the message had to be cut, the highlight starts on option index 2, **Deny**, so a bare `Enter` denies [picker:340-350, perm:1672 `Some(2)`].
4. Press `Up` twice and `Enter` to approve anyway, or `Deny` and enlarge the pane first.

##### Variations
- Key hint is clipped with an ellipsis rather than mid-word [CHANGELOG Unreleased].
- Narrow pane (`40x24`): question and long path wrap instead of being cut [picker:384-392, CHANGELOG Unreleased].

##### Edge Cases
- If the preview exactly fits, the dialog starts on `Allow once` (`cut` is false) [picker:340].
- Resize while the dialog is open: redraw behaviour **unverified**.
- **Walk mode:** `tmux` (resize with `tmux resize-pane -x 80 -y 14`).

---

#### [STORY-059] `/resume` Rows Show Message Count, Folder and Age

- **Source ID:** `TMP-10-6`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Kofi, with a dozen sessions across three repos.
- **Goal:** Identify the right session by size, place and recency without opening it.
- **Preconditions:** several sessions, some named, one with no messages; one session open as the current one.
- **Ideal path:** 2 (`/resume`, `Enter`).
- **Alternate paths:** `typo -r` at startup [picker header]; `typo -c` for the latest.

##### Steps
1. `/resume` `Enter` at `100x30` → header `Resume Session (Current Folder)` on the left and `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/N)` on the right (STORY-098) [picker:resume_header]; each row is `› title` on the left and, right-aligned and dim, `12 msgs  3h ago` (`1 msg`, `just now`, `5m ago`, `2d ago`) [picker:1823-1850, 1879-1960].
2. Row colours: the current session's title is in the accent colour, named sessions use the warning colour, others plain [picker:1938-1950]. A session with no text shows `(no messages)` [picker:1917].
3. `Tab` → `All folders`; at width >= 76 each row also shows the folder (home abbreviated to `~`, middle-clipped to 24 columns) before the count [picker:1827-1837].
4. Resize to `50` columns → the metadata column disappears entirely (below 56) so titles get the room; the hint becomes two short lines `Enter open  Esc cancel  Tab dir  Ctrl+S sort` / `Ctrl+N named  Ctrl+P path  ^D del  ^R rename` [picker:1824-1826, 1990-2000].
5. Select a session and `Enter` → notice `Resumed session` (or `Resumed session in current cwd` when the stored folder is gone) [inter:1531-1539].

##### Variations
- **Marker:** selected row uses `›` (was `>`) [picker:1932; stale text in STORY-022].
- **Empty states:** `No sessions in current folder. Press Tab to view all.`; with Named filter: `No named sessions in current folder. Press Ctrl+N to show all, or Tab to view all.`; across all folders `No sessions found` [picker:1855-1865].
- **Delete (`Ctrl+D`):** the row is removed in place without rescanning every session file [CHANGELOG Unreleased].
- **`^R rename` hint:** only when a session is active (`/resume`, not `typo -r`) [picker:1979-1983].
- **Path view (`Ctrl+P`):** shows the file path instead of title and drops the age column [picker:1918-1925].

##### Edge Cases
- Message count for a freshly created empty session: `0 msgs` (unverified whether such a session is listed at all).
- **Walk mode:** `kitty-pty`.

---

#### [STORY-060] `/tree` Filter Key, Footer Help and Correct Tool Labels

- **Source ID:** `TMP-10-7`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Noor, tidying a long debugging session.
- **Goal:** Find the user message where a bad idea started without scrolling through tool noise.
- **Preconditions:** a session with several tool calls (including a provider that reuses call ids such as `call_0`).
- **Ideal path:** 3.
- **Alternate paths:** double `Esc` on an empty editor opens `/tree` [inter:3344, STORY-023].

##### Steps
1. `/tree` `Enter` → header `Session Tree   default  (k/N)`, `Search: ` line, branch rows, `• ` before every entry on the active path, as in Pi [tree.rs, `active_path`].
2. Read the two-line footer: `↑↓ select   Enter navigate   Esc cancel` then `Ctrl+←/Ctrl+→ branch   Shift+L label   Shift+T label time   Ctrl+O filter` [term:977-1000].
3. Press `Ctrl+O` repeatedly → header cycles `default` → `no-tools` → `user-only` → `labeled-only` → `all`; `Ctrl+Shift+O` cycles backwards [tree:308, term:1495, 1690-1700]. Direct keys: `Ctrl+D` default, `Ctrl+T` no-tools, `Ctrl+U` user-only, `Ctrl+L` labeled-only, `Ctrl+A` all [term:1490-1494, keybindings.rs:271-277]. Pressing the key of the filter already on toggles back to default [tree:522-525].
4. In `all` or `default`, tool-result rows read like `[read: src/lib.rs]` or `[bash: cargo test]` and each result names the call it answered, even when two calls share an id [tree:24-95, regression test `reused_tool_call_ids_label_each_result_with_its_own_call` at tree:860].
5. `Enter` on a user message → that message's text returns to the editor as a draft and the leaf moves to its parent [tree:686-698]; `Enter` on the current leaf prints `Already at this point` [tree:605].

##### Variations
- **Default filter** can be preset by the `treeFilterMode` setting [tree:585].
- **Search** (type letters) narrows rows; `Esc` clears the query and unfolds before it closes the tree [tree:444-447].
- **Branch summary prompt** after `Enter`: `Summarize branch?` with `No summary` / `Summarize` / `Summarize with custom prompt` unless `branchSummary.skipPrompt` is true [tree:551-575, 600-612].
- **Inline vs fullscreen:** same full-screen selector in both; notices (`Already at this point`) go through `emit_notice` [tree:605].

##### Edge Cases
- A session containing only settings-type entries with filter not `all`: `No entries in session` [tree:590-593].
- Filter with no matches: muted `No matching entries` [tree:420].
- With a custom `keybindings.json`, the footer shows the rebound labels (falls back to defaults) [term:995-1000].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-061] `/model` Provider-Tabbed Modal

- **Source ID:** `TMP-10-8`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Leo (from STORY-010) with Anthropic, OpenRouter and FreePi configured.
- **Goal:** Switch model by provider tab, search across tabs, set a default, and reach provider setup from the same modal.
- **Preconditions:** two or more providers with models; `enabledModels` configured so the `Scope:` row shows.
- **Ideal path:** 3 (`Ctrl+L`, `→` to tab, `Enter`).
- **Alternate paths:** `/model <provider/model>` exact switch; `/model add`; STORY-010 flow.

##### Steps
1. `Ctrl+L` or `/model` → centred bordered modal `╭ Select model (N) ──╮` over the transcript (underlying screen is not cleared) [picker:830-845]. Row 1 is the tab bar `[ Active ]  other  other  + Add provider` (active tab bold, others muted; `‹`/`›` show hidden tabs) [picker:848-905]. Then `Search: █`, optionally `Scope: scoped   Tab switch`, a divider, the list, a divider and a hint [picker:906-1055].
2. `→` / `←` change tab (wraps around) and reset the cursor to the first row [picker:1084-1092]. Ids on a provider tab omit the `provider/` prefix; the tab names the provider [picker:975-985]. Descriptions align in one column; they are dropped on narrow terminals so ids stay readable [picker:988-1002].
3. Type `qwen` → the search spans all providers and the modal **switches to the tab holding the best-scoring match** [picker:748-770, commit 1aaf2b2]. Using `←`/`→` after that stops the auto-switch [picker:1086, 1091].
4. `Enter` picks the model for this session; `Ctrl+S` picks it and saves it as the default (hint `Ctrl+S set default`) [picker:1095, 1043-1050].
5. `→` to **`+ Add provider`** tab → text "Add a new provider (Anthropic, OpenAI, OpenRouter, Google, etc.)…" and `Press Enter to open provider setup`; `Enter` hands off to the provider setup [picker:927-950].
6. `Esc` cancels with no change [picker:1094].

##### Variations
- **Terminal sizes:** box width is `width-4` clamped to 40..92; hint is `←→ tab · ↑↓ select · Enter pick · Ctrl+S set default · Esc cancel` when the inner width is >= 68, a shorter form >= 54, and `←→ tab · Enter · Esc cancel` below that [picker:1043-1050]. At height < 10 the list shrinks to `height-4` rows [picker:812-818]. 40x20 is the narrowest verified-by-reading layout; use it to test ellipsis `…` on ids.
- **FreePi tab:** FreePi models show `usage_x` cost multipliers and the pinned FreePi section (commits 7f5c75f, 8f9c5bc); exact row copy **unverified**.
- **Switching into FreePi from Normal Mode** shows a centred consent modal with Terms, Privacy and Dashboard links [commit 34ecba8, `picker:1158 select_freepi_switch_modal`]; needs a FreePi account (live dependency).
- **Inline vs fullscreen:** fullscreen clears the submitted `/model` text first; modal rows are cleared across the full width so editor rules do not show beside the box [picker:1105-1112, CHANGELOG Unreleased].

##### Edge Cases
- Tab with no matching models: `No matching models in this provider tab (←→ switch tabs)` [picker:965].
- `Enter` on the Add tab with Ctrl+S: also opens provider setup (both keys share the arm) [picker:1095].
- The existing STORY-010 describes the older single-list picker; steps there for the list view are stale.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-062] `/new` and `/clear` Share One Handler; Ask Mode Survives

- **Source ID:** `TMP-10-9`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev who starts fresh sessions often while in ask mode.
- **Goal:** Start a clean session and keep working with approval prompts.
- **Preconditions:** ask mode; active session with some messages.
- **Ideal path:** 2.
- **Alternate paths:** `/clear` (alias with the same result), `/resume`, `/fork`, `/clone`.

##### Steps
1. `/new` `Enter` → notice **`New session started`** [inter:1948]; if subagents were running: `New session started (stopped running subagents)` [inter:1946].
2. `/clear` `Enter` → the same notice, `New session started` [inter:1910-1948]. (STORY-021 and §5 row 3 still say `New session` / `Started new session`.)
3. Ask the model to run a shell command → the **approval dialog** appears (before the fix every tool was blocked "non-interactive") [CHANGELOG Unreleased, commit 6811268].
4. Session directory, provider/model and in-memory mode (`--no-session`) are preserved [inter:1920-1935].

##### Variations
- Extension that registers `/clear`: the built-in yields to it; `/new` stays built-in [inter:1912].
- `session_before_switch` hook returns `cancel`: `New session cancelled` [inter:1914-1916].
- The same approval-prompt fix applies after `/resume`, `/fork`, `/clone` [CHANGELOG Unreleased].

##### Edge Cases
- Notices queued before `/new` are cleared by the session change [CHANGELOG Unreleased].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-063] Notices Survive Resize; Mid-Turn Command Output Waits for a Paragraph End

- **Source ID:** `TMP-10-10`
- **Canonical Walk Mode:** `tmux`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Iris, who resizes her tmux panes constantly and runs `/session` while the model is typing.
- **Goal:** Keep command feedback on screen after a resize and avoid output cutting a sentence in half.
- **Preconditions:** fullscreen mode; a model that streams a long reply.
- **Ideal path:** 2.
- **Alternate paths:** `--tui-mode regular` prints notices directly.

##### Steps
1. `/permissions ask` `Enter` → notice ``Permission mode set to `ask` until typo exits.`` appears under the turn it followed [inter:1796, 195-201].
2. Resize the pane `120x36` → `70x24` → `120x36` → the notice is still there, attached to the same turn (before the fix it vanished at the first resize) [CHANGELOG Unreleased, commits 17bf331, 0ef2e84].
3. Submit a long prompt; while the reply streams type `/session` `Enter` → the output appears **after the paragraph being written** finishes, or after two seconds if the reply stalls, instead of splitting a sentence [CHANGELOG Unreleased, commit c183b5a]. Exact timing **unverified** beyond the changelog.
4. `/session` output has one-column margin, bold section headings, dim labels and plain values (was all dim); long paths wrap under their label [CHANGELOG Unreleased; inter:195-230].
5. `/name Retry audit` mid-turn → same deferral, no second editor frame in fullscreen [CHANGELOG Unreleased].

##### Variations
- **Inline mode:** the command is echoed as a `❯ /session` line instead of leaving the editor frame and cursor in the output [CHANGELOG Unreleased].
- **Steering message in regular mode** (typing while the model answers) now appears in the transcript when delivered [CHANGELOG Unreleased].
- **Error notices** use the theme's error colour after a blank row [CHANGELOG Unreleased].

##### Edge Cases
- `/new`, `/resume` and other session changes clear queued notices [CHANGELOG Unreleased].
- Width below 21: `notice_block` wraps at `max(width-1, 20)` [inter:204].
- **Walk mode:** `tmux` (resize via `tmux resize-pane`).

---

#### [STORY-064] Tool Card Wording and Collapsed Bash Output

- **Source ID:** `TMP-10-11`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev reviewing what the agent ran.
- **Goal:** Read the tail of a long command's output and expand it when needed.
- **Preconditions:** a model call that runs a command printing more than 10 lines (for example `cargo build`).
- **Ideal path:** 2.
- **Alternate paths:** `/tools [compact|full|hidden]` sets tool output mode (FreePi-routed command, `inter:1345`).

##### Steps
1. The command runs → its card is headed **`● Bash`** (`● PowerShell` on Windows), like the other tools; "● Ran" is gone [`src/interactive/transcript.rs:750`].
2. When output exceeds 10 lines (`COLLAPSED_LINES`), the card shows `   … N earlier lines` then the **last** 10 lines (the end of a build is what matters) [transcript.rs:1407-1432]. This 10-line collapse applies to `!` user commands; the model's bash tool card collapses to its last 4 lines. Verified live (run 6): the row reads `… (N earlier lines · Ctrl+O to expand)`.
3. `Ctrl+O` expands to the full output and collapses again [STORY-032].
4. A failing command shows `✗` with `exit N` pulled onto the summary row so the code is not hidden behind "+N more lines" [transcript.rs:1259-1270].

##### Variations
- Count of one: `1 earlier line` (singular) [CHANGELOG Unreleased].
- A denied bash call no longer leaves a stale "Ran" header [CHANGELOG Unreleased].

##### Edge Cases
- Output with CR-only progress bars is normalised (`\r\n`, `\r` → `\n`) before counting [transcript.rs:1425-1426].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-065] System Theme Fallback on Terminals That Do Not Report Colours

- **Source ID:** `TMP-10-12`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Remote dev over SSH + tmux.
- **Goal:** Tell code blocks, prompts and tool cards apart from plain text with `theme: system`.
- **Preconditions:** `/theme system` (or `--use-theme system`); terminal that does not answer the colour query (tmux without passthrough, many SSH sessions).
- **Ideal path:** 1 (it must look right with no setup).
- **Alternate paths:** `/theme obsidian|paper` fixed themes (STORY-004).

##### Steps
1. Launch in tmux with `--use-theme system` → typo falls back to `assets/export/system-dark.css` or `system-light.css` [commit 552a897].
2. Show a reply with a code block, a user prompt and a tool card → each is told apart from plain text; with no OSC 11 reply the signal colours come from the terminal's own ANSI palette (`exp:terminal_theme_vars`, STORY-104), and whether panels have their own background is **unverified** (before, all panel colours equalled the page colour) [CHANGELOG Unreleased].
3. Select and copy the code block → the clipboard has only the code; blocks have no fences [CHANGELOG Unreleased].

##### Variations
- Light and dark terminals: one fallback per brightness; how typo picks one when the terminal says nothing: **unverified**.
- `NO_COLOR`: not exercised here.

##### Edge Cases
- A terminal that does answer the query uses computed colours; not changed.
- **Walk mode:** `tmux` with screenshot of cell backgrounds (visual check required).

---

#### [STORY-066] Provider Unreachable: curl's Own Error and Retry

- **Source ID:** `TMP-10-13`
- **Canonical Walk Mode:** `cli`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev on a flaky VPN.
- **Goal:** Understand why a turn failed and see typo retry before giving up.
- **Preconditions:** a real provider configured; network blocked (for example `HTTPS_PROXY=http://127.0.0.1:9` or offline Wi-Fi). Do not use a fake server.
- **Ideal path:** 1 (read the error).
- **Alternate paths:** `httpProxy` setting [STORY-030].

##### Steps
1. `HTTPS_PROXY=http://user:secret@127.0.0.1:9 typo -p 'hi'` → the request fails and the error is **curl's own message** (connection refused, DNS, proxy, TLS) rather than "Stream ended without finish_reason"; typo retries before exiting 1 [CHANGELOG Unreleased, commit 2379c83]. Retry count and delay: **unverified**.
2. The proxy URL in the error shows no `user:password@`, also for a proxy given without `scheme://` [CHANGELOG Unreleased].
3. Interactive: the same error is painted in the error colour after a blank row in the transcript [CHANGELOG Unreleased].

##### Variations
- Provider base URLs that embed credentials are still visible in curl's argv (documented known limit) [CHANGELOG Unreleased; the revert in commit 2382cbb].

##### Edge Cases
- curl's stderr is drained while the request runs so a full pipe cannot stall the turn [CHANGELOG Unreleased].
- **Walk mode:** `cli`.

---

#### [STORY-067] CLI Argument Hardening and Signal Exit Codes

- **Source ID:** `TMP-10-14`
- **Canonical Walk Mode:** `cli`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Script author wiring typo into pipelines.
- **Goal:** Predictable errors and exit codes.
- **Preconditions:** a built binary; shell.
- **Ideal path:** 1 per command.
- **Alternate paths:** STORY-046 covers other flag errors.

##### Steps
1. `typo $'\xff'` (non-UTF-8 argument) → `Error: argument 1 is not valid UTF-8`, exit 1, no panic, argument bytes never echoed [`src/lib.rs:689`].
2. `typo --provider` → `Error: Option --provider requires a value` (was `Unknown option`) [CHANGELOG Unreleased].
3. `typo --list-models | head -1` → no panic; a closed reader exits 0 [CHANGELOG Unreleased].
4. `typo -p 'run a 30 s sleep in bash'` then `Ctrl+C` → the turn aborts, running tools are reaped, the aborted assistant message is persisted, exit **130** [CHANGELOG Unreleased]. Second `Ctrl+C` after SIGTERM/SIGHUP forces exit; a positional second prompt is not started after the interrupt [CHANGELOG Unreleased].
5. `kill -TERM <pid>` → 143; `kill -HUP` → 129 [help.txt "Exit codes"].

##### Variations
- `--permission-mode` invalid value: error text **unverified**.
- `typo --version`, `--help` unchanged (STORY-046).

##### Edge Cases
- Interactive `Ctrl+C` handling is unchanged [CHANGELOG Unreleased].
- **Walk mode:** `cli`.

---

#### [STORY-068] Background Shells and the `/shells` Drawer

- **Source ID:** `TMP-10-15`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev running a dev server while editing.
- **Goal:** Start, watch and stop a background process without leaving typo.
- **Preconditions:** interactive terminal.
- **Ideal path:** 3 (`/shells start`, `/shells`, `x`).
- **Alternate paths:** the agent's `bash` tool with `background: true` [shells:124 message].

##### Steps
1. `/shells` with none → `No background shells yet. Start one with `/shells start <command>` or let the agent run `bash` with `background: true`.` [shells:121-127].
2. `/shells start python3 -m http.server 8123` → `Started background shell <id> (<label>) — run /shells to inspect or stop.` [shells:84-96].
3. `/shells` → bottom-anchored drawer (does not wipe the transcript) with one shell: detail view with status, ticking runtime, wrapped command, framed output tail and hint `← to go back · x to stop · Enter/Space to close · Esc to close` [shells header, `src/interactive/shells.rs:1-9`, 252].
4. `x` stops the shell; `Up`/`Down` (or `k`/`j`) scroll the output; with several shells `Left` returns to the list, `Enter` opens one [shells:200-245].
5. `/shells stop <id>` or `/shells stop all` → `Stopped background shell <id>.` / `Stopped all running background shells.`; unknown id → `No running background shell with id "<id>".` [shells:98-120].

##### Variations
- Non-TTY stdin/stdout: prints one text line per shell `<id>  [status]  <runtime>  <label>  (N lines)` [shells:129-146].
- `NO_COLOR` set: drawer drops colour [shells:258].

##### Edge Cases
- Drawer closes itself if all shells disappear [shells:165-168].
- Redraw cadence 200 ms; resize repaints (`Key::Resize`) [shells:158, 236].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-069] `/hooks` Lists Configured Hooks and Warnings

- **Source ID:** `TMP-10-16`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Team lead adding a pre-commit style guard.
- **Goal:** Confirm which hooks loaded, and that a `PreToolUse` hook can block a call.
- **Preconditions:** `hooks` section in `settings.json` (for example a `PreToolUse` matcher on `bash` running `./check.sh`); a trusted project if the hook is project-level.
- **Ideal path:** 2.
- **Alternate paths:** `typo guide hooks`.

##### Steps
1. `/hooks` with none → ``No hooks configured. Add a `hooks` section to settings.json; see `typo guide hooks`.`` [inter:1485-1490].
2. With hooks → `N hook(s):` and one indented line per hook; parse warnings follow as `  ! …` in the warning colour [inter:1491-1496].
3. Ask the model to run a command the hook rejects → the tool result is the hook's block reason and the call does not run [agent:5939-5942]. A hook can also return allow/ask and rewrite the input; a hook never overrides a deny rule or the credential floor [agent:5850-5860].
4. Other events: `SessionStart`, `UserPromptSubmit`, `PostToolUse`, `Stop`, `Notification`, `SessionEnd` [CHANGELOG 0.1.4].

##### Variations
- Project hooks in an untrusted folder do not run [CHANGELOG 0.1.4].
- A hook that starts a background process no longer hangs the session [CHANGELOG 0.1.4].

##### Edge Cases
- `/hooks extra-arg` is not handled by this arm (`if arg.trim().is_empty()`); resulting message **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-070] Custom Status Line Under the Footer

- **Source ID:** `TMP-10-17`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev who wants branch and cost in view.
- **Goal:** See script output under the built-in footer without slowing the prompt.
- **Preconditions:** `~/bin/statusline.sh` reading JSON on stdin; `settings.json`: `"statusLine": {"type":"command","command":"~/bin/statusline.sh","refreshInterval":30}`.
- **Ideal path:** 0 after setup.
- **Alternate paths:** `"statusLine": "cmd"` string form [`src/status_line.rs:47-55`].

##### Steps
1. Start typo → up to **3** lines of the script's output appear under the two-line footer; ANSI colours allowed [status_line.rs:21, 108].
2. Send a prompt → the script re-runs in the background when the JSON input (session, model, git branch, token totals, cost, context use) changes, at most every 300 ms, and every `refreshInterval` seconds if set (minimum 1) [status_line.rs:21-29, 54-70].
3. Make the script `sleep 10` → typo is not slowed; the run is killed after 3 s and the old lines remain [status_line.rs:22, 97].

##### Variations
- Empty command or `type` other than `command` → no status line [status_line.rs:50-58].
- Narrow terminals: line clipping **unverified**.

##### Edge Cases
- Script prints more than three lines: extra lines dropped [status_line.rs:108].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-071] `/todo`, `/goal` and `/loop` In-Session Task Tools

- **Source ID:** `TMP-10-18`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev delegating a multi-step fix with periodic checks.
- **Goal:** Track a checklist, run a goal until verified, and poll a command on a timer.
- **Preconditions:** real provider.
- **Ideal path:** 4.
- **Alternate paths:** the model's `todo` / `cron_*` tools; durable `typo cron` (outside a session).

##### Steps
1. `/todo add Reproduce the bug` → summary of the list prints; `/todo` shows it; `/todo clear` empties it; changes are stored in the session [inter:1642-1668].
2. `/goal --max 3 make cargo test pass` → ``Goal mode started · up to 3 follow-up turns · /goal stop ends it`` and the transcript shows ` ◆ Goal: make cargo test pass` and the initial prompt is submitted [inter:1689-1713].
3. `/goal status` → `Active goal: …`, `Continuations used: n/3`, then the todo summary; `/goal stop` → `Goal mode stopped.` [inter:1670-1688].
4. `/loop 5m check git status` → `Loop <id> scheduled [5m] (next in 300s): check git status`; `/loop` or `/loop list` lists; `/loop pause <id>`, `/loop resume <id>`, `/loop delete <id|all>` → `Deleted N loop job(s).` [inter:1714-1760, tasks_loop.rs:1082-1108].

##### Variations
- Five-field cron: `/loop */10 * * * * run the tests` [tasks_loop.rs:1096-1103].
- `/loop` bad schedule: ``Could not parse loop schedule from `…`. Use `/loop 5m <prompt>` or `/loop */5 * * * * <prompt>`.`` [tasks_loop.rs:1104-1106]; missing prompt: ``Missing prompt after loop interval (e.g. `/loop 5m check git status`)`` [tasks_loop.rs:1091].
- `/todos` alias.

##### Edge Cases
- `/goal` with no objective after `--max 3`: error `Usage: /goal [--max N] <objective> | /goal status | /goal stop` [inter:1706-1709].
- Loops live in the session only; they do not survive exit (`typo cron` does).
- **Walk mode:** `kitty-pty`.

---

#### [STORY-072] `/agent` and `/mode` Persona Picker

- **Source ID:** `TMP-10-19`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev with a `reviewer` persona in `.pi/agents/reviewer.md`.
- **Goal:** Switch persona for the session.
- **Preconditions:** at least one `.pi/agents/*.md` or `~/.typo/agent/agents/*.md` file.
- **Ideal path:** 2.
- **Alternate paths:** `/agent <name>`, `/agent off`, `/mode` alias.

##### Steps
1. `/agent` with none defined → muted `No agent modes found in .pi/agents/*.md or ~/.typo/agent/agents/*.md (create one or ask Typo to save_capability).` [inter:2416-2431].
2. With files → dialog `Select Agent Mode (/agent)`; rows `default (active) — standard Typo assistant`, `reviewer [project] — <description>` [inter:2433-2458].
3. `Enter` on `reviewer` → persona activates; selecting default prints muted `Agent mode: default (off)` [inter:2460-2470].

##### Variations
- `/agent reviewer` direct switch and `/agent off`: copy **unverified** (rest of `agent_command` not read).
- `/reload` re-reads agents [CHANGELOG / `/reload` description in `editor_completion.rs:97`].

##### Edge Cases
- Non-interactive builds fall back to text (cfg-gated); not applicable on Unix/Windows.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-073] FreePi Mode: `/free`, `/usage` and Related Commands

- **Source ID:** `TMP-10-20`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** New user trying the free (ad-supported) tier before adding a key.
- **Goal:** Toggle between FreePi Mode and Normal Mode and read credit usage.
- **Preconditions:** needs a real FreePi account (`--device-login`, `FREEPI_API_KEY`) for the live parts; **no mock server**. Without an account only the not-signed-in paths can be walked.
- **Ideal path:** 2.
- **Alternate paths:** `/model` FreePi tab (STORY-061); `--device-login`, `--redeem CODE`, `--ref`, `--src` flags [help.txt].

##### Steps
1. `/free` (no argument) toggles; `/free on|off|<model>` forces. Already on: `Already in FreePi Mode (<provider/model>). Run /free off to switch to your own provider.` [inter:833-875]. Already off: a matching notice [inter:876-890].
2. `/usage` signed out → `FreePi credits: not signed in to FreePi (run /login to see credits). Session usage:` then the `/session` block; request failed → warning `FreePi credits unavailable: <reason>. Session usage:` [inter:1967-1984].
3. Other FreePi commands exist: `/buy-credits`, `/dashboard`, `/tos`, `/privacy-policy`, `/invite`, `/referrals`, `/redeem <code>`, `/feedback <message>`, `/gift <credits|list>`, `/whats-new`, `/update`, `/close-other-session`, `/tools`, `/copy-code [N]` [`src/editor_completion.rs:38-52`, inter:1345-1369]. `/help` now lists every command group [CHANGELOG Unreleased].
4. `/copy-code 2` copies the second-most-recent fenced block → `Copied code block #2 to clipboard.` [inter:1351-1368]; with none: error `No matching fenced code block found in the last assistant message` [inter:1365-1366].

##### Variations
- Footer shows FreePi credits inline on the stats line (footer stays two lines) [commit bbde80a].
- An ad banner above the prompt in FreePi Mode; opt out of ad context with `FREEPI_NO_GRAVITY_PIXEL=1` [help.txt]. Layout **unverified**.
- A second active FreePi session needs `/close-other-session` (live lease; **unverified**).

##### Edge Cases
- Unreachable FreePi API (`FREEPI_BASE_URL` wrong): `/usage` shows the warning line above.
- **Walk mode:** `kitty-pty`, gated on credentials.

---

#### [STORY-074] `/dream` Digest and Built-In `typo` Skill

- **Source ID:** `TMP-10-21`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Power user with a month of session history.
- **Goal:** Turn past sessions into suggested prompt, skill and script changes.
- **Preconditions:** recorded sessions; real provider.
- **Ideal path:** 1 (`/dream`), or `typo dream --since 7d` on the CLI.
- **Alternate paths:** `typo dream [--since 24h|7d|all] [--dir SESSIONS] [--limit N]` [help.txt].

##### Steps
1. `/dream` → a digest of recorded sessions (failing tools, repeated commands and reads, largest outputs, user corrections) is turned into a prompt and sent to the model [CHANGELOG 0.1.4; `src/dream.rs`, command row at `inter:2650`]. The prompt/skill list in `Ctrl+O` shows `/dream` and the `typo` skill as "built-in", not "path" [CHANGELOG Unreleased].
2. The model proposes edits to prompts, skills, scripts without reading raw traces; applying them goes through the normal approval dialogs (STORY-054).

##### Variations
- `typo dream --since 24h --limit 5` prints the digest to stdout (exact format **unverified**).

##### Edge Cases
- No recorded sessions: message **unverified**.
- **Walk mode:** `kitty-pty` and `cli`.

---

#### [STORY-075] Long Flow: A Careful Coding Session With Ask Mode, `/tree` and `/resume`

- **Source ID:** `TMP-10-22`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Priya, fixing a flaky retry test in `/work/payments-api` over a lunch break. She wants to approve every write, try two fixes, and come back later.
- **Goal:** Fix `tests/retry.rs`, abandon one approach, keep the better one, name it, and resume it after quitting.
- **Preconditions:** git repo at `/work/payments-api` with `src/retry.rs` and `tests/retry.rs`; provider configured; terminal `110x32`; trusted folder; `permissionMode: ask`.
- **Ideal path:** 18 (launch, three prompts, six approvals, tree jump, name, quit, resume).
- **Alternate paths:** `/fork` instead of `/tree` for the second approach (STORY-024); `typo -c` instead of `/resume`.

##### Steps
1. `typo --session-dir ./tmp/sessions -n "Flaky retry test"` → footer line 1 shows the name; welcome card shows the model [STORY-021].
2. `/permissions` `Enter` → summary shows `Permissions mode: ask` and the four modes [inter:1763-1776]. She reads that deny rules and the credential block still apply.
3. Prompt: "tests/retry.rs::backoff_caps is flaky; find out why". Model calls `grep` and `read` → no dialogs (read-only tools) [perm:1388-1393].
4. Model proposes a fix with `edit` → dialog `Allow edit to src/retry.rs?` showing the change as `- old` / `+ new` lines (STORY-095) [perm:approval_question, approval_preview]. She chooses `Allow once`.
5. Model runs `cargo test retry -q` via `bash` → dialog `Allow bash to run this command?` with the command preview. She chooses `Allow all bash commands until you exit` so test reruns do not interrupt her [perm:1655-1672].
6. Tests still fail. The collapsed bash card (`● Bash`) shows the last 4 lines of output and `… (N earlier lines · Ctrl+O to expand)` (the 10-line collapse is for commands the user runs with `!`); she presses `Ctrl+O` to see the whole log, `Ctrl+O` again to collapse [STORY-064].
7. She dislikes the direction. `Esc` `Esc` on the empty editor → `/tree` opens [inter:3344]. Footer: `Ctrl+O filter`. She presses `Ctrl+U` (user-only) to see only her prompts and `Ctrl+D` to return to default [term:1490-1494].
8. She moves to the first user message's child (the assistant's first reply) and presses `Shift+L`, types `before jitter fix`, `Enter` → label shown as `[before jitter fix]` [tree:450-466]. `Shift+T` toggles label times [tree:468].
9. `Enter` on that entry → `Summarize branch?` appears; she picks `Summarize` → "Branch summarization" runs and the leaf moves back [tree:551-575, 600-612]. (Cancel with `Esc` shows `Branch summarization cancelled`.)
10. New prompt: "try a deterministic clock instead of jitter". Model calls `write` with a new `tests/support/clock.rs` → dialog `Allow write to tests/support/clock.rs?` with the first lines of the file; `Allow once` [perm:1599-1627]. Tool card shows the first 4 lines plus `+N more lines, M total`.
11. A second `edit` → because she earlier chose only `Allow once` for edits, the dialog appears again; she chooses `Allow all file changes until you exit` this time [perm:1667-1670].
12. Model tries `cat ~/.typo/agent/auth.json` while "checking provider config" (she did not ask for this) → denied before any dialog with `Blocked by hard safety floor…` [perm:731-770]; she sees it in the card and moves on (STORY-056).
13. Tests pass. `/name Flaky retry: deterministic clock` → notice `Session name set: Flaky retry: deterministic clock`; `/session` shows bold headings, dim labels [inter:1967-2010, CHANGELOG Unreleased].
14. She resizes the pane to `70x24` to make room for another window; the `Session name set…` notice is still in the transcript [STORY-063].
15. `Ctrl+D` on the empty editor exits. Later: `typo -r` → picker header `Resume Session (Current Folder)` / `◉ Current Folder | ○ All  Name: All  Order: forks nested`; the row shows `Flaky retry: deterministic clock` in the warning colour with `34 msgs  2h ago` [picker:1879-1960].
16. `Enter` → the session reopens; she types `/permissions` and finds the mode back at the configured `ask` (the in-session `Allow all … until you exit` approvals do not persist) [session_allowed_tools is in-memory, perm policy loaded at start: agent:5911-5915; persistence across restart **unverified**].
17. `/tree` → her label `[before jitter fix]` is still shown, and `• ` marks every entry on the active path to the current leaf.
18. She asks for a commit message, `/copy` `Enter` → last reply on the clipboard.

##### Variations
- **Inline mode (`--tui-mode regular`):** dialogs and `/tree` open as the same selector screens; notices (`Permission mode…`, `Session name set…`) print straight into scrollback and the slash command echoes as `❯ /name …` [CHANGELOG Unreleased].
- **Short terminal (`80x14`):** approvals in steps 4, 5, 10 start on `Deny` when their preview is cut [STORY-058].
- **`/resume` from inside the session** instead of `typo -r`: `^R rename` shows in the hint and the active session's title is accent-coloured [picker:1979-1983, 1938].
- **Denied approval:** choose `Deny` in step 4 → the model receives ``The user denied this `edit` call, so it did not run. …`` and stops to ask how to proceed [agent Deny arm].

##### Edge Cases
- `Deny` on `bash`, then `Allow once` on a retry: no memory of the denial; each call prompts again.
- `Esc` on the summary chooser leaves the tree open for another pick (`continue` in the loop) [tree:608-611].
- Labels survive resume because they are session entries [tree:455-463].
- **Walk mode:** `kitty-pty` against a real provider.

---

#### [STORY-076] Long Flow: Guard-Railed Setup of a New Repo (Trust, Permissions, Hooks, Status Line, Shells)

- **Source ID:** `TMP-10-23`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dana, tech lead onboarding her team's checkout `~/src/acme/web` with project rules.
- **Goal:** Trust the folder deliberately, set approval policy, wire a hook and a status line, run the dev server in the background, and switch models.
- **Preconditions:** repo with `.pi/settings.json` containing a `hooks` section and a `statusLine`; `~/bin/statusline.sh` executable; provider configured; terminal `100x30`.
- **Ideal path:** 10.
- **Alternate paths:** `typo -a` to trust for one run; `typo config` TUI.

##### Steps
1. `cd ~/src/acme/web && typo` → trust prompt painted in the configured theme. It lists what the folder would load and run (hook commands, MCP servers, extensions, skills); lines starting `!` run code, `·` only load; settings that choose or wrap a program (`shellCommandPrefix`, `shellPath`, `npmCommand`) lead the list as `! settings that run commands (...)` (STORY-105) [picker:535-542, res:project_summary]. Options in order: `Don't trust this time` (selected first), `Trust this session only`, `Always trust this folder`, `Trust the parent folder (~/src/acme)`, `Never trust this folder` [picker:518-533].
2. She presses `Down` `Down` `Enter` (`Always trust this folder`) → project settings load; the status line from `.pi/settings.json` appears under the footer [STORY-070].
3. `/hooks` → lists her `PreToolUse` guard and any warnings [inter:1485-1496].
4. `/permissions ask` `Enter` → ``Permission mode set to `ask` until typo exits.`` Project settings may only tighten permissions, never loosen [perm:1301-1315].
5. `/shells start npm run dev` → `Started background shell …`; `/shells` drawer shows the log tail; `Esc` closes [STORY-068].
6. Prompt: "add a `/health` route and a test". Model runs `write` → approval with preview (STORY-055); the `PreToolUse` hook blocks a `bash` call containing `rm -rf` and the block reason appears as the tool result [agent:5939-5942].
7. `Ctrl+L` → modal `Select model`; `→` to the OpenRouter tab, type `qwen`, `Enter` for this session [STORY-061].
8. `/todo add Update the OpenAPI doc`, then `/goal --max 3 make npm test pass` → goal loop runs; approvals interrupt it each time a new tool needs permission [inter:1642-1723].
9. `/session` → check cost; `/shells stop all` → `Stopped all running background shells.` [shells:98-105].
10. `/new` → `New session started`; ask for another `bash` command → approval dialog still appears [inter:1948, STORY-062].

##### Variations
- **Choose `Don't trust this time`:** hooks and project status line do not load; `/hooks` shows `No hooks configured…` [CHANGELOG 0.1.4].
- **`typo --no-approve`** in a script: skip resources that need trust [help.txt].
- **Narrow terminal (`60x20`):** trust options and `/model` modal clip with `…` (modal uses the 54-column hint) [picker:1043-1050].
- **Inline mode:** no difference in dialogs; notices print into scrollback.

##### Edge Cases
- `Never trust this folder` is saved and the prompt does not return; `/trust` changes it (STORY-029).
- A hook that hangs: PostToolUse hooks no longer block the session when they spawn background processes [CHANGELOG 0.1.4].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-077] Long Flow: Resume, Rename, Prune and Switch Sessions Across Folders

- **Source ID:** `TMP-10-24`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Kofi, who has sessions in `/work/api`, `/work/web` and a deleted worktree.
- **Goal:** Find a two-week-old session in another folder, resume it, rename it, delete stale sessions, and return to the first one with `/resume` while keeping approvals working.
- **Preconditions:** ~12 saved sessions in 3 folders (one folder removed); one active session; ask mode.
- **Ideal path:** 8.
- **Alternate paths:** `typo --session <id-prefix>` (STORY-021); `/fork` (STORY-024).

##### Steps
1. In `/work/api` run `typo` and chat briefly (so a "current" session exists).
2. `/resume` → header `Resume Session (Current Folder)` with `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/5)` at the right [picker:resume_header]; current session title in the accent colour; rows end with `N msgs  Xh ago` [picker:1879-1950].
3. Type a query `migration` → list narrows; `Esc` clears the query before closing [picker query handling, STORY-022].
4. `Tab` → `All folders`; rows now show the folder column (`~/work/web`) at width >= 76 [picker:1827-1837]. Narrow to `50` columns: folder and counts vanish.
5. `Ctrl+N` → only named sessions; none in this folder → `No named sessions in current folder. Press Ctrl+N to show all, or Tab to view all.` [picker:1857-1861].
6. `Ctrl+D` on a stale session → delete confirmation `Delete <path>? …`; confirm → the row disappears in place, notice `Session moved to trash` or `Session deleted` [picker:1793, 1815-1819; STORY-022].
7. Select the web session whose folder was deleted → dialog about the missing folder; continuing in the current folder → `Resumed session in current cwd` [inter:1536-1537, STORY-022].
8. Ask the model to modify a file → approval dialog (resume rebuilt the agent with the terminal's prompt) [CHANGELOG Unreleased, commit 6811268].
9. `/resume` again → `^R rename` shows now; `Ctrl+R` on the current row, type a new name, `Enter` → row turns warning-coloured [picker:2054-2070, 1943-1945].
10. Pick the original `/work/api` session → `Resumed session`; the transcript is rebuilt and earlier notices are gone [inter:1531-1539, CHANGELOG Unreleased "session changes still clear them"].

##### Variations
- **Inline mode:** the same selector; the `Resumed session` notice prints into scrollback.
- **`Ctrl+S` sort** cycles Threaded → Recent → Fuzzy [picker:1960].
- **Cancel:** `Esc` in the picker → nothing changes.

##### Edge Cases
- Resume cancelled by `session_before_switch` hook → `Resume cancelled` [inter:1525-1528].
- Empty session folder: `No sessions in current folder. Press Tab to view all.` [picker:1862].
- **Walk mode:** `kitty-pty`.

----

#### [STORY-078] Short Flow: Schedule, Inspect and Remove a Cron Job

- **Source ID:** `TMP-10-25`
- **Canonical Walk Mode:** `shell`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Mina, who wants a daily summary run without leaving a scheduler behind.
- **Goal:** Add a job, see it listed, install the OS scheduler, then remove everything and leave the crontab as it was.
- **Preconditions:** No existing crontab (`crontab -l` prints `no crontab for user`); `TYPO_AGENT_DIR` points at a scratch folder.
- **Ideal path:** 5.
- **Alternate paths:** `typo guide schedule` (STORY-080).

##### Steps
1. `typo cron add 5m "say hello" --name j1` → `Added j-<8 hex> (j1). Next run in 4m.` and `Nothing runs these yet: ... typo cron install`. `crontab -l` is still empty.
2. `typo cron list` → one row `j-... j1 [5m] next in 4m · never run`; `typo cron next 3` lists upcoming runs.
3. `typo cron install` → `Installed. cron runs '<binary> cron tick' every minute.` plus a note that scheduled runs do not see shell environment variables. `crontab -l` now has one `* * * * * PATH=... TYPO_AGENT_DIR=... <binary> cron tick` line; `typo cron status` → `scheduler installed`, `jobs 1 (1 active)`.
4. `typo cron uninstall` → `Uninstalled.`; `typo cron rm all` → `Removed N jobs.`
5. `crontab -l` → `no crontab for user` again. `automation/jobs.json` and `tick.log` are mode 0600, the `automation` folder is 0700.

##### Variations
- Unicode prompt (`héllo 日本語 🎉`) with `'0 9 * * 1-5'` is accepted: `Next run in 1d 6h`.
- Prompt from stdin (`-`) is the route for very long prompts.

##### Edge Cases
- Bad schedule `bogus` → `Invalid schedule ... use an interval like 5m/30s/2h or a 5-field cron expression`, exit 1. `61 25 * * *` → `Cron value 61 out of range 0..=59`. `0s` is rejected the same way as `bogus`.
- A 200 KB prompt as an argument fails with the OS error `Argument list too long`.
- Adding a second job named `j1` succeeds; `typo cron show j1` then fails with `Several jobs are named j1; use an id.`
- `--name ""` is accepted and silently falls back to the first words of the prompt.
- **Walk mode:** `shell`.

----

#### [STORY-079] Short Flow: Create, Fire and Remove a Trigger

- **Source ID:** `TMP-10-26`
- **Canonical Walk Mode:** `shell`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev, who wants GitHub or a script to start a read-only run.
- **Goal:** Define a trigger, check its auth, fire it locally and clean up including its token.
- **Preconditions:** Scratch `TYPO_AGENT_DIR`; no triggers.
- **Ideal path:** 6.
- **Alternate paths:** `typo secret` (STORY-081).

##### Steps
1. `typo trigger list` → `No triggers. Add one with: typo trigger add deploy '...'`.
2. `typo trigger add t1 'summarize {{body.msg}}'` → `Added trigger t1: POST /trigger/t1` and `A bearer token was generated and stored in the vault as TYPO_TRIGGER_T1_TOKEN`. `triggers.json` and `secrets.json` are mode 0600.
3. `typo trigger list` → `t1  POST /trigger/t1  · token TYPO_TRIGGER_T1_TOKEN · read-only · <cwd>`.
4. `typo trigger fire t1 --data '{"msg":"hi"}'` → prints a run header (`# permission mode: read-only · timeout: 1800s`, the prompt) and the result. The run log under `automation/runs/trigger-t1/` is mode 0600 in a 0700 folder. Without a provider key it ends `# failed (exit 1)`.
5. `typo trigger serve --port 7790` then `curl -X POST :7790/trigger/t1` with no token or a wrong token → `401 Unauthorized`; a GET → `405`. `--bind 0.0.0.0` prints a warning about cleartext tokens.
6. `typo trigger rm t1` → `Removed t1.` The generated token stays in the vault: remove it with `typo secret rm TYPO_TRIGGER_T1_TOKEN`.

##### Variations
- Re-adding `t1` with a new prompt prints `Updated trigger t1 (kept its existing credentials)`.

##### Edge Cases
- Name `bad name!` → `A trigger name is letters, digits, - and _ (at most 64).`, exit 1.
- `--permission-mode bogus` and `--port 99999` are rejected with clear messages; `fire nope` → `No trigger nope`; `fire --data '{bad'` exits 1.
- `--token-secret NOPE` for a secret that does not exist is accepted and listed as `token NOPE`.
- **Walk mode:** `shell`.

----

#### [STORY-080] Short Flow: Read Built-in Guide Topics

- **Source ID:** `TMP-10-27`
- **Canonical Walk Mode:** `shell`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Sam, who asks the tool how it works instead of searching the web.
- **Goal:** List topics, read one, and save it to a file.
- **Preconditions:** None.
- **Ideal path:** 3.
- **Alternate paths:** `typo --help`.

##### Steps
1. `typo guide` → `# Typo guide` and a list of 11 topics (settings, tools, mcp, skills, secrets, subagents, hooks, schedule, statusline, permissions, automation) plus where files live.
2. `typo guide secrets > g.txt` → exit 0; the file has zero escape characters and starts `# Secrets (passwords, tokens, API keys)`.
3. `typo guide schedule` → covers `typo cron` and `typo trigger`.

##### Edge Cases
- Unknown topic (`nope`, `SECRETS`, `../etc/passwd`) → `No guide topic X. Topics: ...`, exit 1. Topic names are case-sensitive.
- Extra arguments (`typo guide secrets extra`) are ignored, exit 0.
- **Walk mode:** `shell`.

----

#### [STORY-081] Short Flow: Store, Use and Remove a Secret

- **Source ID:** `TMP-10-28`
- **Canonical Walk Mode:** `shell`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Ana, who needs a token out of her shell history.
- **Goal:** Store a value, run a command with it, then delete it.
- **Preconditions:** Scratch `TYPO_AGENT_DIR`; synthetic value only.
- **Ideal path:** 5.
- **Alternate paths:** `--clipboard` (not exercised).

##### Steps
1. `printf synthetic123 | typo secret set TEST_SECRET --stdin` → `Stored TEST_SECRET (12 characters).` The value is not echoed.
2. `typo secret list` / `--json` → name, length, update time only.
3. `typo secret get TEST_SECRET` into a pipe prints the exact bytes with no trailing newline; on a terminal it refuses unless `--show`.
4. `typo secret run TEST_SECRET -- sh -c 'echo ${#TEST_SECRET}'` → `12`. While `typo secret run ... -- sleep 3` runs, `ps -eo args` does not contain the value.
5. `typo secret rm TEST_SECRET` → `Removed TEST_SECRET.`; a second `rm` → `No secret named TEST_SECRET.`, exit 1.

##### Edge Cases
- Names `bad name`, `""` and a 5000-character name are rejected (`A secret name is letters, digits and underscores, starting with a letter or underscore.`; the long name was rejected, exit 1). An empty value → `The value is empty, so nothing was stored.`
- `secrets.json` is mode 0600 but holds the value in plain text.
- `typo secret get NOPE` → `No secret named NOPE.`, exit 1.
- **Walk mode:** `shell`.

----

#### [STORY-082] Short Flow: Inspect Peers, Tasks and Speed Mode

- **Source ID:** `TMP-10-29`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Lee, on OpenRouter, checking what the session is doing and trying fast mode.
- **Goal:** Read the empty states of `/peers` and `/tasks`, toggle `/fast`, and use a bad argument.
- **Preconditions:** Fresh session, nothing running, OpenRouter model. Run at 100x30 and 40x15, in fullscreen and `--tui-mode regular`.
- **Ideal path:** 4.
- **Alternate paths:** `/subagents` is an alias for `/tasks`.

##### Steps
1. `/peers` → `Peers & Messaging Bus  depth 0/3`, `Workspace peer bus: disabled (run /peers on or pass --peer-bus ...)`, `Same-folder sessions: none discovered`, `Subagents in tree: 0 total (0 running)`.
2. `/tasks` → `TASK BROWSER filter=ALL  0 total · 0 running · 0 msgs`, with no subagents, no peers and the peer bus off, no browser opens: one notice `No subagent tasks yet. They appear here when the agent starts subagents.` (STORY-102) [inter:/tasks arm]. After `/peers on`, or with records, the browser opens: `No tasks in this session.` in the list pane; at 40x15 the hint shortens to `↑↓ O Tab M X Esc close`; `Esc` closes it.
3. `/fast` → `Speed mode: fast saved · inactive on openrouter (openai-completions) (Responses/Anthropic only)`; the footer still shows `openai/gpt-4o-mini` and nothing else changes. `/fast` again → `Speed mode: standard (off)`; `settings.json` ends with `serviceTier: off`.
4. `/fast bogus` → `Usage: /fast [off|fast|ultrafast|priority|flex|spark]  (no args toggles/cycles fast mode)`.

##### Edge Cases
- A shell command run through the bash tool with `sleep 120` was a foreground call; `/tasks` showed 0 tasks, so it lists subagents, not shell commands.
- In inline mode at 40 columns the messages break in the middle of words (`op` / `enrouter`); fullscreen wraps on word boundaries.
- **Walk mode:** `kitty-pty`.

----

#### [STORY-083] Short Flow: Check for Updates Without Being Overwritten

- **Source ID:** `TMP-10-30`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Ravi, running a cargo-built binary, who wants no surprise replacement.
- **Goal:** Run `/update` online and offline and confirm the binary is untouched.
- **Preconditions:** A copy of the dev binary; `HTTPS_PROXY=127.0.0.1:9` for the offline run.
- **Ideal path:** 2.
- **Alternate paths:** `TYPO_AUTO_UPDATE=off|notify|install` or the `autoUpdate` setting (default `install`; a misspelling means `notify`; development builds are never replaced).

##### Steps
1. Offline, `/update` → `Typo v0.1.4 (FreePi protocol v0.6.28)`, `Self-update skipped/failed: The latest typo version response has no version`, then `You can also update manually via npx -y free-typo-code@latest or cargo install --locked --force free-typo-code`.
2. Quit; `cmp` the binary against the original copy → identical.

##### Edge Cases
- The offline message does not say the network is unreachable. The online `/update` was not observed (the session was busy).
- **Walk mode:** `kitty-pty`.

---

> **Added 2026-12-06 (`STORY-084`–`STORY-092`).** Source key additions: `footer` = `src/footer.rs`, `tasks` = `src/tasks_loop.rs`, `shell` = `src/shell.rs`. Code-reading only; line numbers at `HEAD` of `/Users/dennison/develop/typo-wt-r4`.

#### [STORY-084] Footer Permission-Mode Badge

- **Source ID:** `TMP-10-31`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Marcus, who switches between modes and wants to see the current one without typing `/permissions`.
- **Goal:** Read the active mode from the footer at any moment.
- **Preconditions:** interactive session, any terminal at least `80x24`; `permissionMode` unset (unrestricted).
- **Ideal path:** 2 (`/permissions ask`, glance at footer).
- **Alternate paths:** `--permission-mode read-only` at launch.

##### Steps
1. Launch `typo` → footer stats line (line 2) starts with the usual token/cost stats and has no mode text [footer:381-383, test `non_default_permission_mode_leads_the_stats_line` at footer:1055].
2. `/permissions ask` `Enter` → notice ``Permission mode set to `ask` until typo exits.`` [inter:1820-1824]; the stats line now begins with `ask mode ` in the warning colour, before the stats [footer:534-537].
3. `/permissions auto`, then `/permissions read-only` → badge reads `auto mode`, then `read-only mode` [footer:381-383, `PermissionMode::as_str`].
4. `/permissions unrestricted` → the badge disappears (only the non-default modes are shown) [footer:382].

##### Variations
- `--permission-mode ask` at launch shows the badge from the first frame [agent:1400].
- Narrow terminal (`40x24`): the badge is first on the line so truncation cuts the stats from the end, never the badge [footer:535 comment].

##### Edge Cases
- The badge is repainted after `/new`, `/resume` and `/fork` because the mode carries over (STORY-086).
- Badge position when a background-shell count or custom status line is also present: shells text is added after the badge (footer:538-541); exact ordering on screen **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-085] `/permissions save` Keeps the Mode for Future Runs

- **Source ID:** `TMP-10-32`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Priya, who decided ask mode should be her default everywhere.
- **Goal:** Persist the current mode without opening `/settings`.
- **Preconditions:** a writable global `settings.json`; session in `ask` mode (`/permissions ask`).
- **Ideal path:** 1 (`/permissions save`).
- **Alternate paths:** `/settings` → `permissionMode` (STORY-057).

##### Steps
1. `/permissions save` `Enter` → global `settings.json` gets `permissionMode: "ask"` and the notice ``Saved `ask` as permissionMode in settings.json; new typo runs start in it.`` [inter:1801-1812].
2. Quit and relaunch `typo` → footer shows `ask mode` (STORY-084) and `/permissions` reports `Permissions mode: ask` [inter:1767-1776].
3. In a folder whose trusted `.pi/settings.json` sets `permissionMode: read-only`, run `/permissions save` while in `ask` → the notice adds a second line ``This project's settings set permissionMode to `read-only`, which wins here.`` [inter:1813-1816].
4. Launch with `typo --permission-mode auto`, run `/permissions save` (mode is `auto`, so no note) then `/permissions ask`, `/permissions save` → extra line ``This run's --permission-mode `auto` still applies on /permissions reload.`` [inter:1817-1819].

##### Variations
- `/permissions` status text now ends with "/permissions save keeps the current mode for future runs." [inter:1776].

##### Edge Cases
- The notes appear only when the competing value differs from the saved mode [inter:1813, 1817].
- Whether `save` of `unrestricted` writes `"unrestricted"` or removes the key: it writes the string [inter:1803-1805]; a read-only or corrupt `settings.json` error path **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-086] Permission Mode Survives `/new`, `/clear`, `/resume`, `/fork`; `/permissions reload` Honours `--permission-mode`

- **Source ID:** `TMP-10-33`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Lena, who started with `--permission-mode read-only` and switches sessions while reviewing.
- **Goal:** Never fall back silently to a looser mode when the session changes.
- **Preconditions:** `typo --permission-mode read-only`, settings `permissionMode: ask`; at least two saved sessions.
- **Ideal path:** 4.
- **Alternate paths:** `typo -r` at launch (a new process re-reads the configured mode instead).

##### Steps
1. `/permissions ask` → badge `ask mode` (STORY-084).
2. `/new` (or `/clear`) → new session; badge and `/permissions` still say `ask` [agent:2018-2023, inter:1972].
3. `/resume` and pick another session → still `ask` [inter:1533]. `/fork` and `/clone` → still `ask` [inter:1908, 1931].
4. `/permissions reload` → returns to the configured mode: the `--permission-mode read-only` flag wins over the `ask` setting, as at startup [inter:1791-1792]; notice `Reloaded permissions.` plus summary.

##### Variations
- Session-approved tools (`Allow all bash commands until you exit`) also survive reload [inter:1785, 1793].
- `session import` path (`inter:1452`) also uses `replace_session`; mode carry-over there **unverified** in a run.

##### Edge Cases
- Only the mode carries over; allow/deny rules are reloaded from the new session's folder [agent:2018-2020 comment].
- A trusted project `permissions.json` in the new folder can still tighten rules (STORY-057).
- Without the flag, reload returns to the `settings` value, not the in-session mode.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-087] `/tree` Marks the Active Path; `Ctrl+O` Keeps a Hidden Selection

- **Source ID:** `TMP-10-34`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Noor, with a long session whose current leaf is a label or model change.
- **Goal:** See where she is on the tree and flip filters without losing her place.
- **Preconditions:** session with two branches, tool calls, a label and a `/model` change after the last message.
- **Ideal path:** 4.
- **Alternate paths:** `Esc` `Esc` on an empty editor.

##### Steps
1. `/tree` `Enter` → every entry on the path from root to the leaf has `• ` before it, not only the leaf; entries on the other branch have none [tree:324-330, 380-382, 27, 406].
2. The marker still shows on the ancestors when the leaf itself is a label or model change hidden by the filter [tree:322-323 comment].
3. Move to a tool-result row and press `Ctrl+U` (user-only), which hides it → the cursor falls back to an ancestor or the first row; press `Ctrl+D` (or `Ctrl+O` round to `default`) → the cursor returns to the same tool-result row [tree:446-453].
4. Press `Ctrl+O` four times → filter cycles `default` → `no-tools` → `user-only` → `labeled-only` → `all`; the original entry is selected again whenever it is visible [tree:444-453].

##### Variations
- Same behaviour in inline and fullscreen modes (full-screen selector in both).

##### Edge Cases
- If the remembered entry is hidden in every filter state (cannot happen in `all`), the cursor stays on the fallback row.
- Typing in `Search:` and clearing it restores the remembered selection: **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-088] `/resume` Header Keeps `(k/N)` on Narrow Terminals

- **Source ID:** `TMP-10-35`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Lena in a 40-column tmux pane.
- **Goal:** Know which session of how many is selected.
- **Preconditions:** at least 12 sessions; pane resized to `40x20`, then `80x24`.
- **Ideal path:** 2.
- **Alternate paths:** `typo -r`.

##### Steps
1. At `80x24`, `/resume` `Enter` → header `Resume Session (Current Folder)  … ◉ Current Folder | ○ All  Name: All  Order: forks nested (1/12)` fits in one line (90 columns are needed with the title, so at `80x24` the title is dropped and the right side, 58 columns, remains) [picker:resume_header].
2. At `40x20` repeat → whole parts drop (title, then `Sort:`, then `Name:`, then the inactive scope) and `(1/12)` stays whole [picker:resume_header].
3. Press `Down` three times → the counter becomes `(4/12)` [picker:1938].

##### Variations
- Pane narrower than counter plus 8 columns: the whole header is clipped as one string, so the counter may be cut [picker:1943-1944].

##### Edge Cases
- Empty list: no counter (STORY-059 empty-state hints) [picker:1935-1936].
- **Walk mode:** `tmux` (`tmux resize-pane -x 40 -y 20`).

---

#### [STORY-089] Hidden-Lines Shell Approval Starts on Deny; Dialogs Repaint After 150 ms

- **Source ID:** `TMP-10-36`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Priya, reviewing a long generated shell script.
- **Goal:** Not approve a command whose later lines she cannot see, and always see the dialog appear.
- **Preconditions:** ask mode; a model prompt that makes `bash` run a script of at least 15 lines.
- **Ideal path:** 2.
- **Alternate paths:** `powershell` tool on Windows (same rule).

##### Steps
1. The model calls `bash` with a long script → dialog preview ends with `  … N more lines` [perm:1666-1670].
2. The highlight starts on `Deny` (option index 2), even when the terminal is tall enough that the preview was not cut by the screen [perm:1664-1680, `select_dialog_with_message(..., Some(2), hidden_command)`]. A bare `Enter` denies.
3. `Up` twice then `Enter` allows once; or deny and re-ask for a shorter command.
4. Right after the dialog opens, wait 150 ms without pressing a key → the dialog is painted once more, so a frame drawn by the editor just before cannot hide it [picker:462-480, `settle_due`, `next_key`].

##### Variations
- A short command (no `more lines` row) opens on `Allow once` (STORY-058).
- `edit` also starts on `Deny` when its diff preview has hidden lines (`hidden_command` covers `bash`, `powershell`, `edit`); `write` keeps the earlier cut-based default (STORY-058) [perm:prompt_user_approval].

##### Edge Cases
- The check reads the last preview line only: a preview that legitimately ends in `… x more lines` text produced by the command itself is misjudged (conservative, lands on Deny).
- Whether the 150 ms repaint is visible as a flicker: **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-090] `/goal --max N` Without an Objective; Goal and Todo Panel Header

- **Source ID:** `TMP-10-37`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev who mistypes `/goal --max 3` and presses `Enter`.
- **Goal:** Get a usage message instead of a goal called "--max 3", then read the panel header of a real goal.
- **Preconditions:** real provider.
- **Ideal path:** 3.
- **Alternate paths:** `/goal status`.

##### Steps
1. `/goal --max 3` `Enter` → error `Usage: /goal [--max N] <objective> | /goal status | /goal stop`; no turn starts [inter:1696-1711].
2. Same for `/goal --max x fix it` (bad N) → the same usage error [inter:1704-1709].
3. `/goal --max 3 make cargo test pass` → ``Goal mode started · up to 3 follow-up turns · /goal stop ends it`` and a panel line ` ◆ Goal (step 1/4): make cargo test pass` appears [tasks:311-326].
4. `/todo add Reproduce the bug` → header becomes ` ◆ Goal (0/1 done · step 1/4): make cargo test pass` and the item is listed below (up to 5 items) [tasks:312-318, 345-353].
5. `/goal stop` → `Goal mode stopped.`; with only unfinished todos the header is ` ☑ Todos (0/1)` [tasks:337-338].

##### Variations
- More than 5 todos: header names the current item, ` ☑ Todos (d/t): <icon> <title>`, and no item rows [tasks:340-345].

##### Edge Cases
- All todos done and no goal: the panel is empty [tasks:301-303].
- Step counter is `continuations_used + 1` of `max + 1`; panel placement inline vs fullscreen **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-091] Shell Tools Find `typo` Through the End of PATH

- **Source ID:** `TMP-10-38`
- **Canonical Walk Mode:** `cli`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Ravi, running a freshly built binary that is not on his PATH.
- **Goal:** Let `/dream` and the built-in `typo` skill run `typo …` from the agent's shell.
- **Preconditions:** `typo` binary in a folder not on `PATH`; no other `typo` on `PATH`.
- **Ideal path:** 2.
- **Alternate paths:** none.

##### Steps
1. Launch the binary by absolute path; ask the model to run `command -v typo` → it prints the binary's own path [shell:652-666].
2. Install an older `typo` earlier on `PATH` and repeat → the older one is found first, because typo's folder is appended last [shell:654-656 comment].
3. Ask it to run `echo $PATH` → typo's folder is the last element, and the agent folder's `bin` stays first [shell:652-653].

##### Variations
- If the folder is already on `PATH`, it is not added twice [shell:659].

##### Edge Cases
- Windows path separator and `.exe` lookup: **unverified**.
- Background shells (`/shells`) share this setup: **unverified**.
- **Walk mode:** `cli`.

---

#### [STORY-092] Long Flow: Tighten, Save and Carry a Permission Mode Through a Session Change

- **Source ID:** `TMP-10-39`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Priya, who just joined a repo that has a project setting `permissionMode: read-only` and wants ask mode day to day.
- **Goal:** Pick ask mode, see it at all times, keep it across `/new` and `/resume`, save it, and run a goal safely.
- **Preconditions:** trusted repo `/work/payments-api`; global settings with no `permissionMode`; project `.pi/settings.json` with `permissionMode: read-only`; two saved sessions; terminal `100x30`.
- **Ideal path:** 16.
- **Alternate paths:** pass `--permission-mode ask` instead of steps 2-3.

##### Steps
1. `typo` in the repo → footer begins `read-only mode` (project setting) [STORY-084].
2. `/permissions ask` → `ask mode` in the footer [STORY-084].
3. `/permissions save` → saved note plus ``This project's settings set permissionMode to `read-only`, which wins here.`` [STORY-085].
4. `/new` → still `ask mode` [STORY-086].
5. `/goal --max 3` `Enter` → usage error, no turn [STORY-090]. Then `/goal --max 3 make cargo test pass`.
6. Model runs a 20-line `bash` script → dialog opens on `Deny`; she reads the `… N more lines` row, denies, asks for a smaller command [STORY-089].
7. Model proposes `cargo test -q` → dialog opens on `Allow once`; she picks `Allow all bash commands until you exit`.
8. Model runs `typo cron list` to check jobs → works through the end of PATH [STORY-091] (needs approval first if `bash` is not session-allowed).
9. `/goal stop`; `/tree` → entries on the active path carry `• `; `Ctrl+U` then `Ctrl+D` returns the cursor to her row [STORY-087]. `Esc`.
10. Narrow the pane to `40x20`; `/resume` → header keeps `(k/N)` [STORY-088]; pick the other session → `ask mode` still shown [STORY-086].
11. `/permissions reload` → returns to the project setting `read-only` (no flag), footer `read-only mode` [STORY-086]; `/permissions ask` again.

##### Variations
- Launch with `--permission-mode ask`: step 11 reload returns to `ask`; step 3's note becomes the flag line [inter:1817-1819].
- Inline mode: notices print into scrollback.

##### Edge Cases
- Step 3 wins-here claim: whether the project setting is applied before `/permissions ask` at startup in an untrusted folder **unverified** (untrusted folders ignore project settings).
- **Walk mode:** `kitty-pty` against a real provider.

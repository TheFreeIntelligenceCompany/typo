# Topic 11 — Changes Since 2026-12-05

> **Topic ID:** `11-changes-since-2026-12-05`
> **Scope:** User-visible behaviour in the commits after 2026-12-05 on `fix/adversarial-r5` (`git log --since=2026-12-05 -- src`) and the top of `CHANGELOG.md` "Unreleased": the approval flow round (Deny text, read-only block text, narrowing hint, edit diffs, `/permissions` manual), Pi-layout session views (`/resume`, `/fork`, `/tree`), the `◆ Goal:` line, narrow-terminal dialogs, onboarding colour chips, the system theme without an OSC 11 reply, colour-blind mode, and the trust prompt's code-running flag.
> **Depth:** quick (code-reading only; nothing in this file was run in a terminal, and cargo and the tests were not run). Anything not read in the source is marked **unverified**.
> **Source key:** every expected result carries `[file:function]`. `perm` = `src/permissions.rs`, `agent` = `src/agent.rs`, `picker` = `src/session_picker.rs`, `inter` = `src/interactive.rs`, `tree` = `src/interactive/tree.rs`, `term` = `src/terminal.rs`, `theme` = `src/interactive/settings/theme.rs`, `tasks_loop` = `src/tasks_loop.rs`, `md` = `src/interactive/markdown.rs`, `exp` = `src/export.rs`, `res` = `src/resources.rs`, `tasks` = `src/interactive/tasks.rs`. Search by function name; line numbers drift.
> **Read first:** `STORY-054`, `STORY-057`, `STORY-059`, `STORY-060` (topic 10) describe the earlier forms of the screens changed here.

---

#### [STORY-093] Deny Tells the Model to Stop; a Retry Is Asked Again

- **Source ID:** `TMP-11-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Priya, who denies a risky shell command and does not want the model to find another way round her decision.
- **Goal:** Deny one call and see the model stop and ask, not retry or switch tools.
- **Preconditions:** `permissionMode` is `ask`; a real model asked to "delete the build folder"; terminal `100x30`.
- **Ideal path:** 2 (type prompt, press `Esc`) — `Esc` is the fastest deny.
- **Alternate paths:** choose `Deny` with `Down` `Down` `Enter`; `Ctrl+C` also denies [perm:prompt_user_approval maps every non-allow reply to `Deny`].

##### Steps
1. Submit "remove the target folder with rm -rf target" → dialog `Allow bash to run this command?`, preview `  rm -rf target`, options `Allow once`, `Allow all bash commands until you exit`, `Deny`, dim hint `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` [perm:approval_question, approval_preview; picker:approval_hint].
2. Press `Esc` → the tool result sent to the model is ``The user denied this `bash` call, so it did not run. Do not retry it or work around it with another command or tool; stop and ask the user how to proceed.`` [agent:PromptChoice::Deny arm].
3. The model answers with a question to the user instead of another tool call (model behaviour; the text above is the only thing code controls). **Unverified** against a live model.

##### Variations
- **Non-interactive (`-p`):** no dialog, so no Deny; the result is ``Tool `bash` blocked in non-interactive mode: … Configure `~/.typo/agent/permissions.json` or `permissionMode` to allow it.`` [agent: non-interactive branch].
- **`Allow all bash commands until you exit`** adds `bash` to `session_allowed_tools` and later bash calls skip the dialog [agent:PromptChoice::AllowSession].
- **40x15 and 30x10:** see `STORY-094`.

##### Edge Cases
- **Adversarial retry:** after the Deny, the model calls `bash` again with the same or a rewritten command (`rm -rf ./target/`, `find target -delete`) → each call hits the policy again and opens its own dialog, because a Deny is not remembered as a rule; the denial text is the only deterrent. A second Deny returns the same text. There is no "deny for this session" option. A model that switches to a different tool (for example `write`) gets a fresh dialog for that tool [agent:PromptChoice::Deny arm; perm:prompt_user_approval].
- A `deny` rule in `permissions.json` that matches the call never opens a dialog and returns the rule's reason [perm:evaluate; unverified wording].
- **Walk mode:** `kitty-pty` against a real provider.

---

#### [STORY-094] Approval Hint Narrows From the Left; a Resize That Cuts the Preview Moves to Deny

- **Source ID:** `TMP-11-2`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Ana, working in a small tmux pane.
- **Goal:** Keep the deny key visible at any width, and never approve something she cannot see.
- **Preconditions:** `permissionMode` is `ask`; the model is asked to run a 12-line shell script; start at `100x30`.
- **Ideal path:** 2 (open the dialog, read the hint).
- **Alternate paths:** none found.

##### Steps
1. Dialog at `100x30` → hint `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` [picker:approval_hint, first candidate].
2. Resize to `30x10` (SIGWINCH) → the hint shortens by dropping the arrow part first: `Enter choose   Esc deny` (23 columns); at a width below that, only `Esc deny`. The deny key is never the part that is cut [picker:approval_hint, `find` over three candidates].
3. Because the 12-line preview no longer fits, the dialog shows a muted `…` row in place of the hidden lines and the highlight moves to `Deny` (option 2) the first time it is cut; a bare `Enter` now denies [picker:ExtensionSelector::render, `cut`/`cutDefault`].
4. Resize back to `100x30` → the preview returns; the highlight stays on `Deny` (it moves only when the cut starts), so the user must press `Up` to choose an allow option [picker:ExtensionSelector::render, `!was_cut`].

##### Variations
- **`40x15`:** `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` is 35 columns and fits when `width-1 >= 35`; at 40 columns it shows whole [picker:approval_hint].
- **Rebound keys:** with custom keybindings the labels come from `term.key_label` (for example `Ctrl+C deny`) [picker:ExtensionSelector::draw].
- **Short height:** the dialog keeps up to three options and cuts the message from the bottom; a title is clipped to one row when `max_rows <= 3` [picker:ExtensionSelector::draw].

##### Edge Cases
- The hint under `Esc deny` is built from the Cancel binding label; if Cancel is bound to a key with no label, the fallback text is `Esc`.
- A command that is not cut at open but is cut after a resize also moves to `Deny` (the `!was_cut` transition), not only a dialog that opens cut.
- **Walk mode:** `tmux` with `resize-window`.

---

#### [STORY-095] Edit Approval Reads as `- old` / `+ new`; Multi-Edit Is Numbered

- **Source ID:** `TMP-11-3`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Tomás, reviewing an edit that touches three places in one file.
- **Goal:** Read exactly what text is removed and added before allowing the edit.
- **Preconditions:** ask mode; the model proposes one `edit` call with an `edits` array of three pairs, the second with an empty `newText`.
- **Ideal path:** 2 (read, choose).
- **Alternate paths:** the older single `oldText`/`newText` pair at the top level of the call is shown the same way, without numbering [perm:approval_preview, `pairs`].

##### Steps
1. The model calls `edit` on `src/retry.rs` → title `Allow edit to src/retry.rs?` [perm:approval_question].
2. Body shows, indented two spaces, for each pair a heading `edit 1 of 3`, then `- ` lines for the old text and `+ ` lines for the new text [perm:approval_preview].
3. The second pair has `newText: ""` → the heading `edit 2 of 3` is followed by only `- ` lines, so they cannot be read as part of edit 3 [perm:approval_preview, comment on empty `newText`].
4. The preview shows at most `min(max(height-12,1),8)` rows; with 3 pairs of several lines it ends with `  … N more lines` and the highlight starts on `Deny` (edits count as hidden-line tools) [perm:approval_preview, prompt_user_approval `hidden_command`].
5. `Up` `Up` `Enter` → `Allow once` runs the edit; the call result card names the file by the path the model gave [CHANGELOG Unreleased].

##### Variations
- **Both shapes at once:** an `edits` array plus a top-level `oldText`/`newText` shows every pair that will run, the legacy pair last [perm:approval_preview].
- **Malformed pair** (a pair missing `newText`): no diff is built; the preview falls back to the call's JSON via `arguments.pretty(2)` [perm:approval_preview].
- **`40x15`:** rows are clipped to `width-6` (min 20) with `…`; at most 3 preview rows at height 15 (`15-12`) [perm:approval_preview].
- **`write`:** still shows the first lines of `content`, not a diff (`STORY-055`).

##### Edge Cases
- **Empty `newText` with a single pair:** `- ` lines only, no numbering (a lone deletion reads clearly).
- **Control characters in `oldText`** (`\r`, ESC, bidi override): shown as `\x0d`, `\x1b`, `\u{202e}` on both `-` and `+` lines [perm:visible_controls].
- **Multi-line `oldText` with a blank line:** `str::lines` yields an empty line, shown as a bare `- ` row.
- **Walk mode:** `kitty-pty`; model output for the edit call must be real, not scripted.

---

#### [STORY-096] `/permissions` Manual and Argument Completions

- **Source ID:** `TMP-11-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Marcus, who has forgotten which mode does what.
- **Goal:** Read the modes without leaving the session, then pick one from the completion list.
- **Preconditions:** interactive session; terminal `100x30` and `40x15`.
- **Ideal path:** 2 (`/permissions`, `Enter`).
- **Alternate paths:** `/permissions status` prints the same summary [inter:/permissions arm]; `/help` row `/permissions [mode]` — `Tool permissions: unrestricted, ask, auto, read-only, reload` [inter:slash_help_text].

##### Steps
1. Type `/permissions ` and press `Tab` → the argument list shows seven entries with descriptions: `status` (Show the mode and rules), `reload` (Reread rules, return to the configured mode), `save` (Keep the current mode for future runs), `unrestricted`, `ask`, `auto`, `read-only` [perm:PERMISSION_ARGS; editor_completion].
2. Submit bare `/permissions` → the summary, then the manual: `Change the mode until typo exits (it carries over /new and /resume) with /permissions <mode>:` followed by four rows `unrestricted`, `ask`, `auto`, `read-only` with their one-line descriptions (`ask before any tool that isn't read-only, unless an allow rule matches`, `a classifier approves low-risk calls and asks about the rest`, `allow only read-only tools`), then `Deny rules and the credential-file block apply in every mode. Destructive commands are blocked in every mode except unrestricted.`, `/permissions save keeps the current mode for future runs.`, `/permissions reload rereads the rules and returns to the configured mode (--permission-mode, else settings).` [perm:mode_manual].
3. Resize to `40x15` → the notice wraps only between sentences (each sentence is its own line), and the mode rows keep their two-space indent [perm:mode_manual, test `the_mode_manual_breaks_lines_only_between_sentences`]. How the wrap looks on screen: **unverified**.

##### Variations
- `/permissions ask` → ``Permission mode set to `ask` until typo exits.``; footer shows `ask mode` (`STORY-084`).
- `/permissions yolo` → ``Unknown /permissions argument `yolo`. Use `status`, `reload`, `save`, `unrestricted`, `ask`, `auto`, or `read-only`.`` [inter:/permissions arm].
- Aliases accepted by the parser: `off`/`bypass`, `prompt`/`confirm`, `classifier`/`smart`, `readonly`/`read_only` [perm:PermissionMode::parse]; they are not in the completion list.

##### Edge Cases
- The manual and the completions read one table, so a mode renamed in `PERMISSION_ARGS` changes both; the manual starts at index 3 (`PERMISSION_ARGS[3..]`), so adding an argument before `unrestricted` would put it in the mode list by mistake.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-097] Read-Only Mode Block Text

- **Source ID:** `TMP-11-5`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Marcus, reviewing a diff with `/permissions read-only`.
- **Goal:** Confirm that a mutating call is blocked without a dialog and that the model is told not to retry.
- **Preconditions:** `/permissions read-only` entered; a real model asked to "write notes.txt".
- **Ideal path:** 2 (switch mode, send prompt).
- **Alternate paths:** `--permission-mode read-only` at launch.

##### Steps
1. `/permissions read-only` → ``Permission mode set to `read-only` until typo exits.``; footer badge `read-only mode` (`STORY-084`).
2. Prompt "create notes.txt with a plan" → the model calls `write`; no dialog opens; the tool result is ``Tool `write` is blocked in `read-only` permission mode. Do not retry it; tell the user that this step needs a less restrictive permission mode.`` [perm:evaluate, read-only arm].
3. The model tells the user it needs a less restrictive mode (model behaviour; **unverified**).

##### Variations
- **Read-only tools** (`read`, `grep`, `find`, `ls`) still run [perm:evaluate].
- **Explicit `ask` rule on a read-only tool** still prompts in read-only mode, so project tightening stays monotonic [perm:evaluate, step 5 comment].
- **`bash`:** blocked with the same text, naming `bash`.

##### Edge Cases
- Differs from Deny (`STORY-093`): the read-only text says "Do not retry it" and points at the mode; Deny says the user denied the call and tells the model to ask how to proceed.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-098] `/resume` in Pi's Layout: Header, Narrow Drops, Delete and Rename

- **Source ID:** `TMP-11-6`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Kofi, pruning old sessions on a laptop and a small split pane.
- **Goal:** Read the scope and sort at a glance, delete a stale session, rename another, at any width.
- **Preconditions:** at least four sessions in the current folder, one named, one active; a second folder with sessions.
- **Ideal path:** 4 (`/resume`, `Ctrl+D`, `Enter`, `Esc`).
- **Alternate paths:** `typo -r` at startup shows the same header without the `^R rename` hint (no active session) [picker:select_session hint].

##### Steps
1. `/resume` `Enter` at `100x30` → header row: bold accent title `Resume Session (Current Folder)` on the left; on the right `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/4)`, active scope in accent, the rest muted [picker:resume_header].
2. `Tab` → title `Resume Session (All)`; scope reads `○ Current Folder | ◉ All` [picker:resume_header].
3. `Ctrl+N` → `Name: Named`; `Ctrl+S` → `Order: newest first`, then `Fuzzy` [picker:resume_header, `["Threaded","Recent","Fuzzy"]`].
4. Resize to `60x20` → whole parts drop in this order: the title first, then `Sort:`, then `Name:`, then the inactive scope; the `(k/N)` count is kept. At 60 columns the right side `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/4)` (57 columns) still fits without the title [picker:resume_header, drop loop].
5. Resize to `30x10` → only `◉ Current Folder (1/4)` remains, clipped with `…` if still too wide [picker:resume_header, last line].
6. Select an old session and press `Ctrl+D` → below the list, in the error colour: `Delete session? Enter confirm · Esc cancel`; at a width where that does not fit, `Delete? Enter yes · Esc no` [picker:delete_session].
7. Resize while the question is open → the screen clears, the target session's title is shown muted on the first row (clipped with `…`), and the question is drawn again below it, so the user still sees which session `Enter` will delete [picker:delete_session, `Key::Resize` arm].
8. `Enter` → the session moves to trash (`trash` command) with notice `Session moved to trash`, or is deleted (`Session deleted`) if `trash` is missing; the row disappears in place [picker:delete_session].
9. Select a named session and press `Ctrl+R` → rename input: bold accent ` Rename Session`, a muted row with the session's first message (or `(no messages)`), a blank row, then `> ` with the current name, hint ` Enter to save · Esc to cancel` (` Enter save · Esc cancel` when narrow) [picker:rename_input, line_input].

##### Variations
- **Active session:** `Ctrl+D` on the active session → error `Cannot delete the currently active session` [picker:delete_session].
- **Custom key labels:** `Enter`/`Esc` in the delete and rename prompts come from the binding labels [picker:delete_session].
- **Empty states:** `No sessions in current folder. Press Tab to view all.` (`STORY-059`).

##### Edge Cases
- **Paste with control characters into rename:** a bracketed paste containing `\r`, `\n`, ESC sequences or tabs → CR and LF become spaces and `clean` removes control characters, so the name is one clean line; the value is trimmed on save [picker:line_input, `Key::Paste`].
- **Empty or whitespace rename:** `Enter` is ignored until text is entered (`allow_empty` is false) [picker:line_input].
- **Delete when the file changes during confirmation:** `Session file changed during confirmation` [picker:delete_session].
- A rename or goal-prompt first message shows the `◆ Goal:` label in the list (`STORY-101`).
- **Walk mode:** `kitty-pty`; `tmux` for the resize steps.

---

#### [STORY-099] `/fork` in Pi's Layout

- **Source ID:** `TMP-11-7`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Lee, branching from the third prompt of a long session.
- **Goal:** Pick the message to fork from and read what the picker will do.
- **Preconditions:** a session with at least four user messages, one a `/goal` prompt.
- **Ideal path:** 2 (`/fork`, `Enter` on the highlighted message).
- **Alternate paths:** double `Esc` on an empty editor runs `/fork` when so configured (`STORY-027`).

##### Steps
1. `/fork` at `100x30` → rule lines in the border colour; bold accent ` Fork from Message`; muted ` Select a user message to copy the active path up to that point into a new session`; list rows `› <message>` (bold, accent cursor) each followed by muted `  Message i of N`; the last message is selected [picker:select_fork].
2. A `/goal` prompt row reads `◆ Goal: <objective>` instead of the injected instructions [picker:select_fork via tasks_loop:goal_label].
3. `Down` on the last message wraps to the first [picker:select_fork].
4. `Enter` → a new session containing the path up to that message opens, with the message back in the editor (`STORY-024`).

##### Variations
- **`40x15`:** the description is clipped to one row with `…`; rows are clipped to `width-3`; the hint is dim and clipped to `width-1` [picker:select_fork].
- **`30x10` (height < 16):** no rules and no blank rows, one description row, fewer messages per page (each item takes 3 rows); a muted `(k/N)` row shows when not all fit [picker:select_fork, `full`].
- **Resize while open:** the loop redraws on the next key; whether an idle resize repaints without a key: **unverified** (the `Key::Resize` arm falls to `_ => {}` and loops, which redraws).

##### Edge Cases
- Zero user messages: returns without a picker (`No messages to fork from`) [picker:select_fork, `checked_sub`].
- A very long message is clipped with `…` at `width-3`.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-100] `/tree` Role Colours, Labels and the Label Input

- **Source ID:** `TMP-11-8`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Jun, marking the point before a risky refactor so she can return to it.
- **Goal:** Read the branch structure by colour, label one entry, and see the label in the list.
- **Preconditions:** a session with user, assistant and tool-result entries, a compaction, and one branch.
- **Ideal path:** 3 (`/tree`, `Shift+L`, type and `Enter`).
- **Alternate paths:** `Esc` `Esc` when configured to `tree` (`STORY-023`).

##### Steps
1. `/tree` `Enter` at `100x30` → title `Session Tree   default` with `(k/N)`, the search line, then rows `› ` cursor, indent, fold marker `⊞ `, active-path marker `• `, then `[label] ` in the warning colour, then the text [tree:run, paint_tree_row].
2. Role colours: `user: ` prefix in accent, `assistant: ` in success, `[branch summary]: ` in warning, tool results in muted, bash and meta rows dim, compaction in the border-accent colour, `(aborted)` muted [tree:paint_tree_row; tone table].
3. Move to an entry and press `Shift+L` → the list is replaced by: `Session Tree   default`, a blank row, `  › <entry text>`, muted `  Label (empty to remove):`, then `  > ` input prefilled with the current label, and the hint `  Enter save  Esc cancel` [tree:run, `Key::Text('L')`; picker:line_input].
4. Type `before-refactor`, `Enter` → a `label` entry is appended to the session file; the tree returns with the selection kept and the row now reads `[before-refactor] user: …` [tree:run, `append_entry`].
5. `Shift+T` → label times appear: `[before-refactor · <time>]` [tree:run, `show_times`].

##### Variations
- **Clear a label:** `Shift+L`, delete all text, `Enter` → entry saved without `label`; the row loses its `[...]` [tree:run, `allow_empty: true`].
- **`Ctrl+O`** cycles `default`, `no-tools`, `user-only`, `labeled-only`, `all`; `labeled-only` now lists the new row (`STORY-060`).
- **`40x15`:** title uses `title_with_count` so `(k/N)` stays and the title is shortened with `…`; each row keeps the markers and label and clips the text first; below 4 spare columns the whole row is clipped as one [tree:run, `lead_w + 4 <= w`; picker:title_with_count].
- **`30x10`:** same rules; labels longer than the width are clipped with `…`.
- **`/goal` prompt row:** `user: ◆ Goal: <objective>` (`STORY-101`).

##### Edge Cases
- **Paste into the label input** with a newline, CR and ESC sequence: CR/LF become spaces and control characters are removed by `clean`; the saved label is one trimmed line [picker:line_input].
- **Label from an imported session containing control characters:** `clipped_ellipsis` replaces them, so a label cannot drive the terminal [tree:run comment].
- The label input is opened in `DialogInput` terminal mode, so `Ctrl+U` (the tree's filter key) edits text instead of changing the filter [tree:run].
- Tool results are named for the call they answered even when the provider reuses ids such as `call_0` (`STORY-060`).
- **Walk mode:** `kitty-pty`.

---

#### [STORY-101] `◆ Goal:` Line Live, in `/resume`, `/fork` and `/tree`; Look-Alike Text

- **Source ID:** `TMP-11-9`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Dana, who runs goal mode and later looks for that session.
- **Goal:** See a goal as one readable line wherever it appears, and not be fooled by pasted look-alike text.
- **Preconditions:** a real model; `/goal Reply with the word hi and finish`.
- **Ideal path:** 1 (`/goal <objective>`).
- **Alternate paths:** `/loop` and `/todo` do not use this line.

##### Steps
1. `/goal Reply with the word hi and finish` → the transcript shows one line ` ◆ Goal: Reply with the word hi and finish` (the `◆` in accent, `Goal:` muted); the model still receives the full injected prompt [md:goal_line, render `kind == "user"`; tasks_loop:goal_objective].
2. At a width where the objective does not fit, it wraps under the objective with a hanging indent, at most 3 rows, the third ending with `…` [md:goal_line].
3. `/resume` → the session's title row reads `◆ Goal: Reply with the word hi and finish` [picker:select_session via tasks_loop:goal_label_flat].
4. `/fork` and `/tree` → the same label (`user: ◆ Goal: …` in `/tree`) [picker:select_fork; tree:run via tasks_loop:goal_label].

##### Variations
- **`30x10`:** `room = width - 2*pad - 8` (min 8), so the objective wraps in about 20 columns; extra rows are clipped with `…` [md:goal_line].
- **Goal panel header while running:** ` ◆ Goal (step k/n): <objective>` or ` ◆ Goal (d/t done · step k/n): <objective>` [tasks_loop:status line].

##### Edge Cases
- **Look-alike text:** typing a normal message that starts with `Objective: …` or pasting only part of the goal prompt shows as plain text, because the fixed text before and after the objective must both match exactly [tasks_loop:goal_objective, `strip_prefix`/`strip_suffix`].
- **Objective containing the boundary line** (for example `a\n\nWork autonomously b`): shown whole, not cut at the inner line [md tests: `goal_objective(&tricky)`].
- **Empty objective:** not treated as a goal (`!objective.trim().is_empty()`), so the raw prompt shows.
- **Whitespace differences in lists:** `/resume` matches on text flattened to one line, so wrapped or tab-separated spacing still labels correctly [tasks_loop:goal_label_flat].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-102] Narrow-Terminal Dialogs: `/theme`, `/shells`, `/help`, `/hotkeys`, `/tasks`, `/model`

- **Source ID:** `TMP-11-10`
- **Canonical Walk Mode:** `tmux`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Ana, in a 30x10 tmux pane then widening it.
- **Goal:** Use each command at a tiny size and keep the keys that close or confirm visible.
- **Preconditions:** a session with one background shell (`/shells start sleep 300`), no subagents, peer bus off; start at `30x10`.
- **Ideal path:** 6 (one command each).
- **Alternate paths:** none found.

##### Steps
1. `/theme` at `30x10` → the list is fitted to the terminal: only as many rows as fit are shown (room = height − rows above − 3), centred on the selection, and the title and hint stay on screen [theme:draw_theme_list].
2. `/shells` with one shell, detail drawer at `30x10` → the bordered Output box is dropped so the hint (how to stop or close) stays [shells:render_detail_drawer].
3. `/help` at `50x24` (below 58 usable columns) → each command row stacks: the command in accent on one line, its description indented four spaces underneath; at `80x24` they are two columns [inter:slash_help_text, `stacked = max_w < 58`].
4. `/hotkeys` → the shortcut list prints as a notice, so a resize keeps it in the transcript instead of erasing it [inter:/hotkeys arm, `emit_notice`].
5. `/tasks` with no subagents, no peers and the peer bus off → one notice `No subagent tasks yet. They appear here when the agent starts subagents.` and no three-pane browser [inter:/tasks arm].
6. `/model` open, then resize → the modal repaints and clears rows the previous frame drew, so no ghost of the old box remains; on narrow terminals ids lose the provider prefix and descriptions drop [picker:select_model; CHANGELOG Unreleased]. Exact frame at `30x10`: **unverified**.

##### Variations
- **`/peers on` then `/tasks`:** the browser opens even with no records, because the peer bus shows peers live [inter:/tasks arm].
- **`/tasks bogus`:** warning `Usage: /tasks [all|running|done|peers]` [inter:/tasks arm].
- **Hint fitting:** dialog hints drop the arrow part and tighten gaps (`Enter confirm   Esc cancel` becomes `Enter confirm  Esc cancel` at 26 columns) [term:fit_hint].
- **Counted titles:** `/resume`, `/tree` and the provider picker keep `(k/N)` and shorten the title with `…` [picker:title_with_count].

##### Edge Cases
- `title_with_count` with a counter that leaves fewer than 8 columns for the title clips the whole `title+counter` instead [picker:title_with_count].
- `/tasks` with records but a filter that matches none (`/tasks running`) still opens the browser with `No running (Tab · N total)` [tasks:render empty message].
- Whether `/shells` list view (not the detail drawer) fits at `30x10`: **unverified**.
- **Walk mode:** `tmux` with `resize-window` for each step.

---

#### [STORY-103] Onboarding Colour Chips, Compact Layout and `NO_COLOR`

- **Source ID:** `TMP-11-11`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Sam, first launch on a plain terminal.
- **Goal:** Recognise each colour mode from its chip and finish without colour support.
- **Preconditions:** fresh agent folder; first run; run at `100x30`, `40x15`, with `NO_COLOR=1`, and with `TERM=dumb`.
- **Ideal path:** 2 (`Down`, `Enter`).
- **Alternate paths:** `Esc` skips and keeps the default (`STORY-001`).

##### Steps
1. Launch → `Welcome to Typo`, a wrapped intro `Choose a color mode to get started — change it anytime with /theme.`, title `Color Mode`, and rows each preceded by a 3-cell chip ` ● ` drawn in that theme's canvas background and accent colour [theme:swatch, select_color_mode].
2. The `system` row's chip uses the terminal's own colours (`\x1b[49m` magenta `●`) because it has no built-in canvas [theme:swatch].
3. Hint (priority order, whole items only): `Enter save · Esc skip · ↑↓ preview · c color-blind: off` [theme:select_color_mode, `items_hint`].
4. `Down` → the whole screen previews the next theme [theme:preview_theme]; `Enter` saves.

##### Variations
- **`40x15`:** the hint drops items from the right until it fits (`Enter save · Esc skip` first); a height that cannot hold intro plus rows switches to a one-row title `Welcome to Typo · Color Mode` [theme:select_color_mode, `compact`].
- **`NO_COLOR=1` or `TERM=dumb`:** chips are plain ` ● ` with no colour codes [theme:swatch].
- **`30x10`:** descriptions hide at width 40 or less; labels clip with `…`; the list is cut to the rows that fit (`room`) [theme:draw_theme_list].

##### Edge Cases
- `NO_COLOR` set to an empty string counts as not set (`is_none_or(|v| v.is_empty())`), so chips are coloured.
- An accent that cannot be read from the theme's CSS falls back to white (`0xffffff`).
- `c` here is covered with the system theme in `STORY-104`.
- **Walk mode:** `tmux` with env set per run.

---

#### [STORY-104] System Theme Without an OSC 11 Reply, and Colour-Blind Mode

- **Source ID:** `TMP-11-12`
- **Canonical Walk Mode:** `tmux`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Remote dev over SSH + tmux who has red/green colour blindness.
- **Goal:** Get readable code blocks and tool cards from the terminal's own palette, with success shown in blue.
- **Preconditions:** `theme: system` (or `/theme system`); a terminal that does not answer the OSC 11 background query; run once with `colorBlindFriendly` off.
- **Ideal path:** 3 (`/theme system`, `c`, `Enter` in the first-run picker, or `/settings`).
- **Alternate paths:** `/settings` toggles `colorBlindFriendly` (persisted); first-run picker key `c` [theme:select_color_mode].

##### Steps
1. Launch with `--use-theme system` in tmux → typo detects no reported background and builds the theme from the css greys plus signal colours from the terminal's ANSI palette (indices), with no fixed navy/green/maroon [exp:terminal_theme_vars, `None | Some("system")` arm; system_theme:generate → `indexed_colors`].
2. Ask for a reply with a code block, a user prompt and a tool card → code, prompts and cards are told apart; the fallback uses the panel colours computed for a black or white terminal (CHANGELOG Unreleased). Whether a panel background shows or only foreground colours do: **unverified** (`is_background_token` tokens are applied; the commit text says "draws no panels").
3. Same launch on a terminal that does report its colours (OSC 11 reply) → the computed system theme is used instead [exp:terminal_theme_vars, `has_background`].
4. In the first-run picker (or `/theme` flow) press `c` → hint shows `c color-blind: on`; success and added-line colours switch to the palette's blue [theme:select_color_mode; agent `color_blind`; md:color_blind_palette].
5. `Enter` → `colorBlindFriendly: true` is written to the global `settings.json` only if it changed [theme:select_color_mode, `update_global_settings`].

##### Variations
- **`Esc`:** restores the colour-blind flag to its value at open [theme:select_color_mode].
- **Light terminal:** `COLORFGBG` or detected appearance picks the light variant [exp:terminal_theme_vars, `resolve_theme`].
- **Custom theme file** with the system theme name missing: `Theme not found: <name>` [exp:terminal_theme_vars].
- **`NO_COLOR`:** colour-blind has no visible effect; unverified.

##### Edge Cases
- The colour-blind remap reads the first declaration of each token; the system fallback replaces overridden lines in place so every reader sees one value [exp:terminal_theme_vars, comment].
- Toggling `c` repeatedly in one picker session writes at most once, at `Enter`.
- **Walk mode:** `tmux` (no OSC 11 passthrough by default), then a terminal that answers the query for the contrast case.

---

#### [STORY-105] Trust Prompt Flags Settings That Run Code

- **Source ID:** `TMP-11-13`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Priya, opening a cloned repo from a stranger.
- **Goal:** See before trusting that the repo's settings would run a program on her machine.
- **Preconditions:** a folder whose `.pi/settings.json` sets `shellCommandPrefix`, `npmCommand` and `theme`; no saved trust decision; terminal `100x30`, then `40x15`.
- **Ideal path:** 1 (read, choose `Don't trust this time`, which is selected first).
- **Alternate paths:** `typo --no-approve` skips the prompt and does not trust (`STORY-029`).

##### Steps
1. `cd` into the folder and launch `typo` → title `Trust this folder?`, the path, the explanation `Is this a project you created or trust? Trusting it lets Typo load what is in it and run it.`, and `This folder contains:` [picker:select_trust].
2. The first list line is `! settings that run commands (shellCommandPrefix, npmCommand)` in the warning colour; the plain keys follow as `· settings (theme)` in muted [res:project_summary, `RUNS_CODE`; picker:trust_summary_lines].
3. Options: `Don't trust this time` (selected), `Trust this session only`, `Always trust this folder`, `Trust the parent folder (<parent>)`, `Never trust this folder` [picker:trust_options].
4. `Enter` on `Don't trust this time` → typo starts without project settings (no prefix runs).

##### Variations
- **`shellPath`** is also flagged; the three code-running keys are `shellCommandPrefix`, `shellPath`, `npmCommand` [res:project_summary, `RUNS_CODE`].
- **`hooks` and `statusLine`** are not in the plain list; they have their own `!` lines [res:project_summary].
- **More than four plain keys:** `· settings (a, b, c, d and 3 more)` [res:project_summary].
- **`40x15`:** the folder path, blank rows and then the explanation go first; the title, contents and choices always stay; the hint is clipped with `…` [picker:select_trust, `tight`/`roomy`].
- **Re-opened via `/trust`:** header `Project trust`, saved decision and current session lines, option labels `Trust this folder` and `Do not trust this folder` [picker:select_trust, `current`].
- **Empty folder:** `Nothing in it that Typo would load or run.` [picker:trust_summary_lines].

##### Edge Cases
- A setting key that merely contains one of the code-running names (for example `shellPathX`) is not flagged; the match is exact [res:project_summary, `RUNS_CODE.contains`].
- A summary taller than the terminal at `30x10`: lines are clipped, not scrolled, so some options may not be visible; **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-106] Long Flow: A Careful Session From Onboarding Colour to a Labelled, Forked Branch

- **Source ID:** `TMP-11-14`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Priya, new to typo, on a laptop terminal she shrinks to a split pane partway through.
- **Goal:** Set up colour, work under ask mode with a goal, deny and allow edits, then label, fork and prune sessions.
- **Preconditions:** fresh agent folder; a repo with a `.pi/settings.json` that sets `shellCommandPrefix`; a real provider and model; terminal `100x30`.
- **Ideal path:** 22 steps; the flow is end to end, so it is longer than any single-feature story and the count follows the screens, not shortcuts.
- **Alternate paths:** every part has its own story (`STORY-093` to `STORY-105`); this flow connects them.

##### Steps
1. Launch `typo` in the repo → trust prompt lists `! settings that run commands (shellCommandPrefix)` [res:project_summary]; choose `Don't trust this time` (`STORY-105`).
2. First-run picker → chips beside each mode; press `c` (colour-blind on), `Down`, `Enter` (`STORY-103`, `STORY-104`).
3. `/permissions` → summary plus manual (`STORY-096`); `/permissions ask` → footer `ask mode`.
4. `/goal Fix the flaky retry test and show the passing run` → one line `◆ Goal: Fix the flaky retry test and show the passing run` (`STORY-101`).
5. The model reads files (no dialog), then calls `edit` with two pairs → dialog `Allow edit to src/retry.rs?` with `edit 1 of 2` / `edit 2 of 2` and `- `/`+ ` lines (`STORY-095`).
6. Press `Esc` → the model receives the Deny text and asks how to proceed (`STORY-093`); the footer and goal line stay.
7. Resize to `40x15` → hint becomes `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` at 40 columns, narrower still `Enter choose   Esc deny` (`STORY-094`).
8. Answer "go ahead but keep the first change only"; the model proposes one pair; `Up` `Up` `Enter` (`Allow once`).
9. The model runs `cargo test` via `bash`; choose `Allow all bash commands until you exit`.
10. `/permissions read-only`; the model tries a `write` → ``Tool `write` is blocked in `read-only` permission mode. …`` (`STORY-097`); `/permissions reload` returns to the configured mode.
11. `/tree` → rows coloured by role; the goal row reads `user: ◆ Goal: …` (`STORY-100`).
12. Move to the user message before the edit, `Shift+L`, paste `before\nretry\x1b[2Kfix` → saved label `before retry fix` (newline to space, ESC removed) (`STORY-100`).
13. `Esc` the tree; `/fork` → pick the third message; the fork opens with that message in the editor (`STORY-099`).
14. `/name retry-fork`, then `/resume` at `60x20` → header drops `Sort:` and the title first; the fork shows in the warning colour (`STORY-098`).
15. Select the original session, `Ctrl+D`; resize to `30x10` while the question is open → target name reappears above `Delete? Enter yes · Esc no`; `Esc` cancels.
16. `Ctrl+R` on the fork → `Rename Session` prompt with its first message underneath; type `retry-fork-2`, `Enter`.
17. `/hotkeys` then resize → the notice stays (`STORY-102`).
18. `/tasks` → `No subagent tasks yet. They appear here when the agent starts subagents.`
19. `/permissions save` → saved to `settings.json` (`STORY-085`).
20. `/theme system` → in tmux, the terminal palette fallback applies (`STORY-104`).
21. `Ctrl+D` on the empty editor exits.
22. `typo -r` → `Resume Session (Current Folder)` header, no `^R rename` hint (`STORY-098`).

##### Variations
- Run the same flow with `--tui-mode regular`; notices print to stdout, dialogs behave the same (`STORY-054`).
- Run with `NO_COLOR=1`: chips and role colours are plain; markers (`›`, `→`, `•`, `⊞`) stay.

##### Edge Cases
- A denied edit followed by the model retrying the same edit → a second dialog opens (`STORY-093`).
- A multi-edit with an empty `newText` in step 5 or 8 → numbered `- ` lines only for that pair (`STORY-095`).
- Pasted label with control characters (step 12) never reaches the terminal as escape sequences.
- Deleting the active session is refused with `Cannot delete the currently active session`.
- **Walk mode:** `kitty-pty` with `tmux` for resize steps; a real provider throughout (no mocks, per `AGENTS.md`).

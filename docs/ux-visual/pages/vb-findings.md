# vb findings: command dialogs and overlays

Binary: ~/typo/target/debug/typo, regular TUI mode, `system` theme, 100x30 then live resize to 40x15 and 30x10, then back to 100x30. Fullscreen mode was not audited. PNGs are in /private/tmp/claude-501/s/838772252675/scratchpad/vis/vb (`<surface>-<cols>x<rows>.png`; `<surface>-small.png` joins the 40x15 and 30x10 shots). No model turns were used.

Not verified: `/hooks` with hooks configured (only the empty notice was seen); `/agent` with agents present (the two files I added under .pi/agents were not picked up in the running session); the Pi source was not diffed line by line, so "Pi parity" is marked only where the dispositions files already say so.

## Verdicts per surface

- **/model + search** (model-search-100x30.png, model-small.png, model-resized-100x30.png). 100x30: clear tabs, count in title, one selected row, full hint. 40x15: hint drops the selection and Ctrl+S entries, which is acceptable, but a stray fragment of the welcome banner's bottom border sits under the dialog. 30x10: the hint bar and bottom border are gone and list ids are cut without an ellipsis. After shrinking and growing back, a ghost copy of the dialog's old top-left corner stays at the top of the screen.
- **/scoped-models** (scoped-100x30.png, scoped-small.png). Plain unframed list; no position count or scroll indicator for a list longer than the screen; all rows show a check so enabled/disabled is not distinguishable when all are on. 40x15 keeps a usable hint; at 30x10 only two rows fit and "Esc close" is lost.
- **/settings** (settings-100x30.png, settings-small.png). Good: "(1/40)" count, description line, hint. Labels are cut without an ellipsis at 40 and 30 columns ("Color-blind frie"). Submenus: Warnings (set-warnings-100x30.png), Per-model thinking steps 1 and 2 (set-think-100x30.png, set-think2-small.png). Warnings is one item with a rule, blank spacer rows and a different layout from the parent list. Step 1 uses a "> " marker where every other list uses an arrow.
- **/theme** (theme-100x30.png, theme-ember-100x30.png, theme-small.png). Best surface: live preview with a realistic sample works and repaints on every arrow. At 40x15 the preview disappears (fine) but at 30x10 the title and the selected row scroll off the top, leaving only unselected rows.
- **/login** (login-100x30.png, login2-100x30.png, login2-small.png). Method list then provider list. At 30 columns the title shows "method:)" and "log in:  ()" because the counter is cut in the middle.
- **/provider custom** (provcustom-100x30.png, provcustom2-100x30.png, provcustom3-100x30.png). Empty input shows a grey example that looks like typed text and no cursor. The empty-submit error is dark red on black. Hint says "Enter save" on step 1 of 5.
- **/permissions** (perms-100x30.png, perms-small.png). A 20-line notice, not a dialog. Readable at 100 columns; at 40 the two-column mode table wraps into ragged text.
- **/hooks** (hooks-small.png). Empty state is one line with literal backticks.
- **/shells** (shells-100x30.png, shells-small.png). Opens straight into the detail view of the only shell. Large empty Output box with "No output yet" below it. At 30x10 the hint (including "x to stop") is gone.
- **/tasks** (tasks-100x30.png, tasks-small.png). Three large empty frames for zero tasks. 30x10 overlaps the hint with the last panel.
- **/agent** (agent-small.png). Empty-state notice only.
- **/help** (help-100x30.png, help-small.png). Good grouping at 100 columns; at 40 columns the two-column layout collapses into a mixed wrap.
- **/session** (session-100x30.png, session-small.png). Readable; wrapped continuation lines lose their hang at 40 columns.
- **/hotkeys** (hotkeys-100x30.png). Clean. But the output vanishes on a terminal resize (see H-01).
- **Slash popup** (slash-100x30.png, slashre-100x30.png, slash-small.png). Selection is clear; descriptions are cut mid-word; "/re" ranks the FreePi referrals command first.
- **@ completion** (at-100x30.png, at-small.png). Works; hidden .pi/ sorts first.

## Findings

| id | level | surface | problem | norm | evidence | sev | Pi parity? | likely file |
|---|---|---|---|---|---|---|---|---|
| VB-01 | screen | /hotkeys | Output disappears when the terminal is resized (observed: shown at 100x30, gone after resize to 40x15 and back; /session output printed earlier stays). Same pattern: /permissions and /hooks notices were gone after later overlays | I2, C3 | hotkeys-100x30.png, hotkeys-small.png | P1 | no | notice recording on resize reload (session_picker.rs / interactive resize path) |
| VB-02 | screen | /model | After shrink then grow, a ghost of the old dialog top corner (title, tab row) stays at the top of the screen (observed) | L5, I2 | model-resized-100x30.png | P1 | no | dialog clear on resize |
| VB-03 | screen | /shells | At 30x10 the hint bar is missing, so "x to stop" and how to close are not shown (observed) | L2, I7 | shells-small.png | P1 | no | shells panel |
| VB-04 | screen | /theme | At 30x10 the dialog is taller than the terminal; title and selected row scroll off, only unselected rows remain (observed) | L2, I6 | theme-small.png | P1 | no | theme selector sizing |
| VB-05 | screen | /help | At 40 and 30 columns the command/description columns collapse: wrapped left text and descriptions interleave with a 26-column hang (observed) | L6, H6 | help-small.png | P1 | no | help text layout |
| VB-06 | element | slash popup | "/re" ranks "referrals" (obscure FreePi command) above resume, reload, rename (observed). Ranking is not by likely use | I5, C1 | slashre-100x30.png | P2 | check Pi | src/editor_completion.rs |
| VB-07 | element | all list dialogs | Rows are cut without an ellipsis at 40 and 30 columns: settings labels, model ids, popup descriptions ("context f"), login rows (measured in captures *-40x15.ans, *-30x10.ans) | C4, L6 | settings-small.png, slashre-100x30.png, login2-small.png | P2 | partly (V13 for @) | shared clip helper |
| VB-08 | element | /login, title | Title counter is cut in the middle: "method:)" and "log in:  ()" at 30 columns (observed) | C4, H5 | login-small.png, login2-small.png | P2 | no | selector title clipping |
| VB-09 | element | /provider custom | Placeholder is grey but same shape as typed text and no cursor is visible, so an empty field looks filled; submitting shows "Please enter a value" (observed) | I8, I1 | provcustom-100x30.png, provcustom2-100x30.png | P2 | no | custom provider wizard |
| VB-10 | element | /provider custom | Step 1 of 5 hint says "Enter save"; it advances to the next step | C1 | provcustom-100x30.png | P2 | no | custom provider wizard |
| VB-11 | element | /provider custom step 2 | Hint says "leave blank to use placeholder" but the placeholder is the fake URL https://api.example.com/v1; unclear that blank saves a non-working URL | C1, I3 | provcustom3-100x30.png | P2 | no | custom provider wizard |
| VB-12 | element | error text | Validation error is dark red on black, hard to read (observed) | A1, H4 | provcustom2-100x30.png | P2 | no | theme error role for system theme |
| VB-13 | screen | /tasks | Zero tasks still draws three large framed panes; Detail says "Select a task from the list" while the list is empty (observed) | D2, C2 | tasks-100x30.png | P2 | no | task browser |
| VB-14 | screen | /tasks | At 30x10 the Preview Output frame has no bottom border and the hint overlaps its last row; at 40x15 the hint is bare keys ("O Tab M X Esc close") with no verbs (observed) | L6, C1 | tasks-small.png | P2 | no | task browser |
| VB-15 | screen | /shells | Output box is 6 empty rows with "No output yet" under it, in italics (observed) | D2 | shells-100x30.png | P2 | no | shells panel |
| VB-16 | screen | /shells | /shells with one shell skips the list and opens the detail; "← to go back" implies a list the user never saw (observed) | I6 | shells-100x30.png | P3 | no | shells panel |
| VB-17 | element | /scoped-models | No position count or scroll indicator for a list longer than the screen; all-enabled list shows only checks (observed) | I6, I8 | scoped-100x30.png | P2 | check Pi | scoped models selector |
| VB-18 | group | /settings submenus | Warnings is a one-item submenu with its own rules and blank rows; step 2 of per-model thinking has one choice ("off") for a non-reasoning model; marker is "> " here and an arrow elsewhere (observed) | H5, I5 | set-warnings-100x30.png, set-think2-small.png | P3 | partly | settings.rs |
| VB-19 | element | selected row | Purple or yellow text on the dark teal selection bar has low contrast, worst for dim description text inside the selected row (theme "system": ".pi" and "Theme created from your terminal's colors") (observed) | A1, H4 | theme-100x30.png, at-100x30.png | P2 | no | system theme selection colours |
| VB-20 | screen | notices at narrow width | Wrapped continuation lines have inconsistent hang: 1 column in /agent and /permissions, 0 in /session status, 3 in file path (observed) | H6, D3 | agent-small.png, session-small.png | P3 | no | notice wrapping |
| VB-21 | element | /hooks, /shells | Raw backticks in empty-state text (observed) | C4 | hooks-small.png | P3 | no | notice text |
| VB-22 | element | @ completion | Hidden .pi/ is listed first and a nested path (.pi/agents) is mixed with top-level entries (observed) | I5, C1 | at-100x30.png | P3 | check Pi | file completion |
| VB-23 | screen | footer at 30 cols | Model name cut to "openai/gpt" without an ellipsis (observed) | C4 | hooks-small.png | P3 | no | footer |
| VB-24 | screen | dialogs over banner | Dialog or panel opened over the welcome banner leaves its bottom-border fragment or a clipped banner above it (model at 40x15, shells at 100x30) (observed) | L5 | model-small.png, shells-100x30.png | P3 | no | dialog clear |

## Excellent as is

- /theme live preview with a realistic sample (theme-ember-100x30.png).
- /model tab bar, title count and hint line at 100x30 (model-search-100x30.png).
- /settings list: count, search box, description line, aligned value column (settings-100x30.png).
- /hotkeys grouping and column alignment (hotkeys-100x30.png).
- /permissions content: current mode, rule counts and what each mode does (perms-100x30.png).
- /shells detail: status colour, runtime and command are clear (shells-100x30.png).
- Slash popup selection bar and name/description columns at 100 columns (slash-100x30.png).

## Dispositions (lead, 2026-12-06)

| Id | Disposition |
|---|---|
| VB-01 | Fixed: /hotkeys goes through the notice path, so a resize keeps it. |
| VB-02 | Fixed: the /model modal clears rows the previous frame drew and the new one does not. |
| VB-03 | Fixed: /shells drops the output box (and its heading) before the hint. |
| VB-04 | Fixed: /theme sizes its list to the terminal height. |
| VB-05 | Fixed: below 60 columns /help stacks each command over its indented description. |
| VB-06 | Fixed: FreePi account commands moved to the end of the built-in list, so "/re" lists rename, resume, reload before referrals. |
| VB-07 | Partly fixed (titles, wizard rows clip with …); list rows deferred. |
| VB-08 | Fixed: `title_with_count` keeps the count and shortens the title; multi-line titles clip per line. |
| VB-09, VB-10, VB-11 | Fixed: cursor + "e.g." placeholder, "Enter next" before the last step, blank URL only allowed for real local defaults. |
| VB-12, VB-19 | Covered by the system-theme palette fix (decisions/2026-12-06.md, 5a). |
| VB-13 | Fixed: no tasks prints one line. |
| VB-14, VB-15, VB-17 | Deferred (P2, task browser and scoped models). |

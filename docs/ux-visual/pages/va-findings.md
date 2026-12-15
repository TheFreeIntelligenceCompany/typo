# ux-visual page findings: inspector va

Build: current branch binary in the sandbox. Model turns used: 10 of 15 (gpt-4o-mini). All PNGs are in `/private/tmp/claude-501/s/838772252675/scratchpad/vis/va/` (named `<surface>-<cols>x<rows>.png`, with matching `.ans`). Theme was `system` except the first-run picker (Obsidian).

## Verdicts per surface and size

**First run, colour-mode picker** (`first-100x30.png`, `first-40x15.png`, `first-30x10.png`). At 100x30 it is clear: title, one-line explanation, five themes, a live sample, a hint bar. All five "●" swatches are white, so the swatch does not show the theme it names. At 40x15 the hint is cut to "Enter" + "…" and the intro line is cut; the primary action (Enter save) is lost. At 30x10 the title "Welcome to Typo" and the intro have scrolled off; only "Color Mode", the list and a hint ending "color-blind:…" remain. After Enter, the welcome card (`first-after-100x30.png`) is good.

**Project trust prompt** (`trust-100x30.png`, `trust-40x15.png`, `trust-30x10.png`). At 100x30 it reads well, but the prompt says "Nothing in it that Typo would load or run" while still asking whether to trust the folder (the folder had an empty `.pi/settings.json`). The selected row is magenta on dark teal with weak contrast, and the hint sits directly under the last option with no blank row. At 40x15 the key sentence "Trusting it lets Typo load what is in it and run it" is cut with an ellipsis. At 30x10 the title and folder path scroll off, the question is gone, and the hint wraps into "Esc c / ancel" (cut mid-word).

**Main screen, welcome card, editor, footer** (`main-40x15.png`, `main-30x10.png`, `edit-100x30.png`, `edit-30x10.png`, `paste-100x30.png`, `paste-30x10.png`, `perm-100x30.png`, `perm-40x15.png`). At 100x30 the welcome card, hint row, editor, footer and `ask mode` badge (amber) are clear. The editor rules are dark blue on black under the system theme and barely visible. A 2000-character paste collapses to `[paste #1 2000 chars]`, which is excellent. The long wrapped line works and shows an "↑ 1 more" marker. At 40x15 the card collapses to plain text; at 30x10 the footer model id is cut mid-id ("openai/gpt") with no ellipsis, and the stats row is truncated.

**Conversation markdown** (`md-100x30.png`, `md2-100x30.png`, `md2-40x15.png`). The table renders as a full box grid with bold headers and the nested list indents 4 columns per level; both are legible. The fenced code block is dark green on grey under the system theme (low contrast) and has no language label. The long URL is dark blue underlined on black (low contrast) and hard-wraps mid-word. The stats line follows the URL with no blank row, though other turns have one.

**Tool cards** (`bash-short-100x30.png`, `bash-short-40x15.png`, `bash-long-100x30.png`, `bash-long-exp-100x30.png`, `bash-long-exp-40x15.png`, `cards-100x30.png`, `cards-40x15.png`). Collapsed long output shows the last 4 lines with "… (56 earlier lines · Ctrl+O to expand)" and expands cleanly with a "Tool output: expanded" notice. The edit diff (`-2 line2` / `+2 LINE2`) is readable but the removed line is dark red on black. The tick (✓) is attached to the first output line (or to the "…" line) of a card. Cards sit tight against the prompt and the reply with no blank rows. The `Read notes.txt:1-1` header shows a range for a 3-line file. With several tool calls in one turn, results are detached from their calls (Pi parity).

**Approval dialog** (`appr-100x30.png`, `appr-40x15.png`, `appr-30x10.png`, `appr-edit-100x30.png`, `appr-edit-30x10.png`). At 100x30 and 40x15 the bash dialog is clear: plain question, command, reason, three options. The hint bar is the same bright white as the options, so it does not read as a hint. At 30x10 the command preview collapses to a lone "…" and the user must approve or deny a command they cannot see (the default moves to Deny, which is safe, but the preview is gone). The edit approval shows raw JSON (`"oldText"`, `"newText"`) cut to nine lines, with "… 1 more lines", instead of the change; the write approval shows the real content, so the two are inconsistent.

**Notices, errors, todo and goal panels** (`todo-100x30.png`, `todo-40x15.png`, `todo-30x10.png`, `goal-100x30.png`, `goal-40x15.png`). The unknown-command notice is olive/yellow and clear. The todo panel is clear (count header, `○ [t1]` rows, clipped with "…"). Each `/todo add` also prints the full list into the transcript, so the list appears three times. A wrapped notice has a 1-column indent on its first row and 0 on continuation rows. `/goal` injects a nine-row `[Goal Mode Active]` user message into the transcript; inline-code words (`action: "set"`, `blocked`) are magenta on slate and almost unreadable. `/goal stop` typed while the goal ran was only handled after the turn finished, so it did not stop the goal at once. Tool headers for the todo tool show raw JSON arguments (`todo action=set items=[{"title":…`).

Live resize while a surface was open: the approval dialog and the picker redrew correctly at each size. After shrinking to 30x10 and growing back, the approval selection stayed on Deny (this caused my own Enter to deny an edit; it is safe but surprising).

## Findings

| id | level | surface | problem | norm | evidence | sev | Pi parity? | likely file |
|---|---|---|---|---|---|---|---|---|
| va-01 | element | approval, edit | Edit approval shows raw JSON args (`oldText`/`newText`), cut with "… 1 more lines"; the change itself is not shown as a diff. Write shows content, so they differ. (observed) | C1, C5, I3 | appr-edit-100x30.png | P1 | not checked | src/permissions.rs, src/session_picker.rs |
| va-02 | screen | approval at 30x10 | Command preview collapses to "…"; user cannot see what they approve. (observed) | I3, L2 | appr-30x10.png, appr-edit-30x10.png | P1 | no | src/session_picker.rs |
| va-03 | screen | `/goal stop` | Stop typed during a running goal is applied only after the turn ends; no immediate stop. (observed, one run) | I2, I3 | goal-100x30.png | P1 | no | src/tasks_loop.rs, src/interactive.rs |
| va-04 | screen | trust prompt 30x10 | Title and path scroll off; hint wraps mid-word "Esc c / ancel". (observed) | L6, C3 | trust-30x10.png | P1 | no | src/session_picker.rs |
| va-05 | screen | trust prompt 40x15 | The sentence explaining what trust allows is cut by "…". (observed) | C1 | trust-40x15.png | P2 | no | src/session_picker.rs |
| va-06 | element | trust prompt | Says "Nothing in it that Typo would load or run" yet still asks for trust. (observed) | C1, C2 | trust-100x30.png | P2 | no | src/session_picker.rs |
| va-07 | screen | colour-mode picker 40x15 and 30x10 | Hint loses "Enter save / Esc skip"; at 30x10 the title and intro are gone. (observed) | L2, C3 | first-40x15.png, first-30x10.png | P2 | no | src/interactive/settings/theme.rs |
| va-08 | element | colour-mode picker | All five swatches "●" are white; they do not show each theme's colour. (observed) | H4, I6 | first-100x30.png | P2 | no | src/interactive/settings/theme.rs |
| va-09 | group | `/goal` transcript | The injected nine-row "[Goal Mode Active]" instruction block is shown as a user message; inline-code spans are magenta on slate with unreadable contrast. (observed) | D5, H4, C2 | goal-100x30.png | P2 | no | src/tasks_loop.rs |
| va-10 | element | todo tool header | Header shows raw JSON (`todo action=set items=[{"title":…`). (observed) | C1 | goal-100x30.png | P2 | no | src/tools |
| va-11 | screen | `/todo add` | Each add prints the full list in the transcript while the panel below also shows it: the list appears three times. (observed) | C2, D5 | todo-100x30.png | P2 | no | src/interactive.rs |
| va-12 | element | approval hint bar | Hint ("↑↓ select Enter select Esc cancel") is the same bright white as the options and directly follows the last option with no blank row. (observed) | H2, D4 | appr-100x30.png | P2 | no | src/session_picker.rs |
| va-13 | element | system theme colours | Dark-blue editor rules, dark-green code, dark-blue underlined URL, dark-red diff removals are low contrast on a black terminal. (observed; measured by eye only) | H4 | main-100x30.png, md2-100x30.png, cards-100x30.png | P2 | no | src/markdown.rs, src/canvas.rs |
| va-14 | element | tool cards | Tick (✓) sits on the first output line (or on the "…" line when collapsed), not on the card header, and the marker is far from the "● Bash" header. (observed) | C3, H5 | bash-long-100x30.png | P2 | Pi parity not checked | src/tool_render |
| va-15 | group | tool cards | No blank row between the user prompt and the card, or between the card and the reply; cramped. (observed) | D4 | bash-short-100x30.png | P3 | Pi parity not checked | src/interactive.rs |
| va-16 | element | read card | Header shows `notes.txt:1-1` for a 3-line file read in full. (observed; may be the model's arguments) | C1 | cards-100x30.png | P3 | no | src/tools |
| va-17 | element | footer 30x10 | Model id cut mid-id ("openai/gpt") with no ellipsis. (observed) | L6 | main-30x10.png | P2 | no | src/footer |
| va-18 | element | notice | First row of a wrapped notice has a 1-column indent, continuation rows 0. (measured at 40x15) | H6 | todo-40x15.png | P3 | no | src/interactive.rs |
| va-19 | element | notices | Backticks shown literally in "Permission mode set to `ask`". (observed) | C1 | perm-100x30.png | P3 | no | src/interactive.rs |
| va-20 | element | footer | `ask mode` badge is followed by one space then the stats, which reads as one run. (observed) | H6 | perm-100x30.png | P3 | no | src/footer |
| va-21 | element | approval | After a 30x10 shrink and growth back, selection stays on Deny. Safe, but caused an accidental deny. (observed) | I3 | cards-100x30.png | P3 | no | src/session_picker.rs |
| va-22 | element | fenced code | No language label or fence mark; a stray empty grey row follows a fenced block that was an outer markdown fence. (observed) | H5 | md-100x30.png | P3 | no | src/markdown.rs |
| va-23 | element | stats line 30x10 | The stats line "23.7 tok/s · 972ms · date" wraps so a "·" ends a row and the date starts the next. (observed) | L6 | edit-30x10.png | P3 | no | src/interactive.rs |

Counts: P0 0, P1 4, P2 10, P3 9.

## Excellent as is

- Welcome card at 100x30 (logo, directory, model, theme, command hints) and its collapse to plain text at 40x15.
- Paste collapse `[paste #1 2000 chars]` and the "↑ 1 more" marker on a long editor.
- Collapsed bash output showing the last lines with a count and a Ctrl+O hint, and the clean expanded view.
- Markdown table (grid with bold header) and nested list indentation.
- Bash and write approvals at 100x30 and 40x15: plain question, preview, reason on its own line, accent selection.
- Edit result card with line numbers and +/- lines.
- Todo panel layout and clipping with "…".
- Footer stats row and amber `ask mode` badge at 100x30.

## Dispositions (lead, 2026-12-06)

| Id | Disposition |
|---|---|
| va-01 | Fixed: an edit approval shows `- old` / `+ new` lines. |
| va-02 | Fixed: on a short terminal the title is clipped to one row, so the command stays. |
| va-03 | Open: `/goal stop` still takes effect only after the running turn. |
| va-04, va-05, va-06 | Fixed: the trust prompt (layout, explanation, and the list of plain settings). |
| va-07, va-08 | Fixed: colour-mode picker (decision cluster 3). |
| va-09 | Fixed: one `◆ Goal:` line (decision cluster 4). |
| va-10 | Fixed: arrays show as `key=[N]`. |
| va-11 | Fixed: `/todo add` prints only the added item. |
| va-12 | Fixed: selector hints are dim. |
| va-13 | Fixed: the system theme uses palette indices when no background is reported (decision 5a). |
| va-14 | Kept: a tick on the header is impossible once the header is in scrollback (decision 5b). |
| va-17 | Kept for Pi parity: the footer's right side is cut without "…", as in Pi. |
| va-15, va-16, va-18 to va-23 | Open: not addressed in this pass. |

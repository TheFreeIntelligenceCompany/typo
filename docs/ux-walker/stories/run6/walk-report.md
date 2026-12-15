# Walk report, run 6 (stories 093-106, no model provider)

Binary: `~/develop/typo-r5/target/debug/typo` at 6bc88a8, on the Mac Studio as `agent`, tmux socket `walk`, fresh HOME per scenario. Captures are in `/private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/` (`.ans` plus rendered `.png`). Sessions for /resume, /fork and /tree were written as real Pi v3 JSONL files (4 in the folder, 1 elsewhere; several messages, a tool call and result, a compaction, one branch, one name, one `/goal` prompt). The first-run picker only appears without `--offline`, so that scenario ran online. A tool call, approval dialog, Deny, goal run and OSC 11 reply were not possible and are marked needs-model.

Totals: 34 pass, 3 fail, 18 needs-model (STORY-093 to 095 not walked at all, STORY-105 and 106 not walked: outside the requested scope or need a model).

## STORY-093, 094, 095
All steps needs-model (Deny text, approval hint narrowing, edit diff dialogs). Not walked.

## STORY-096 /permissions
1. Expected: `/permissions ` shows seven entries with descriptions. Actual: pass. Tab on `/permissions ` first completes to `status`; the seven-entry list shows while typing after the space (perm-list-100x30.png). Descriptions have mixed capitalisation. pass
2. Expected: summary plus manual. Actual: all rows and sentences present (perm-manual-100x30.png). pass
3. Expected at 40x15 each sentence on its own line, rows indented. Actual: clean when printed at 40 (perm-manual-fresh-40x15.png) but ragged after resize (F10), and completions clip without ellipsis (F4). fail
Variations: `ask`, `read-only` set mode and footer badge `ask mode`/`read-only mode`; `yolo` gives the Unknown message (F9); `readonly` alias, `reload`, `save` work. pass

## STORY-097 read-only
1. Mode set and footer badge: pass (perm-readonly-100x30.png). 2 and 3: needs-model.

## STORY-098 /resume
1 header at 100x30 pass; 2 Tab to All pass; 3 Ctrl+N and Ctrl+S cycle pass (resume-Tab, resume-C-n, resume-C-s). 4 at 60x20 title dropped, count kept, hint shortened: pass (resume-rs-60x20). 5 at 30x10 `◉ Current Folder (1/4)`: pass, hint clipped (F6). 6 `Delete session? Enter confirm · Esc cancel` / `Delete? Enter yes · Esc no`: pass. 7 resize with the question open shows target name above (resume-del-rs-40x15, 30x10): pass. 8 delete: `Session moved to trash`, row removed: pass. 9 Ctrl+R rename at 100 pass; after resize leftover character (F3): fail. `typo -r` has no rename hint: pass (resume-r-100x30.png). Active-session delete refusal: needs-model (no active session without a message). Goal label in list: pass.

## STORY-099 /fork
1 pass (fork-100x30.png), 2 goal row `◆ Goal: ...` pass, 3 Down on last wraps to first pass, 4 Enter forks with the message in the editor pass (F12, F13). 40x15 and 30x10: clipped with ellipsis, `(5/5)` row, dim hint: pass.

## STORY-100 /tree
1 to 5 pass: title, count, rows, `[label]` prefix, Shift+L input with hint, save, label time (F8), clear label, Ctrl+O to labeled-only, paste of CR/LF/ESC leaves `before retry[2Kfix` (ESC removed, CR/LF to space). Note: tmux `paste-buffer -p` itself turned ESC into literal `^[`, so the first paste attempt was not a valid test; a raw bracketed paste was. 40x15 and 30x10 clip text first. F14.

## STORY-101
1 and 2 needs-model. 3 `/resume` shows `◆ Goal: Reply with the word hi and finish`: pass. 4 `/fork` and `/tree` show the label: pass.

## STORY-102 narrow dialogs
1 /theme 30x10 fitted: pass (F7). 2 /shells drawer: Output box dropped at 30x10 but ghost rows after resize (F2, F5): fail. 3 /help stacked at 50x24, two columns at 80x24: pass. 4 /hotkeys kept through resize: pass (F10), but erased by a later /tasks (F1). 5 /tasks notice: pass. 6 /model opens the provider setup list without a key; resize at 100, 60, 40, 30 shows no ghost rows and items clip with ellipsis: pass (model ids and descriptions untested: no models). `/tasks bogus` usage warning pass.

## STORY-103 onboarding chips
1 to 4 pass at 100x30, 40x15 (hint drops `c color-blind`, preview hidden), 30x10 (one-row title). Esc saved `theme: obsidian` even with System previewed, and restored the colour-blind flag. NO_COLOR chips plain (F15).

## STORY-104
1 `--use-theme system` and the picker preview are readable without OSC 11: pass (sys-theme-100x30.png). 2 code block and tool card in a real reply: needs-model. 3 terminal that answers OSC 11: needs-model. 4 `c` toggles to `color-blind: on`; 5 Enter wrote `colorBlindFriendly: true`: pass.

## STORY-105, 106
Not walked.

## Findings
| id | story | severity | problem | expected | actual | capture |
|---|---|---|---|---|---|---|
| F1 | STORY-102 | medium | Running /tasks (also /tasks bogus) erases every earlier notice from the screen. | Earlier /permissions, /help and /hotkeys output stays in the transcript (step 4: the notice stays in the transcript). | After /permissions, /help and /hotkeys, a /tasks call leaves only the /tasks notice; the earlier notices are gone. Other commands such as /permissions ask kept them. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/tasks-bogus-40x15.png (text capture only for the erase) |
| F2 | STORY-102 | medium | /shells detail drawer leaves a ghost copy of the old drawer above the new one after a resize. | Resize repaints with no ghost rows. | After resizing 100x30 -> 40x15 -> 30x10 the top rows still show the old frame (Runtime: 28s / Command: sleep 300) above the rule, and they never refresh. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/shells-ghost-30x10.png |
| F3 | STORY-098 | medium | Rename Session screen keeps a stale character at the end of the first-message row after a resize. | The muted first-message row is clipped with an ellipsis at width-1. | After resizing to 40/34/30 columns the row ends in leftover text ('test ins', 'retry ts', 'flaky rets') with no ellipsis. A fresh open at 34 columns is correct ('retry …'). | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/rename-30x10.png |
| F4 | STORY-096 | medium | /permissions argument completions are cut off with no ellipsis at 40 and 30 columns. | Clipped text ends in an ellipsis. | Descriptions end mid-word ('Reread rules, retu', 'Keep the current m', 'ask before any too'); no ellipsis, and the list gives no (k/7) indicator, so the last two entries are only reachable by scrolling blind. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/perm-list-40x15.png ; /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/perm-list-30x10.png |
| F5 | STORY-102 | low | /shells drawer hint at 30 columns keeps 'x to stop' but loses the close keys. | Hint keeps how to stop or close (step 2). | Hint reads '← to go back · x to stop · …'; Enter/Space/Esc to close are cut. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/shells-ghost-30x10.png |
| F6 | STORY-098 | low | /resume hint at 30x10 is clipped so Ctrl+D delete is no longer shown. | The most important keys stay visible. | Row 1 'Enter open  Esc cancel  Tab d…', row 2 'Ctrl+N named  Ctrl+P path  Ct…'; delete and rename are not visible. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/resume-rs-30x10.png |
| F7 | STORY-102 | low | /theme at 30x10 clips the title to 'Select a theme, or choose aut…' and the hint to 'Esc to go…'. | Title and hint stay on screen (step 1). | Both are on screen but cut; the word 'Theme' and 'back' are lost. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/theme-30x10.png |
| F8 | STORY-100 | low | Shift+T label time prints a raw ISO timestamp with milliseconds. | [label · <time>] with a readable time. | '[before-refactor · 2026-12-06T18:05:01.532Z]'; at 40/30 columns the clipped selected row shows only '[before-refactor · 2026-1…' and the role and text disappear. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/tree-labeled-100x30.png ; /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/tree-40x15.png |
| F9 | STORY-096 | low | Wrapped notice lines have no hanging indent for the Unknown /permissions argument. | Notice continuation lines align. | Second line starts at column 0 ('`ask`, `auto`, or `read-only`.') while the first has a 1-column indent. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/perm-manual-100x30.png |
| F10 | STORY-096 | low | Notices printed at 100 columns are hard-wrapped, so after resizing to 40 the wrap is ragged. | Notice wraps only between sentences with the two-space mode indent (step 3). | Mixed indents ('every mode except unrestricted.' indented 3, neighbours at 0). A notice printed fresh at 40 columns wraps cleanly. /hotkeys at 80 then resize to 40 splits its two-column rows ('Slash' / 'commands'). | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/perm-manual-resize-40x15.png ; /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/hotkeys-resized-40x15.png |
| F11 | STORY-102 | low | /shells drawer shows an empty bordered Output box and the line 'No output yet' together. | (Box is dropped only at 30x10.) One empty-state cue. | Empty box plus 'No output yet' duplicate each other at 100x30. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/shells-list-100x30.png |
| F12 | STORY-099 | low | /fork lists user messages from the non-active branch although the header says it copies the active path. | Messages belong to the active path. | Messages 2 ('Can you make the backoff exponential...') and 4 are on a discarded branch yet are offered as 'Message i of 5'. May match Pi; unverified. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/fork-100x30.png |
| F13 | STORY-099 | low | Forking at a goal message puts the whole injected '[Goal Mode Active]' prompt in the editor. | The message returns to the editor; goals read as one line elsewhere (STORY-101). | The editor shows 'Objective: ... Work autonomously ... 1. 2. 3. 4.' as raw multi-line text. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/forked-100x30.png |
| F14 | STORY-100 | low | In obsidian the role colours for user (92,225,230) and assistant (94,234,212) are almost identical, and no fold marker was seen at the branch point. | user accent and assistant success are distinguishable; rows show a fold marker. | Both prefixes look cyan; no marker appeared on the node that has two children. Fold behaviour unverified. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/tree-100x30.png |
| F15 | STORY-103 | low | With NO_COLOR=1 only the chips are plain; the rest of the picker is still full colour and previews recolour the screen. | Story only promises plain chips; unclear whether the rest should obey NO_COLOR. | Chips have no colour codes, but text, accent and background codes are emitted. Treat as a question for the owner. | /private/tmp/claude-501/s/838772252675/scratchpad/vis/walk/onb-nocolor0-100x30.png |

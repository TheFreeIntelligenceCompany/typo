# Final visual pass, 2026-12-06

Build: `~/develop/typo-r5/target/debug/typo` on the Mac Studio, commit e639aa8, clean tree. Run through tmux (`-L vis...`) at 100x30, 40x15 and 30x10, plus a resize 100x30 -> 30x10 -> 100x30 while each screen was open. Captures: `/private/tmp/claude-501/s/838772252675/scratchpad/vis/final/` (`.ans` raw, `.png` rendered). Naming: `<scenario>_<COLSxROWS>_<snap>`; snaps `rsmall` (30x10 after resize) and `rback` (100x30 after resize back). Drivers: `.../vis/drv.sh`, `all.sh`, `on.sh`, `x.sh`.

All findings below are measured (seen in a capture) unless marked suspected. I rendered all 123 captures to PNG; I opened a representative 10 with Read and checked the other captures as stripped text of the same pane. The first-run picker needs a run without `--offline` and without a session-dir env (see `src/interactive.rs` around line 3180), so that scenario used a different launch line than the rest.

## Pass or fail per screen and state

| # | Screen / state | 100x30 | 40x15 | 30x10 | Resize while open |
|---|---|---|---|---|---|
| 1a | `/permissions` manual | PASS | PASS | PASS | FAIL (V1, P3) |
| 1b | `/permissions ` and `/permissions re` completions | PASS | FAIL (V2) | FAIL (V2) | FAIL (V2) |
| 2 | First-run colour picker; Esc; relaunch has no picker | PASS | PASS (same code path; textual check) | PASS | PASS |
| 3a | Notice: `/permissions` then `/tasks` | PASS | PASS | PASS | n/a |
| 3b | Notice: `/help` then `/thinking` open and close | PASS | PASS | FAIL (V3, hint) | n/a |
| 3c | Notice: `/hotkeys` then `/shells` | PASS | PASS | PASS | n/a |
| 4 | `/trust`: Welcome card redrawn after save | PASS | PASS (compact card) | PASS (card scrolled off by height, notice shown) | PASS |
| 4b | `/trust` dialog copy | PASS | FAIL (V4) | FAIL (V4) | FAIL (V4) |
| 5a | `/resume` rename (Ctrl+R) | PASS | FAIL (V5) | FAIL (V5, V6) | FAIL (V5) |
| 5b | `/tree` label (`L`) | PASS | FAIL (V5) | FAIL (V5) | FAIL (V5) |
| 6 | `/shells` drawer with one running shell | PASS | FAIL (V7) | FAIL (V7) | FAIL (V8) |

Counts: 4 of 11 rows pass (2, 3a, 3c, 4); 7 fail (1a, 1b, 3b, 4b, 5a, 5b, 6). A row fails if any size or the resize fails. No P0 or P1.

## Findings

| id | screen | size | sev | problem | expected | capture |
|---|---|---|---|---|---|---|
| V1 | `/permissions` manual | resize 100x30 -> 30x10 | P3 | After the resize, wrapped lines lose their 3-space hanging indent ("the rules and returns to the" starts at column 0). The same text wrapped natively at 30x10 keeps the indent. | Same wrapping as a native 30x10 render. | `perm_100x30_rsmall.ans` vs `perm_30x10_man.ans` |
| V2 | `/permissions ` completions | 40x15, 30x10, resize | P2 | Description column is cut at the screen edge with no "…" ("Reread r", "allow on", "Reread rules, retu"). | Clipped rows end in "…" as the `/thinking` list does. | `xperm_30x10_space.png`, `xperm_40x15_re.ans`, `permc_100x30_rsmall.ans` |
| V2b | `/permissions ` completions | 30x10 | P3 (suspected) | Five of eight options are visible with no "more" or count indicator. | A count or scroll hint. | `xperm_30x10_space.png` |
| V3 | `/thinking` dialog | 30x10 | P2 | Hint line reads "Enter select  Esc cancel  Ctrl" with no "…". The rows above it do end in "…". | Hint clipped with "…" or whole items dropped. | `n2_30x10_dialog.png` |
| V4 | `/trust` | 40x15, 30x10 | P2 | The directory line is cut with no "…" ("/private/var/folders/rj/kkwbp1"). The option row below it does get "…". | Path ends in "…" (or shows the tail of the path). | `trust_30x10_open.png`, `trust_40x15_open.ans` |
| V5 | `/resume` rename, `/tree` label | 40x15, 30x10, resize | P2 | A long typed value is cut at the box edge with no "…" ("A very long new session nam", "A long label text for the"). The cursor is not visible at the end. | Input scrolls to keep the cursor visible, or shows "…" at the cut. | `resume_30x10_typed.ans`, `tree_30x10_typed.png`, `resume_100x30_rsmall.ans` |
| V6 | `/resume` list | 30x10 | P3 | The "Resume Session" title is missing (header shows only "◉ Current Folder (1/2)"). The hint shows "Tab d…" and "Ct…" so Ctrl+R rename and Ctrl+D delete are not visible. | Title kept or the rename key shown. | `resume_30x10_list.png` |
| V7 | `/shells` detail | 40x15, 30x10 | P2 | The hint "← to go back · x to stop · …" loses "Esc to close" (the way out) while keeping "x to stop". | Keep the close key; drop "x to stop" first or wrap. | `shells_30x10_open.ans`, `shells_40x15_open.ans` |
| V8 | `/shells` detail open | resize 30x10 -> 100x30 | P2 | The 15 rows above the drawer are blank: the Welcome card and notice are gone while the drawer stays open. Closing with Esc redraws them correctly. No ghost rows from the small size were seen. | Transcript redrawn above the drawer after the resize. | `shells_100x30_rback.png` (compare `xshell_100x30_closed.ans`) |

## What is excellent

- First-run colour picker (`onb_100x30_first.png`, `onb_30x10_first.png`): clear, swatches aligned, a live preview at 100x30, a compact "Welcome to Typo · Color Mode" form at 30x10 with the Enter and Esc hints kept. Esc skips it and a relaunch with the same HOME shows the Welcome card instead (`onb2_*_relaunch.ans`).
- All three notice sequences survive the next command and the dialog open and close, at every size.
- `/trust` save redraws the Welcome card (compact at 40x15) with the "Saved trust decision" notice.
- `/permissions` manual wraps with a hanging indent at native sizes and is fully restored after a resize round trip (`perm_100x30_rback.png`).
- Full-screen dialogs (`/trust`, `/resume`, `/tree`) leave no ghost rows after resize.

# vc findings: session and fullscreen views

PNG folder: `/private/tmp/claude-501/s/838772252675/scratchpad/vis/vc/` (abbreviated `vis/`). Model turns used: about 7. Pi source compared: `session-selector.js`, `user-message-selector.js`, `extension-selector.js`.

## Verdicts per surface and size

- **/resume 100x30** (`vis/resume-cwd-100x30.png`, `resume-all-100x30.png`, `resume-search-100x30.png`, `resume-named-100x30.png`, `resume-rename-100x30.png`, `resume-delete-100x30.png`, `resume-delete2-100x30.png`): works and is dense, but the header tabs ("Current folder", "Threaded", "All names") are all the same colour, so the active scope is only readable from the words. The hint wraps to a second row and mixes "Ctrl+S" with "^D"/"^R". The rename dialog replaces the whole list with unstyled white text. The delete confirmation shows a clipped file path, not the session title, in plain white.
- **/resume 40x15 and 30x10** (`resume-live-40x15.png`, `resume-30x10.png`, `resume-del-30x10.png`, `resume-back-100x30.png`): list and selection survive; folder/count/age columns drop; the scope label becomes "T…" or "All f…"; hints end in "…" or "^R r…". At 30x10 the delete confirmation is cut to "Delete /home/us…7.jsonl? Ent" with no ellipsis, so the confirm key is unreadable. The live resize back to 100x30 restores cleanly.
- **/tree 100x30** (`tree-100x30.png`, `tree-labelprompt-100x30.png`, `tree-labeled-100x30.png`, `tree-filter1..4-100x30.png`, `tree-summary-100x30.png`, `tree-after-cancel-100x30.png`): all five Ctrl+O filters work and the name and count update. Every row is white and every row has the same "•", so user, assistant and the current entry are not told apart except by the text prefix. The label prompt hides the tree. The branch-summary dialog uses a different selection style from the lists, and Esc returns to the tree correctly.
- **/tree 40x15 and 30x10** (`tree-summary-live-40x15.png`, `tree-summary-30x10.png`, `fs-tree-live-40x15.png`): rows end in "…"; the hint line keeps the first three items and a lone "…" (Ctrl+O filter is lost). At 30x10 the dialog hint is "E…".
- **/fork** (`fork-100x30.png`, `fork-40x15.png`, `fork-30x10.png`): completely unstyled (no accent title, no accent cursor, no dim metadata, no description line). At 30x10 the hint is cut to "Esc c" with no ellipsis.
- **/name, /export, /copy** (`name-export-copy-100x30.png`, `export-100x30.png`, `copy-100x30.png`): /name and /export work. /export with `~/...` fails ("No such file or directory") because `~` is not expanded. After /copy the submitted "/copy" and its cursor stay in a ghost editor frame, the notice sits between two rules in white, and a second empty editor with a second cursor is drawn below.
- **Fullscreen 100x30** (`fs-100x30.png`, `fs-pgup-100x30.png`, `fs-pgup2-100x30.png`, `fs-wheel-100x30.png`, `fs-ctrlo-100x30.png`, `fs-ctrlt-100x30.png`, `fs-hotkeys-100x30.png`, `fs-search-100x30.png`, `fs-scrollbar-100x30.png`): PageUp, mouse wheel (SGR sequences sent through tmux), Ctrl+O, Ctrl+T, Ctrl+Shift+F search with match count all work. Scrollbar is invisible by default (Auto) and, with `fullscreenScrollbar: always`, is a very faint one-column line.
- **Fullscreen 40x15 and 30x10** (`fs-40x15.png`, `fs-30x10.png`, `fs-search-live-40x15.png`, `fs-search-30x10.png`, `fs-scrollbar-40x15.png`): wraps cleanly; footer is cut with "…"; the search box hint is wider than the box and fills its border; the jump indicator leaves a fragment of the row under it ("13:4").

## Findings

| id | level | surface | problem | norm | evidence | severity | Pi parity? | likely file |
|---|---|---|---|---|---|---|---|---|
| vc-01 | screen | /copy | After /copy the old editor frame with "/copy" and its cursor stays, the confirmation sits between rules in white, and a second empty editor with a second cursor is drawn below (reproduced twice). Observed | C3, stray cursor and leftover rows | `copy-100x30.png`, `name-export-copy-100x30.png` | P1 | No (Pi shows a notice) | `src/interactive.rs` (notice path for /copy) |
| vc-02 | element | /resume delete | Confirmation prints a clipped file path ("/home/user/vc/agent/sessions/--hom…75c2…jsonl?") in plain white; Pi says "Delete session? Enter confirm · Esc cancel". The user is not told which session. Observed | C1, C3, H4 | `resume-delete2-100x30.png` | P1 | No, differs from Pi | `src/session_picker.rs` |
| vc-03 | element | /resume delete at 30x10 | Confirmation is hard-cut mid-word ("Ent") with no ellipsis, so the confirm key is unreadable | Narrow degrade | `resume-del-30x10.png` | P1 | No | `src/session_picker.rs` |
| vc-04 | element | /fork 30x10 | Hint cut to "Esc c" with no ellipsis; /resume and /tree clip with "…" | H5 | `fork-30x10.png` | P1 | No | `src/session_picker.rs` |
| vc-05 | group | /resume header | The scope tabs have no active marker; the three labels share one colour (Pi uses "◉ Current Folder \| ○ All"). Whether "Threaded" is a sort or a filter is unclear | H1, C3 | `resume-cwd-100x30.png`, `resume-all-100x30.png` | P2 | No, differs from Pi | `src/session_picker.rs` |
| vc-06 | screen | /fork | No colour at all: white title, white "›", no dim metadata, no description line (Pi has "Select a user message to copy the active path... into a new session"), blank row between items. Looks unfinished next to /resume and /tree. Observed | H4, H5 | `fork-100x30.png` | P2 | No, differs from Pi (accent cursor, muted metadata, description) | `src/session_picker.rs` |
| vc-07 | screen | /resume rename, /tree label | Dialog replaces the whole list with plain white text and no context (which session or entry is being named). Hint is white, not dim | H5, C3 | `resume-rename-100x30.png`, `tree-labelprompt-100x30.png` | P2 | Pi uses an overlay-like input | `src/session_picker.rs` |
| vc-08 | group | /tree rows | Every row is white with the same "•"; user, assistant and bracketed entries are not distinguished by colour (Pi colours roles). The selection bar covers only the text width, but /resume's bar is full width | H4, H5 | `tree-100x30.png`, `fs-tree-100x30.png` | P2 | Partly; Pi colours roles | `src/session_picker.rs` |
| vc-09 | element | /tree hint at 40x15 | Hint keeps three items and then a lone "…"; Ctrl+O filter (the only way to change the filter) is lost | Narrow degrade | `fs-tree-live-40x15.png` | P2 | No | `src/session_picker.rs` |
| vc-10 | element | /resume hint | Mixed key notation: "Ctrl+S sort", "Ctrl+N named", "Ctrl+P path" beside "^D delete", "^R rename"; hint wraps to a second row at 100 columns | H5 | `resume-cwd-100x30.png` | P2 | Pi uses one notation | `src/session_picker.rs` |
| vc-11 | element | /resume count | "3 msgs" for a one-prompt session; the [system] entry is counted (a 2-turn session says 5) | C1 | `resume-cwd-100x30.png`, `tree-100x30.png` | P2 | Pi counts messages only | `src/session_picker.rs` |
| vc-12 | element | /export | `~` is not expanded: `/export ~/vc/w/out.html` fails with "No such file or directory" | C1 | `name-export-copy-100x30.png` | P2 | Unverified | `src/interactive.rs` (export) |
| vc-13 | screen | fullscreen scrollbar | Default (Auto) shows no scrollbar during PageUp or wheel scrolling; with "always" the track and thumb are one very faint column. Position is not otherwise shown | C3, contrast | `fs-pgup-100x30.png`, `fs-scrollbar-100x30.png`, `fs-scrollbar-40x15.png` | P2 | Pi parity on the setting, not the contrast | `src/editor_viewport.rs`, `src/system_theme.rs` |
| vc-14 | element | fullscreen search 40x15 and 30x10 | The hint "↑ Shift+Enter · ↓ Enter" is wider than the box and fills the border, losing the left corner; the box covers 3 of 10 rows at 30x10. A second (editor) cursor is also drawn. The current match is only slightly brighter than the others | Narrow degrade, H1 | `fs-search-live-40x15.png`, `fs-search-30x10.png`, `fs-search-100x30.png` | P2 | Pi parity (same box) | `src/transcript_search.rs`, `src/editor_viewport.rs` |
| vc-15 | element | fullscreen Ctrl+O | Ctrl+O reports "Tool output: expanded" and jumps to the bottom, but the Write card still shows "+8 more lines, 12 total". Scroll position is lost | C3 | `fs-ctrlo-100x30.png` | P2 | Pi expands write content | `src/interactive.rs`, tool card renderer |
| vc-16 | element | fullscreen jump indicator | "↓ Jump to latest message · End" overlays the last transcript row; at 40x15 it leaves a fragment ("13:4") of the covered text beside it | L5, clipping | `fs-scrollbar-40x15.png`, `fs-pgup-100x30.png` | P3 | No | `src/editor_viewport.rs` |
| vc-17 | element | /tree branch summary | Uses "→" and no bar; lists use "›" and a bar. Options have no explanation of what a summary costs or does | H5, C1 | `tree-summary-100x30.png` | P3 | Pi parity ("→") | `src/session_picker.rs` |
| vc-18 | element | footer at 30x10 | Stats line ends "$…", cutting the cost token | Narrow degrade | `fs-30x10.png` | P3 | No | `src/footer.rs` |

Counts: P0 0, P1 4, P2 11, P3 3.

## Excellent as is

- /resume scopes, search, named-only (Ctrl+N), and the count `(k/N)` survive every size; live resize back to 100x30 is clean.
- Deleting the active session is refused with a warning instead of a prompt.
- Cancelling the /tree summary dialog returns to the tree with the selection kept.
- All five /tree filters (default, no-tools, user-only, labeled-only, all) name themselves in the header and update the count; the label shows as `[mylabel]`.
- /export wrote a complete HTML file, and its notice shows the absolute path.
- Fullscreen: PageUp, mouse wheel, End, Ctrl+O, Ctrl+T (with a confirming notice), and Ctrl+Shift+F search with a count and highlighted matches all work; reflow at 40x15 is clean.

## Dispositions (lead, 2026-12-06)

| Id | Disposition |
|---|---|
| vc-01 | Fixed: `/copy` from the editor reports through the editor. |
| vc-02, vc-03 | Fixed: Pi's delete wording in the error colour, with a short form when narrow. |
| vc-04 | Fixed: the `/fork` hint is clipped with "…". |
| vc-05 to vc-08 | Fixed: Pi-aligned session views (decision cluster 1). |
| vc-10 | Fixed: consistent Ctrl+ key notation in the `/resume` hint. |
| vc-11 | Fixed: the system-prompt record is not counted as a message. |
| vc-12 | Kept for Pi parity: Pi's `/export` does not expand `~` either. |
| vc-13 | Partly fixed: the curated themes' scrollbar contrast. Open: the auto-mode timing check. |
| vc-09, vc-14 to vc-18 | Open: not addressed in this pass. |

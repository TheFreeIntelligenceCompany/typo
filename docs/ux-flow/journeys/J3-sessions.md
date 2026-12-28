# J3: Getting back to earlier work and trying an alternative

Scope: STORY-022 (`/resume`), STORY-023 (`/tree`), STORY-024 (`/fork`, `/clone`, `--fork`), and topic-11 STORY-098 (Pi-layout `/resume`), STORY-099 (`/fork`), STORY-100 (`/tree` labels).
Evidence: code in `src/session_picker.rs`, `src/interactive/tree.rs`, `src/interactive.rs`; captures in `.../scratchpad/vis/vc/` and `.../vis/lead/` (read as ANSI text dumps, `*.ans`, plus PNG names). typo was not run.
Labels: **measured** = seen in a capture or in code I read; **suspected** = inferred. All of these commands exist in Pi 1.0.0, so most steps are parity-bound (marked **[parity]**).

Verdict: **acceptable**.

## Friction Scorecard

| Task | Actual steps | Ideal | Notes |
|---|---|---|---|
| Resume newest session in this folder | `/resume`, Enter = 2 (STORY-098 ideal path is 4 only because it includes delete) | 2 | measured, minimal |
| Resume a session from another folder | `/resume`, Tab, (type to search), Enter = 3-4 | 3 | Tab is the only way; the empty-list hint says so (`session_picker.rs:2475`). measured |
| Resume a session whose folder is gone | Enter, extra dialog about missing folder, confirm (`interactive.rs:1528-1555`, STORY-022 step 7) | 2 | One unavoidable question: where to run. measured |
| Delete a session | Ctrl+D, Enter = 2 (`session_picker.rs:2072-2100`) | 2 (undo instead of confirm) | Confirms although the file goes to the trash (`trash` command, line 2112). **[parity]** Pi confirms. measured |
| Rename a session | Ctrl+R, type, Enter = 3 | 3 | Hint for rename is hidden on line 2 and shown only when there is an active row (`session_picker.rs:2289-2292`). measured |
| Retry from my last prompt (`/fork`) | `/fork`, Enter = 2; the last message is preselected (`session_picker.rs:859-863`) | 2 | minimal. measured |
| Go back to an earlier point in the same session (`/tree`) | `/tree`, move cursor, Enter, summary choice, Enter = 4 | 3 | The "Summarize branch?" dialog (`tree.rs:665-668`) appears every time unless `branchSummary.skipPrompt` is set (`tree.rs:722`). Default is No summary, so the dialog usually carries no decision. measured for the prompt, suspected for "usually". **[parity]** Pi has this prompt. |
| Label a tree entry | `/tree`, move, Shift+L, type, Enter = 4 | 4 | measured (capture `vc/tree-labelprompt-100x30`) |
| Duplicate current session (`/clone`) | 1 | 1 | measured |

Decisions a default could carry:
- Branch summary choice (3 options) on every tree jump. A default of "No summary" exists as the cursor, but the user still must press Enter. Suspected: more than 90% of jumps pick it. Fix is a settings default, already present (`skipPrompt`), but off by default. Changing the default breaks **[parity]**, so at most offer it in `/settings`.
- Resume sort mode (Threaded / Recent / Fuzzy) and name filter are toggles the user rarely needs; they are one keypress each, so cost is low.

Confirmations: only the delete confirmation exists and it guards a recoverable action (moves to trash when `trash` exists). **[parity]**. No other confirmations in this journey.

Dead ends and hesitations:
- `/tree` opens with the cursor on the current leaf. Pressing Enter immediately closes with the notice "Already at this point" (`tree.rs:715-718`). measured. Harmless but the user pressed Enter to do something and got nothing.
- Ctrl+D on the active session in `/resume` returns an error line "Cannot delete the currently active session" (capture `vc/resume-delete-100x30`). Dead end after the user was invited to delete: the `^D delete` hint is shown for every row, including the current one. measured.
- Search in `/resume` and `/tree` begins empty with a "Search:" line, so typing filters at once; no hesitation found.

Re-entry: `/tree` remembers the last selected entry across a summary cancel (`selected` in `tree.rs:719`). `/resume` has no memory of scope or sort between invocations (suspected; not checked in code).

## Take-away Pass

Capture `vc/resume-all-100x30` (`/resume`, All scope):
- Header `Select session   All folders   Threaded   All names  (1/4)`: "All folders" and "All names" both say "All" for two unrelated filters. Keep, but wording is overloaded (see Clarity). measured.
- Row meta `~/other  3 msgs  just now`: folder, count, age. Message count is the weakest element: it does not help the user pick between "alpha" and "beta" rows that both read "Reply with one word". Candidate to drop at narrow widths first (already dropped under 56 columns, `session_picker.rs:2323`). suspected.
- Hint, 2 lines: `↑↓ select   Enter open   Esc cancel   Tab folders   Ctrl+S sort   Ctrl+N named   Ctrl+P path` then `^D delete   ^R rename`. Seven keys plus two. Observation: the second line uses `^D`/`^R`, the first `Ctrl+S`. The current code (`session_picker.rs:2289`) passes `Ctrl+D` fallback labels, so the capture may predate that fix; re-check before filing. suspected-stale.
- "path" (Ctrl+P) is a bare noun. It toggles showing the file path (suspected from `filter.paths`, line 2250ff); the verb is missing. Rename the hint to "show path".

Capture `vc/tree-100x30` (`/tree`):
- Hint line 2: `Ctrl+←/Ctrl+→ branch   Shift+L label   Shift+T label time   Ctrl+O filter`. "branch" means fold/unfold (`terminal.rs:992-999`). It collides with "branch" as a tree concept (see Clarity). measured.
- Rows `• [system]`, `[todo]` x5, `[goal-continuation]` (capture `lead/tree-100`): internal entries appear under the default filter. The user only wants to find a prompt to go back to. Suspected: the default filter should hide `[todo]` and `[system]` like Pi's default hides settings entries; need to check what Pi's default filter hides before changing. **[parity]**
- `(5/5)` counter and `default` filter name in the title: filter name is useful because Ctrl+O changes it. keep.
- "Shift+T label time": rare. It is on the main hint although used by few. Candidate to move to `/hotkeys`. **[parity]** keys must remain; only the hint is free to change.

Capture `vc/fork-100x30` (`/fork`):
- Title, muted description sentence (14 words), message and `Message 2 of 2` under every row. The description repeats what the title and verb already say; `Message i of N` on every row triples the row height (`session_picker.rs:899`, `/3` row count) and cuts how many prompts fit. Capture shows 2 rows needing 4 lines. Take-away: `Message i of N` would be better as one counter in the title like `/resume` and `/tree` use `(k/N)`. This is Pi layout (STORY-099), so **[parity]** limits it; raise it as a Pi-compatible option only.

Capture `vc/tree-summary-100x30` (summary dialog): 3 options, default highlighted `No summary`. Correct, but see scorecard.

## The Simpler Version

Ideal flows:
1. Resume: `/resume`, Enter. If not in the list: Tab, type, Enter.
2. Retry from an earlier prompt: `/fork`, Enter (last prompt preselected) or pick another prompt, Enter. Prompt text comes back in the editor. No other dialogs.
3. Go back in the same file: `/tree`, pick, Enter. If a summary is wanted, it is opt-in.
4. Clone: `/clone`.

Concrete changes, smallest first (none removes a Pi command):
1. Hint wording in `/resume`: change `path` to `show path`, and show `Ctrl+D delete` only when the highlighted row is not the active session (`session_picker.rs:2289`). Removes the one dead end. Cost: tiny.
2. Hint wording in `/tree`: rename `branch` to `fold`, and move `label time` off the default hint (keep the key). Cost: tiny.
3. `/tree` Enter on the current leaf: skip the notice and open the label prompt, or just keep the notice but start the cursor one row above the leaf. Choose the first only if Pi differs; check before changing. suspected value; low priority.
4. Summary dialog: add a one-key choice (for example the dialog default is remembered for the session) instead of changing the Pi default. Saves one Enter on repeated jumps. Optional.
5. Fork list: one `(k/N)` counter instead of per-row `Message i of N`, only if Pi parity permits; otherwise leave. Low priority.
6. Default `/tree` filter: hide typo-internal rows (`[todo]`, `[goal-continuation]`) from the default view. Check against Pi's filter list first.

"No simplification found" for: `/resume` core path, `/fork` core path, `/clone`, delete and rename flows. They are at the ideal step count.

## Clarity Issues

1. Fork, clone, tree and new overlap in the user's mind. measured from code:
   - `/new`: empty session (`interactive.rs:1952`), notice "New session started".
   - `/clone`: new file, same path up to the current leaf (`interactive.rs:1932`), notice "Cloned to new session". Nothing in the notice says the original is still resumable.
   - `/fork`: new file, path up to a chosen earlier user message, text placed in the editor (`interactive.rs:1903`), notice "Forked to new session".
   - `/tree` Enter: same file, leaf moves, optional summary; the old branch stays in the file.
   A user who wants "try something different from here" has three answers (`/fork`, `/clone`, `/tree`) and no signpost between them. `/clone` at the last message and `/fork` at the last message differ only by the prompt text being restored. Parity-bound: all exist in Pi. The fix is wording: one-line descriptions in `/` completions that say "new file" for fork and clone and "same file" for tree. Check `src/editor_completion.rs` text when changing. suspected that today's descriptions do not say this; I did not read that file.
2. The word "branch" is used for three things: tree branches, `Ctrl+←/→ branch` (fold) in the `/tree` hint, and "Summarize branch?" which means the abandoned path. measured (`terminal.rs:999`, `tree.rs:667`).
3. "All" is used for scope (`All folders`) and name filter (`All names`) in the same header (capture `vc/resume-all-100x30`). Use `Named only` / `All` consistently, or label the scope as `This folder` / `Every folder`. STORY-098 shows the dim/accent pattern, so users can see the active choice, but the words still read alike. measured.
4. The same action has three verbs on one-line hints: `Enter open` (resume), `Enter fork`, `Enter navigate` (tree), `Enter select` (summary). `navigate` is the least clear; "go here" matches what happens (leaf moves). **[parity]** Pi uses "navigate"? Not checked; confirm before changing.
5. `--fork PATH|ID` (STORY-024) and the `/fork` command differ: the flag copies a whole session into a new one; the command copies up to a chosen message. Same word, different behaviour. Parity-bound. Suspected to confuse; note the difference in `docs/` and `typo --describe` rather than renaming.
6. Double Esc runs `/tree` by default and `/fork` only when configured (`interactive.rs:3394-3396`). Users who learn the shortcut for `/tree` may expect it to fork. Low risk.

Verdict: acceptable. Core paths are at the ideal step count; the extra steps are the summary dialog and wording that makes four related commands hard to tell apart.

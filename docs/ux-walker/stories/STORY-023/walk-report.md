# Walk Report — STORY-023 (TMP-04-3)

- **Story:** Branching, Labeling, Filtering & Summarizing Handoffs in the `/tree` Browser
- **Walk Mode:** Interactive TUI (Fullscreen, Kitty keyboard protocol, 120x36)
- **Overall Status:** `fail` (2 high bugs: Kitty CSI-u `Shift+L`/`Shift+T` broken and leaking `l`/`t` into Search, and broken fullscreen layout + wiped transcript on `/tree` exit; 2 medium and 2 low findings)

## Step-by-Step Results

| Step | Action | Expected | Actual | Screen |
|------|--------|----------|--------|--------|
| 1 | `/tree` in brand-new empty session | Prints `No entries in session` and stays in editor | **WARN/BUG:** Opened empty `Session Tree   default` modal showing `No matching entries` (requiring `Esc` to exit) instead of guarding empty sessions | [step-1-empty-guard.txt](screens/step-1-empty-guard.txt) |
| 2 | Double-`Esc` (<500ms) on empty editor in multi-branch session | Opens `Session Tree   default` with `*` active leaf | Passed (`*` on `assistant: Reply for: compare s3-fifo latency numbers *`), though an empty `system:` row appears at root | [step-2-double-esc-tree.txt](screens/step-2-double-esc-tree.txt) |
| 3 | Filter modes: `Ctrl+T`, `Ctrl+U`, `Ctrl+A`, `Ctrl+O`, `Ctrl+Shift+O`, `Ctrl+D` | Switches between `no-tools`, `user-only`, `all` (showing `model_change`), cycles forward/back, returns to `default` | All 6 filter shortcuts worked accurately (`no-tools`, `user-only`, `all` with model entry, `Ctrl+O` -> `default`, `Ctrl+Shift+O` -> `all`, `Ctrl+D` -> `default`) | [step-3a-no-tools.txt](screens/step-3a-no-tools.txt), [step-3b-user-only.txt](screens/step-3b-user-only.txt), [step-3c-all.txt](screens/step-3c-all.txt), [step-3d-default.txt](screens/step-3d-default.txt) |
| 4 | `Alt+Left` (jump to fork & fold) and `Alt+Right` (unfold) | 1st `Alt+Left` jumps to parent fork; 2nd folds with `⊞ `; `Alt+Right` unfolds | Passed cleanly (`›   ⊞ user: explore s3-fifo cache design`, then unfolded cleanly) | [step-4a-alt-left-1.txt](screens/step-4a-alt-left-1.txt), [step-4b-folded.txt](screens/step-4b-folded.txt), [step-4c-unfolded.txt](screens/step-4c-unfolded.txt) |
| 5 | `Shift+L` label (`baseline-bench`), `Shift+T` timestamps, `Ctrl+L` labeled-only | Opens `Label` prompt, renders `[baseline-bench]`, toggles `[baseline-bench · <ISO>]`, filters to labeled-only | **FAIL (Kitty protocol):** Kitty CSI-u `Shift+L` (`\x1b[108;2:1u`) and `Shift+T` (`\x1b[116;2:1u`) are ignored as shortcuts and leak lowercase `l`/`t` into `Search:`! Raw uppercase `L`/`T` do work (`[baseline-bench · 2026-11-28T22:02:24.663Z]`, `Ctrl+L` filters to `labeled-only`). **Also:** adding a label causes the `*` active-leaf marker to vanish from all visible rows in `default` mode. | [step-5a-label-prompt.txt](screens/step-5a-label-prompt.txt), [step-5b-labeled.txt](screens/step-5b-labeled.txt), [step-5c-timestamps.txt](screens/step-5c-timestamps.txt), [step-5d-labeled-only.txt](screens/step-5d-labeled-only.txt) |
| 6 | Live search `lru`, then single `Esc` | Filters rows by `lru`; single `Esc` clears search without closing `/tree` | Passed cleanly | [step-6a-search-lru.txt](screens/step-6a-search-lru.txt), [step-6b-esc-cleared.txt](screens/step-6b-esc-cleared.txt) |
| 7 | `Enter` on active `*` leaf | Closes `/tree` and prints `Already at this point` | Printed `Already at this point`, **but wiped the visible transcript and collapsed fullscreen layout to rows 1–6** (rows 7–36 blank) | [step-7-already-at-point.txt](screens/step-7-already-at-point.txt) |
| 8 | `Enter` on earlier branch node -> `Summarize branch?` -> `Esc` | Shows 3 options (`No summary`, `Summarize`, `Summarize with custom prompt`); `Esc` returns to `/tree` | Passed cleanly | [step-8-summarize-dialog.txt](screens/step-8-summarize-dialog.txt) |
| 9 | Select `No summary` on LRU branch | Rewinds transcript to LRU branch, prints `Navigated to selected point` | Switched cleanly to LRU branch (`hides_s3fifo: true`), **but fullscreen layout collapsed to rows 1–10** (rows 11–36 blank) | [step-9-switched-no-summary.txt](screens/step-9-switched-no-summary.txt) |
| 10 | Select `Summarize with custom prompt`, submit instructions | Multiline editor `Custom summarization instructions`, appends `branch_summary` to JSONL, navigates | Editor opened, `branch_summary` with `p99=1.2ms` written to `.jsonl`, printed `Navigated to selected point`, but summary not visibly rendered in transcript and fullscreen layout collapsed to rows 1–10 | [step-10a-custom-prompt-editor.txt](screens/step-10a-custom-prompt-editor.txt), [step-10b-branch-summarized.txt](screens/step-10b-branch-summarized.txt) |
| 11 | Navigate to earlier **user** node (`benchmark lru cache design`) with `No summary` | Rewinds to parent and populates prompt editor draft | Editor draft populated accurately with `benchmark lru cache design` (fullscreen layout collapsed to rows 1–11) | [step-11-user-node-draft.txt](screens/step-11-user-node-draft.txt) |

## Geometry & Visual Audit

- Inside `/tree` itself, indentation, `⊞` fold icons, and dialogs render cleanly with zero border errors.
- Every exit from `/tree` back into the main fullscreen TUI (`step-7`, `step-9`, `step-10b`, `step-11`) drops out of bottom-pinned fullscreen layout (rows 7–36 or 11–36 blank), and `step-7` (`Already at this point`) drops the entire visible transcript.

## Flow Log

- Double-`Esc`, filter modes, folding, live search + single-`Esc` clear, and user-node draft rewind all feel snappy.
- Major friction: in Kitty-protocol terminals (negotiated by Typo itself), `Shift+L` and `Shift+T` fail and pollute the search bar; filter shortcuts (`Ctrl+D/T/U/L/A/O`) and `Ctrl+X` are undiscoverable from the `/tree` footer; and labeling hides the `*` active-leaf indicator.

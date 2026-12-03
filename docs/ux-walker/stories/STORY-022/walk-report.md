# Walk Report — STORY-022 (TMP-04-2)

- **Story:** Searching, Organizing, Pruning & Resuming Sessions in the `/resume` (`-r`) Picker
- **Walk Mode:** CLI + Interactive TUI (Fullscreen, Kitty keyboard protocol, 120x36)
- **Overall Status:** `fail` (3 high UX/layout/safety bugs, 2 low findings)

## Step-by-Step Results

| Step | Action | Expected | Actual | Screen |
|------|--------|----------|--------|--------|
| 1 | `typo -r` from `service-a` | Header `Select session   Current folder   Threaded   All names`, threaded indent, no `^R rename` at startup | Rendered cleanly: `Parent thread` / `  Child experiment` indented; `^D delete` shown; `^R rename` absent at startup | [step-1.txt](screens/step-1.txt) |
| 2 | `Tab` | Switches `Current folder` -> `All folders`, shows `Worktree hotfix` | Passed; `Worktree hotfix` loaded at top | [step-2.txt](screens/step-2.txt) |
| 3 | `Ctrl+S` x3 | Cycles `Threaded` -> `Recent` -> `Fuzzy` -> `Threaded` | Passed; flat ordering in `Recent` (`Child experiment` above `Parent thread`) | [step-3a-recent.txt](screens/step-3a-recent.txt), [step-3b-fuzzy.txt](screens/step-3b-fuzzy.txt) |
| 4 | `Ctrl+N` x2 | Toggles `All names` <-> `Named`, hides unnamed sessions | Passed; unnamed sessions hidden in `Named` mode and restored on toggle | [step-4.txt](screens/step-4.txt) |
| 5 | `Ctrl+P` x2 | Displays `.jsonl` file paths for inspection | **FAIL:** Every row hard-clips at col 120 inside the parent dir (`.../agent/sessions/--private-var-folders-9p-36kvv42n3nl`) with no ellipsis and no `.jsonl` filename visible; all 6 rows look identical | [step-5.txt](screens/step-5.txt) |
| 6 | Search: `re:pg_stat\|vacuum`, `re:[`, `migration "deadlock fix"`, `Ctrl+W`, `Ctrl+U` | Regex match, safe invalid regex (`No matching sessions`), quoted phrase match, word/line clear | All search modes worked cleanly without crash (`re:[` -> `No matching sessions`, `Ctrl+W` trimmed `"fix"`, `Ctrl+U` cleared) | [step-6a-regex.txt](screens/step-6a-regex.txt), [step-6b-bad-regex.txt](screens/step-6b-bad-regex.txt), [step-6c-phrase.txt](screens/step-6c-phrase.txt) |
| 7 | `Esc` on startup picker; startup missing-cwd `typo -r` | Prints `No session selected`, exits 0; missing-cwd shows `Continue`/`Cancel` | Passed (`rc=0`, `No session selected`); startup missing-cwd showed `Continue`/`Cancel` but omitted the `Session cwd not found` title | [step-7.txt](screens/step-7.txt), [step-7b-startup-missing-cwd.txt](screens/step-7b-startup-missing-cwd.txt) |
| 8 | Start `typo`, send 1 message, run `/resume` | Picker footer now includes `^R rename` alongside `^D delete` | Passed; `^D delete   ^R rename` displayed | [step-8.txt](screens/step-8.txt) |
| 9 | `Ctrl+R` on active session, test whitespace-only, rename to `Active triage` | Whitespace ignored; rename updates list immediately | Passed; `Rename Session` ignored `"   "` and updated row to `Active triage` | [step-9a-rename-prompt.txt](screens/step-9a-rename-prompt.txt), [step-9b-renamed.txt](screens/step-9b-renamed.txt) |
| 10 | `Ctrl+D` on active session | Blocked with `Cannot delete the currently active session` | Passed; active session protected | [step-10.txt](screens/step-10.txt) |
| 11 | Search `Obsolete stale`, `Ctrl+D`, `Enter` | Inline `Delete <path>?` confirmation, then moves to trash | **FAIL (confirmation UX):** `Delete /var/folders/.../sessions/--private-var-folders-9p-36kvv4l` hard-clips the filename and `?`, hiding which file will be deleted. Deletion succeeded (`Session moved to trash`), though `Child experiment` also spuriously matched `Obsolete stale`. | [step-11a-delete-confirm.txt](screens/step-11a-delete-confirm.txt), [step-11b-deleted.txt](screens/step-11b-deleted.txt) |
| 12 | `Tab` -> `All folders`, select `Worktree hotfix` -> `Enter` | Opens `Session cwd not found` (`Yes` / `No`) | Passed; clear `Session cwd not found` dialog with `Yes`/`No` | [step-12.txt](screens/step-12.txt) |
| 13 | Confirm `Yes` | Resumes in current cwd and redraws fullscreen transcript | Resumed transcript and printed `Resumed session in current cwd`, **but fullscreen layout broke** (entire UI collapsed to rows 1–10 with rows 11–36 blank, and `[Skills]` row 2 corrupted to `..., instabox-snapshots, lilx`) | [step-13.txt](screens/step-13.txt) |

## Geometry & Visual Audit

- Picker screens (`step-1`..`step-12`) have zero border/alt-screen geometry violations, but right-edge hard clipping breaks `Ctrl+P` paths (`step-5`) and `Ctrl+D` confirmation (`step-11a`).
- Post-resume fullscreen redraw (`step-13`) loses bottom-pinned viewport layout and corrupts wrapped `[Skills]` text (`lilx`).

## Flow Log

- Keyboard navigation (`Tab`, `Ctrl+S`, `Ctrl+N`, `Ctrl+R`, `Ctrl+D`, search operators) is fast and discoverable from footer hints.
- Major friction points: `Ctrl+P` path view is unusable for typical macOS/deep paths, `Ctrl+D` confirmation hides the target filename on long paths, and resuming leaves the fullscreen viewport visually broken until the next interaction.

# Run 6 dispositions (2026-12-06)

Live walks of STORY-054 to 077 in the boat.dev sandbox (walkers `wa` and `wb`). Findings are in `wa-findings.json` and `wb-findings.json`.

| Finding | What happened to it |
|---|---|
| wa-1 Edit approval not drawn until a key press | Fixed: the selector repaints once 150 ms after opening (`session_picker.rs`). Checked live. |
| wa-2 `/permissions reload` drops `--permission-mode` | Fixed (security): reload prefers the flag, as startup does. Checked live. |
| wb-1 `/new` resets a `/permissions` mode | Fixed (security): `replace_session` keeps the mode. Checked live. |
| wa-3 Hidden command lines start on "Allow once" | Fixed: a bash/powershell preview with hidden lines starts on Deny. |
| wa-7 Parallel results cannot be matched to calls | Fixed: results show the path as given (`src/retry.rs`), not the bare file name. The result order stays as Pi renders it. |
| wb-2 `/hooks` shows `[38;2;…m` | Fixed: clean the text, then colour it. Checked live. |
| wb-3 `/goal --max 3` starts a goal named "--max 3" | Fixed: prints the usage. Checked live. |
| wb-4 `/dream` cannot find `typo` | Fixed: the shell tools add the running binary's folder at the end of `PATH`. Checked live. |
| wa-4 Bash card shows 4 lines, docs say 10 | Documentation was wrong: 10 lines is the `!` command collapse; tool cards use 4. Story text corrected. |
| wa-5 Four identical curl errors per failed turn | Pi parity: Pi renders every errored attempt and then "Retry failed after N attempts" (`interactive-mode.js` `auto_retry_end`). Kept. |
| wa-6 System theme: tool cards have no panel background | Not a system-theme bug. Typo's tool cards have no background in any theme by design. Kept. |
| wa-8 `/tree` active marker missing | Fixed: Pi-style `• ` before every entry on the active path. The old `*` vanished whenever the leaf was a hidden entry. Checked live. |
| wb todo panel shows the item twice | Fixed: the panel header shows only the count when the list rows follow. Checked live. |
| wb `/shells` notice "clipped" at 40x15 | Not a bug: the notice wraps, and the `/shells` panel opened next covers its last row. |
| wb `/whats-new` v0.6.28 | Not a bug: it shows the FreePi service release notes and their version. |
| wa-9 `/resume` header loses its count at width 50 | Fixed: the labels are clipped, and the `(k/N)` count stays. Checked live. |
| wa-11 Ctrl+O in `/tree` resets the cursor | Fixed: a filter that hides the selected entry no longer forgets it, so the next filter returns to it. Checked live across all five filters. |
| wb Esc in the `/resume` search; folder column | Pi parity: Pi's selector cancels on Esc and right-aligns the metadata the same way. |
| wa-10, wa-12, rest of wb-5 (low) | Logged and not fixed in this round: the `/tree` `*` clipped on long rows, the `/resume` header count at width 50, the `/model` hint at height 8, the Ctrl+O filter resetting the cursor, `/new` clearing session approvals (intended: approvals belong to a session), the todo list shown twice, Esc in the `/resume` search, the `/resume` folder column, the `/agent` indicator, the `/shells` notice at 40x15, the `/whats-new` version and the footer at 30x10. |
| STORY-073 FreePi signed-in paths | Not walked: needs a FreePi account. |

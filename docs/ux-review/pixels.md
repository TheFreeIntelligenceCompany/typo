# UX review: pixels (December 2026)

Walked the real binary in tmux at 60x18, 80x24, 100x30 and 120x36, in every bundled theme, with
`NO_COLOR`, `TERM=xterm`, `xterm-256color` without `COLORTERM`, wide characters and resizing while a
dialog was open. Each capture was measured cell by cell (box position and margins, text touching a
border, cut text, contrast) and looked at. There were no real model replies (see the end).

## Fixed

| Screen | Before | After |
|---|---|---|
| First-run theme picker | titled "Color Mode"; a hole in the selection bar; every description cut at 60 columns | "Theme"; continuous bar; descriptions fit |
| `/theme` | no blank row between search and list | the same header gap as other lists |
| `/model` | `in` and `out` prices out of line; "Enter use" at 60 columns, "Enter select" elsewhere | amounts right-aligned; "Enter select" |
| Session tree | a failed reply as raw JSON; a bare `[system]` row | a sentence; system prompt only in the "all" filter |
| Tree label | `  > ` field | `› ` as every text field |
| Panel, Now | "Run everything without ask…" at 100 columns | the list widens before it cuts a note |
| Header card, footer | long folder path cut at its end, hiding the project name | cut at its start |
| Trust prompt | parent path cut at its end; one word alone on a line at 80 columns | cut at its start; shorter sentence |
| Delete session | warning cut mid-sentence at 60 columns; grey body unlike other confirmations | wraps; plain text |
| Per-model thinking, step 2 | no blank row under the header | same as step 1 |
| `/login` at 60 columns | "connected" shown as "conne…" | state replaces the method column |
| Light theme | faint text 3.25 and `!` commands 3.58 | at least 4.5, now tested |
| `/copy` with nothing to copy | red, like a failure | ordinary notice |
| Resize after a failed send | one failure shown four times, once per saved retry | shown once, as it was live |
| `/settings` footer | "←→ back/next" while the arrows change the value | "←→ change value" |
| Long coloured notices | ran into the screen edge, continued at column 0 | wrap inside the one-column margin |
| Wording met on the way | "Current Folder", "Freepi card", two sentences without a period | "Current folder", "FreePi card", periods |

## Still open

- `NO_COLOR` has no effect on the interactive screen. This is deliberate, copied from Pi; now documented.
- Colours are always sent as 24-bit, also to `TERM=xterm` or a 256-colour terminal without
  `COLORTERM`. Pi converts to 256 colours. Not changed: terminals reached over SSH often lack
  `COLORTERM` but do show 24-bit, and the result could not be checked on a terminal that does not.
- The `system` theme takes the terminal's own palette, so its contrast depends on the terminal; in
  tmux its selected row has no background, only `→` and bold.
- `Session Info` and `Cache Warming` headings are title case, as Pi and its reference tests have them.
- "Default thinking level per model" is cut by two letters in `/settings` at 60 columns (Pi's label).
- `color` and `colour` are both used in product text.

Seen by the last first-time-user walk, in other areas' files, not changed:

- **providers:** the key screen says "Typo checks it before saving", then an unreachable provider's key
  is saved with "The key is not checked yet".
- **chat:** thinking level `off` comes back as `medium` after a restart; `/resume` counts failed
  replies in "N msgs"; deleting says "moves to the trash, or is deleted" and then only "Session deleted".
- At 60 columns the first-run theme picker drops the `c color-blind` hint, though `c` still works, and
  `/resume` drops the message count, age and sort.

## Test results

`cargo test --locked --lib`: two tests fail here and on the untouched base branch
(`a_failed_undo_changes_nothing`, `room_grep_filters_protected_matches_and_explicit_globs`, which needs
a blocked download). `--test slash_commands`: all pass. `--test terminal`: 58 pass; the two failures are
the ones the `mend` area owns (`shell_hooks_render_and_persist_in_both_editor_modes`,
`terminal_signals_restore_the_terminal_and_reap_shell_children`). In some runs two sign-in tests
(`extension_oauth_…`, `meta_oauth_…`) also hit a 30 second timeout; they pass when run by themselves,
and the cause was not traced. Run with the `AWS_*` and `ANTHROPIC_*` variables unset.

## Not seen

No model could be run (no key, and Ollama and Hugging Face are blocked here), so no assistant text,
tool calls, approval dialog, running agents, background shells and their stop dialog, plans or goals.
Saved sessions held real user messages, a `!` command and real refusals from Anthropic. Sign-in by
browser, real MCP servers, a git repository in the panel, images and a real terminal emulator
(pictures are redrawn from tmux) were not seen. CJK and emoji widths were checked as cells only.

## Final round (branch `claude/ux-final-pixels`)

All items of the pixels part of the final brief are fixed, one commit each (the three `/model` items
share one commit).

| Item | Before | After |
| --- | --- | --- |
| Resize under an open question | chat, message box and footer gone | all three repainted |
| `/resume` tip, notices | wrapped into column 1 | tip cut to one line, notices keep one margin |
| Slash menu | descriptions at column 34 | next to the longest name shown |
| Spelling | `colour` | `color` |
| Search lines | no `›` | `› Search:` |
| `/model` | no `✓`; no prices at 60-70 columns; name matches first | `✓`, short price, ID matches first, `no price` |
| `/panel` at 60 | tabs 2-7 unnamed; `Nothing is running` twice | short names; once |
| `/resume` | no sort at 60; one key alone at 80 | sort shown; keys balanced |
| `/undo` rows | message cut at 40 letters | cut at the dialog's width |
| Footer | thinking level missing at 80 | shown at every width |
| Provider list | box ends high on the screen | footer at the bottom, as in `/model` |
| First theme screen at 60 | `c` changed nothing visible | `c color-blind: on` / `off` |

Test results: `cargo test --locked --test terminal` with `AWS_*` and `ANTHROPIC_*` unset: 64 pass,
`clipboard_image_paste_through_the_terminal` fails. `--test slash_commands`, `panel` and `undo` pass.
`--lib`: 1721 pass, 2 fail (`a_failed_undo_changes_nothing`,
`room_grep_filters_protected_matches_and_explicit_globs`), both also on the base branch, run as root.

Still open or not seen:

- A tool approval during a model turn could not be opened (no model); the resize fix was checked with a
  real extension `confirm` dialog.
- After a resize, the startup header under an open dialog keeps the width it was drawn for until the
  dialog closes.
- `/undo` rows were not seen on screen: a checkpoint needs a sent message.

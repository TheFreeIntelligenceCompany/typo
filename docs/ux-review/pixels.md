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

## Not seen

No model could be run (no key, and Ollama and Hugging Face are blocked here), so no assistant text,
tool calls, approval dialog, running agents, background shells and their stop dialog, plans or goals.
Saved sessions held real user messages, a `!` command and real refusals from Anthropic. Sign-in by
browser, real MCP servers, a git repository in the panel, images and a real terminal emulator
(pictures are redrawn from tmux) were not seen. CJK and emoji widths were checked as cells only.

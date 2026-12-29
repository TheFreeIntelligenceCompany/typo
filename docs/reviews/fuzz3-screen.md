# Fuzz round 3: chat screen and message box

Branch `cloudy-cloud/14f737c1` (main plus two open pull requests). One agent, one 29-minute turn. All loops were throwaway seeded xorshift `#[cfg(test)]` code with no new dependency, calling the real functions. They were deleted before the commit. Debug (unoptimised) test build.

## What was run

| Target | Input | Count | Result |
|---|---|---|---|
| `Markdown::render` (plain and styled, kinds user/assistant/thinking, streaming flag on 1 in 5) | Random joins of 60 pieces: headings, lists, task lists, tables, unclosed fences/links/emphasis, footnotes, math, HTML, wide/ZWJ/flag/combining/RTL/bidi/zero-width characters, C0, C1 (`U+009B`, `U+009D`), OSC and CSI sequences, `U+2028`. Widths 14–220 | 120,000 renders | No line wider than the width. No control character or escape sequence other than SGR and OSC 8 in the output. None over 50 ms. |
| Same, widths 2–13 | as above | 120,000 each | Overflow by 1–2 columns (see "Seen") |
| `titled_border` fed by `session_list::headline` (the title above the message box) | Random `<file name=…>` wrappers, `/plan`, `/goal`, `◆`, bidi, C1, OSC, wide and combining text. Widths 1, 5, 12, 13, 20, 40, 80, 220 and one random 1–220 | 1,528,218 lines | Always exactly the window width from 12 up, never wider below it, no control characters |
| Editor key loop (`read_with`), undo | Random typing (unicode, combining, ZWJ, NUL, tab, U+0085, U+2028), Enter-less newlines, Backspace, kill-to-end, kill-word, yank, delete-forward, Left/Up/Word-left, then 200 Undo | 3,000 sessions of up to 60 keys | Every session undone to empty (`|` typed afterwards was the whole message) |
| `ToolRows::lines` (the tool rows) | Random tool names and args (known and unknown tools), progress and result text with escapes/bidi/C1/wide text, failed and ok, 1–3 rows. Widths 21–220 | 30,000 row sets, 598,619 lines | No line wider than the width, no control characters |
| Built binary in a pty (no tmux: not installable without root) | 300 steps of split-anywhere input: a paste containing `ESC]0;…BEL` and `ESC[2J` cut in two, a 50 KB paste, mouse reports, arrows, `/` and `@`, with random resizes 1–40 rows by 1–220 columns between the halves | 1 session, 300 steps | Process stayed alive; the title string from the paste never appeared in the output |

## Findings

None survived. No test was added and no code was changed.

## Seen and left (not new, cosmetic)

- `Markdown::render` at window widths 9–13: the user-message prompt floor (`max(8)` at `markdown.rs:308`) puts a line one column over. At 2–8 a wide character or the code-block gutter overflows by 1–2. Earlier rounds listed the same narrow-window overflow.
- `ToolRows::lines` floors its width at 20 (`tool_rows.rs:185`), so a window under 21 columns gets 20-column rows. Not run below 21.

## Dropped

- Output containing `U+2028`/`U+2029` flagged by my first control check: they are printable to terminals, so that was my check and not a bug.

## Not done

- The pty run stopped at the first-start provider chooser (no sign-in), so the chat screen, transcript and footer in the live binary were not driven. `transcript.rs`, `footer.rs`, `doc_panel.rs`, the completion menu with odd paths and the terminal decoder were not fuzzed this round (earlier rounds covered the decoder and footer; the footer's several-account naming and the document panel are newer and were not run).
- Redo (none seen in `EditKey`), `[image N]` chips, bracketed paste in the editor key loop and mouse selection were not fuzzed.
- No release-speed timing: all timings were from a debug build (none over 50 ms).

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

## Round 2

Run on `cloudy-cloud/eac7683a`. The locked lib test build completed. The first
throwaway xorshift loop used seed `0x5eedcafe` and stopped on its first card:
workflow result at width 4 emitted a 37-column top border. The same test, after
the fix, checked expanded and collapsed workflow cards and background-start
rows at every width 1–40.

| Target | Input | Count | Result |
|---|---|---:|---|
| Workflow/subagent card row-width and control invariant | Seeded xorshift (`0x726f756e6432`), Unicode, bidi, CSI/C1, variable handles/results/status/tool-call and run shapes, widths 1–40, expanded/collapsed | 10,000 details | Passed; no content control codes or over-width lines. Throwaway loop removed. |
| Permanent regression `workflow_cards_fit_narrow_terminals` | A workflow build with long Unicode/bidi fields and result, plus started rows with terminal controls; widths 1–40 and both card states | 80 workflow renders plus 40 started-row renders | Passed after the fix. Before the fix the first failure was width 4 / 37 columns; after correcting the full-card border width, width 36 exposed 37 columns and passed after the second adjustment. |

### Round 2 finding

| Severity | Exact trigger | Location | Fixed | Test |
|---|---|---|---|---|
| low | A saved or live `workflow`/subagent result in a terminal narrower than 36 columns used a 36-column minimum card; at width 4 the top border was 37 columns. At width 36, the full card border was also one column too wide. Background-start rows could also exceed narrow widths. | `src/interactive/transcript.rs` (`render_subagent_card`; the fixed minimum interior width and narrow receipt) | yes | `workflow_cards_fit_narrow_terminals` |
| low | A message containing U+202E/U+202C, `ESC[2J`, or U+009B CSI was rendered by Markdown; bidi format controls and CSI parameter debris reached terminal output. Reproduced with a saved user message in the real pty run. | `src/interactive.rs:46` (`printable`, used by Markdown rendering) | yes | `untrusted_text_drops_bidi_and_terminal_controls_before_markdown` |
| low (unresolved) | After 15 or more split key/paste/mouse steps with repeated resizes, after `ESC [ M` then 2–4 Ctrl+C bytes, and on a 5,000-entry session resized through 220, 40, 1, 13, 36 and 80 columns, the saved-session pty stayed alive past the 1–5 second exit wait. | `src/terminal.rs:1308` (input reassembly; cause not isolated) | no | Python pty state sequence; no Rust regression test |

The Markdown regression failed before the fix with raw `U+202E`/`U+202C`, `[2J`,
and `31mred` in its rendered value. It passed after `printable` reused the
terminal content sanitizer. The pty run also observed U+202E from the saved
message before the fix. The first full lib run then caught a tab regression
(`streamed_markdown_normalizes_tabs_and_thai_lao_am`): sanitizing converted a
tab to one space before Markdown's three-space normalization. The sanitizer now
has a tab-preserving path for Markdown; the test passed on rerun.

The binary was run offline in a Python pty (no `tmux` binary was installed) with
a temporary `0600` auth record and an invented saved session containing 5,000
linked message entries (828,280 bytes). It displayed `entry 4999`; first output
arrived in 0.152 seconds. The process stayed alive through resizes to widths
220, 40, 1, 13, 36 and 80 and split paste, mouse and key bytes, then exited 0.
The injected OSC title did not appear in output. The pty run did not time an
ordinary redraw separately from initial session load.

A rebuilt-binary rerun with continuous pty output draining observed the final
entry after 0.934 seconds and no bidi override bytes. It stayed alive after the
six resizes and two Ctrl+C bytes and was forcibly killed after two seconds, so
the shutdown outcome depends on the pty/input sequence and remains unresolved.

A separate seeded pty input run used 30 split key/paste/mouse steps with
interleaved resizes from 1–40 rows and 1–220 columns. The process did not exit
after two Ctrl+C bytes and was forcibly killed after five seconds. Prefixes of
0, 5 and 10 steps exited; prefixes of 15, 20, 25 and 30 did not. Follow-up
saved-session runs also stayed alive after `ESC [ M` followed by 2, 3 or 4
Ctrl+C bytes. This is an observed unresolved behavior; the exact reader or
editor state that prevents exit was not isolated, and no regression test was
added. The successful fixed-sequence pty run above exited normally.

### Round 2 not done yet

- Live/saved equivalence, footer, doc panel, completion with odd paths, image
  chips, and editor undo behavior beyond the existing tests have not yet been
  fuzzed in Round 2.
- The pty shutdown failure described above remains unresolved and needs a
  focused reproduction with the key reader and a real terminal.
- No separate ordinary-size redraw timing has been taken; the 0.152-second
  measurement includes loading and drawing the 5,000-entry session.

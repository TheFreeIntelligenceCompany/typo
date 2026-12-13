# Judge brief: typo TUI visual critique, run 5

typo is a Rust terminal coding agent that mirrors Pi 1.0.0 (layout, markers, wording).
Rule: a proposal that only makes typo differ from Pi loses unless Pi's behaviour is clearly broken.
Screens are tmux captures rendered to PNG under docs/ux-walker/run5/visual/shots/ (a .txt
plain-text capture sits next to each PNG; use it for column measurements).

For each cluster, score A/B/C 1-5 on: meets the problem, simplicity, consistency with the rest
of typo and with Pi, usability for a first-time user, visual quality, effort/risk. Judge through
three lenses (usability, visual craft, engineering risk). Pick a winner, graft a runner-up idea if
it clearly helps, and give a two-sentence defense.

## C1 Approval prompt in `ask` mode (shots/12-approval-ask.png)
Observed: the whole screen is cleared (transcript, editor and footer gone); no colour at all (the
selected row is not accented); literal markdown backticks ("write: `hello.txt`"); the reason
"(`write` requires approval in `ask` permission mode.)" is glued onto the "Allow once" option; the
user cannot see what will be written; hint "↑↓ select   Enter select   Esc cancel" repeats "select"
and does not say that Esc denies.
- A: Render the prompt in the editor slot (transcript and footer stay visible, like Pi's
  extension `ui.select`), accent-coloured title "Allow write to hello.txt?", one dim reason line,
  a preview (write: first 8 lines of content; edit: the diff; bash: the command), options
  "Allow once / Allow write for this session / Deny", hint "↑↓ move · Enter choose · Esc deny".
- B: Keep the full-screen takeover but add theme colours, strip backticks, move the reason to its
  own line and add the preview.
- C: One-line inline prompt above the editor: "Allow write hello.txt? [y] once [a] session [n] deny"
  with the preview above it; single-key answers.

## C2 Error rendering (shots/13-error-network.png, 14-error-bad-model-startup.png)
Observed: error lines carry no SGR colour at all (plain white); a connection refused through an
unreachable proxy is reported as "Stream ended without finish_reason" four times (one per retry)
plus "Retry failed after 3 attempts: ..."; a 400 prints the raw JSON body
`Error: 400: {"message":"nonexistent/fake-model-xyz is not a valid model ID","code":400}`.
- A: Paint errors with the theme `error` token; print one line per failed request (retries only
  in the spinner line, as Pi does); extract `message` from JSON bodies:
  "Error: openrouter 400: nonexistent/fake-model-xyz is not a valid model ID".
- B: A: plus a second dim line with a next step ("Check the model id with /model").
- C: Red error box (bordered card) with status, provider, message and retry count.

## C3 Code blocks under the default `system` theme (shots/03-markdown.png)
Observed: the code block has no fence, no language label, no background band and no indent; only
the green colour separates it from prose (the band falls back to nothing because the system theme
has no `toolPendingBg`). Pi renders ```lang / ``` fence lines in `mdCodeBlockBorder` colour.
- A: When no band background exists, fall back to Pi's fences (```rust ... ```) in
  `mdCodeBlockBorder`.
- B: Indent code two columns and prefix a dim "│ " bar.
- C: Force a 256-colour dark band (SGR 48;5;236) even in the system theme.

## C4 No vertical rhythm between turns (shots/02-editor-multiline.png, 03b-markdown-top.png, 04-tools-collapsed.png)
Observed: the user prompt row sits directly under the previous turn's "tok/s" stats row and the
first prompt sits directly under the "[Prompts] /dream" list; assistant text follows the prompt with
no gap. Pi inserts Spacer(1) before user messages and gives them a background tint.
- A: One blank row before every user message (including the first).
- B: A dim full-width rule between turns.
- C: A: plus Pi's `userMessageBg` tint on the user message rows.

## C5 Dialog-open state (shots/06-model.png, 08-error-bad-model.png, 20-80x24-model.png)
Observed: while /model is open the editor still shows "/model ..." with its own block cursor (two
cursors on screen), the footer disappears, and at 80x24 the editor's top and bottom rules poke out
as "─" stubs at columns 1 and 79-80 beside the dialog.
- A: Clear the editor when a slash command is submitted, hide the editor cursor while an overlay
  has focus, and blank the editor rows under the overlay (footer stays).
- B: Render dialogs in the editor slot instead of as an overlay (Pi's approach for selectors).
- C: Dim everything under the overlay (scrim) and keep the rest as is.

## C6 Picker chrome consistency (shots/10-settings.png, 10-resume.png, 10-tree.png, 10-hotkeys.png, 10-help.png, 20-80x24-resume.png)
Observed: /settings, /resume, /tree and the approval prompt start at column 1, while transcript,
editor, /help and /session start at column 2; /hotkeys section headers sit at column 1 and its
description column at 32 while /help uses 2 and 29. Hint bars mix " · " (/model) and three spaces
(others); /resume mixes "Ctrl+S" with "^D"/"^R" and at 80 columns truncates its first hint row
("Ctrl+N named …", losing Ctrl+P) although a second row exists. /settings shows 22 of 40 rows
with 8 blank rows under it at 120x36.
- A: One shared picker frame: 1-column left margin, one hint renderer (" · ", Ctrl+ notation,
  wraps instead of truncating), list height = terminal rows minus chrome.
- B: Only fix the measured outliers (margins, ^D/^R notation, resume wrap) without a shared
  renderer.
- C: Put every picker inside the /model-style rounded box.

## C7 Notices vanish on resize (shots/15-notice-after-resize.png; "Permission mode set to `ask`" visible at 120x36, gone at 80x24)
- A: Store notices as transcript entries so a reflow re-renders them.
- B: Re-emit the last notice after a resize.
- C: Move notices to a transient status line above the editor.

## C8 Tool card previews (shots/04-tools-collapsed.png, 05-tools-expanded.png)
Observed: collapsed bash shows the first 4 lines ("1 2 3 4 … (+56 more lines)"); Pi shows the last
lines with "… (N earlier lines)". Write shows only "Successfully wrote to notes.txt" even when
expanded; Pi previews the written content. Edit shows "(+1 -0)" with a red "-0".
- A: Bash: tail 5 lines with "… (56 earlier lines · Ctrl+O to expand)" on top; write: first 10
  lines of content collapsed, all when expanded; edit: omit zero counts.
- B: Bash head 2 + tail 3; write unchanged.
- C: Keep head, add an exit-code line.

# Run 3 walker "regular" report

Covered (regular mode unless noted): startup at 120x36 and 80x24; long streamed markdown (mid-stream and final, scrollback rendered); same prompt in fullscreen for comparison; read/edit-with-diff/bash tool calls with long output; Esc abort; steering while streaming; resize 120->80 mid-stream; slash commands /model /settings /theme /resume /tree /provider /permissions /session /export /hotkeys (each with Esc cleanup check); Ctrl+C and Ctrl+D handling; scrollback capture rendered for each.
Model calls used: about 9 of 30.

Pass: dialogs clean up fully after Esc (no remnants in scrollback); no spinner frames, duplicated frames or half-drawn boxes in scrollback after tool calls, abort or resize; Esc abort prints "Operation aborted"; welcome box borders meet at 120 and 80 cols; Ctrl+C twice exits with status 0.
Fail: see findings.json (13 findings: 1 high, 6 medium, 6 low).

Top findings: 001 raw markdown in scrollback (high), 005 steering message not echoed and delivered late, 003 parallel bash results detached from headers, 006 slash-command echo/margin inconsistent, 009 dialog styles inconsistent, 010 /model clipped at 80 cols, 002 last paragraph green, 011 no Ctrl+C hint, 004 read range label, 012 list gutter.
Not verified: /tree and /resume selection flows (opened and cancelled only), Ctrl+D exit (harness keystrokes went into the /settings search box), fullscreen tool-call rendering.
Harness note: sending Escape and text within a few ms made the next text go into the dialog; real typing speed was not tested.

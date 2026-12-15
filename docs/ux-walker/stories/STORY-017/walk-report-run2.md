# STORY-017 run 2 (real model, openrouter/openai/gpt-4o-mini, tmux 120x36 unless stated)

Verdict: warn. Previous findings: fixed 1, open 1, unverified 0.

Walked with live streaming. Alt+Enter during a stream queued "Follow-up: ..." with the hint line; Alt+Up pulled the queued text back into the editor; Enter during a stream showed "Steering: ..." plus "Follow-up: ..."; Esc printed "Operation aborted" and restored both queued messages into the editor. An auto-dispatched follow-up now appears as its own "❯ Now say the word PINEAPPLE only." line (F-017-001 fixed). /name mid-turn worked (footer shows "• w3test"). The hint still says "Alt+Up" while /hotkeys says "Option+Up" (F-017-002 open). New: /session typed mid-turn reported Total 1, User 1, Assistant 0, tokens 0, while the same command after the turn reported Total 7, User 3, Assistant 3, Input 8,857.

Flow: steps needed matched the story except where noted; tmux cannot send Shift+Enter or Ctrl+Shift+F.
Evidence: screens-run2/.

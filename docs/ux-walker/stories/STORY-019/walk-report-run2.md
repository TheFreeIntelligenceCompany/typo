# STORY-019 run 2 (real model, openrouter/openai/gpt-4o-mini, tmux 120x36 unless stated)

Verdict: warn. Previous findings: fixed 2, open 1, unverified 0.

Tool-call rendering with the real model: collapsed rows show "✓ 1 line · Ctrl+O to expand" without file names; Ctrl+O reveals "● Read src/main.rs:1..2001" (the 1..2001 range is odd for a 1-line file) and "Tool output: expanded" is now visible (F-019-001 fixed). Ctrl+T shows "Thinking blocks: hidden". Pressing Ctrl+T after Home still jumps the viewport to the bottom (F-019-002 open). At 80x30 the scrollbar no longer overwrites the card border (F-019-003 fixed). Ctrl+Shift+F search, mouse selection: not walked, tmux cannot send those keys reliably.

Flow: steps needed matched the story except where noted; tmux cannot send Shift+Enter or Ctrl+Shift+F.
Evidence: screens-run2/.

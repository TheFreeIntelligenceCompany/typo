# STORY-015 run 2 (real model, openrouter/openai/gpt-4o-mini, tmux 120x36 unless stated)

Verdict: warn. Previous findings: fixed 1, open 1, unverified 1.

Multi-line editing walked with the real model. Shift+Enter cannot be tested through tmux (it arrives as plain Enter and submitted the draft, causing a model call); Ctrl+J inserts a newline. Ctrl+K, Ctrl+Y, Alt+Y (cycles earlier kill) and undo worked. Bracketed paste of a 12-line file collapsed to "[paste #1 +13 lines]" (a trailing newline counts as an extra line; F-015-003 part 2 still open, low). Ctrl+G with a working $EDITOR returned edited text into the editor. Ctrl+G with EDITOR=/nonexistent/ed kept the draft and showed "External editor failed: No such file or directory (os error 2)" with the layout intact (F-015-001 fixed). The error does not name the editor command (suggestion). rg/fd notice (F-015-002) not reproduced.

Flow: steps needed matched the story except where noted; tmux cannot send Shift+Enter or Ctrl+Shift+F.
Evidence: screens-run2/.

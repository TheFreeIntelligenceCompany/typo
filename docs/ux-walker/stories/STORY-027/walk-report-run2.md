# STORY-027 walk report, run 2 (live binary, HEAD 1aaf2b2, tmux 120x36 unless noted)

Verdict: WARN

Cycling and persistence work (restart keeps header-only startup, padding, double-escape, hide thinking). No-match query shows 'No matching settings'. Defaults differ from story (Editor padding 1, Hide thinking true).

No model calls were needed. Isolated HOME, TYPO_AGENT_DIR under the scratchpad.

## Findings
- F2-027-1 [medium] open (prev F-027-001): After closing /settings in fullscreen, a following notice ('Session name set: abc') is drawn next to the editor with ~18 blank rows between it and the Welcome Card, not under the card. A redraw (Ctrl+T) then moves notices up and removes the earlier one.
- F2-027-2 [medium] fixed (prev F-027-002): Ctrl+T notice erased by redraw
- F2-027-3 [low] unverified (prev None): Double Esc on an empty editor with doubleEscapeAction=fork showed no visible 'No messages to fork from'.

Pane captures: screens-run2/

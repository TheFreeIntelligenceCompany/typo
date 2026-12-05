# STORY-028 walk report, run 2 (live binary, HEAD 1aaf2b2, tmux 120x36 unless noted)

Verdict: WARN

Warnings, per-model thinking (step 1/2, 2/2, loop back, clear override, entry removed) and Theme submenus work and persist. Narrow width now truncates with ellipsis instead of mid-word cuts.

No model calls were needed. Isolated HOME, TYPO_AGENT_DIR under the scratchpad.

## Findings
- F2-028-1 [medium] open (prev F-028-001): At 38 cols Theme and Automatic Theme text now end in an ellipsis, but the footer hint is cut ('Esc to canc…') and the subtitle is lost.
- F2-028-2 [low] open (prev F-028-002): Per-model thinking now uses 'Search:' and Warnings got a 'Warnings' title, but screens still mix '>' (thinking, settings) and '→' (Warnings, theme), and Warnings footer says 'Esc cancel' though it saves immediately.

Pane captures: screens-run2/

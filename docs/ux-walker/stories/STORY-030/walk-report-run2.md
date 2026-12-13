# STORY-030 walk report, run 2 (live binary, HEAD 1aaf2b2, tmux 120x36 unless noted)

Verdict: WARN

Precedence verified: TYPO_AGENT_DIR over PI_CODING_AGENT_DIR (padding 3), empty TYPO_AGENT_DIR falls back (padding 1), --session-dir over TYPO_SESSION_DIR, PI session dir fallback, TYPO_OFFLINE=true propagates AI_AGENT/PI_CODING_AGENT/PI_OFFLINE/PI_SKIP_VERSION_CHECK.

No model calls were needed. Isolated HOME, TYPO_AGENT_DIR under the scratchpad.

## Findings
- F2-030-1 [medium] open (prev F-030-001): /session 'File:' line wider than the terminal is not wrapped; last column holds the last character, so the shown name is wrong (at 70 cols '.../ss-typl'; at 120 cols the UUID ends in 'l'/'3').
- F2-030-2 [low] open (prev None): Story step 3 calls for TYPO_AGENT_DIR=/tmp/agent-typo etc; not verified: tilde and file:// normalization, proxy injection.

Pane captures: screens-run2/

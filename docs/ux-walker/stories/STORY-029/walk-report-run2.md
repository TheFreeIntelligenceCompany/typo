# STORY-029 walk report, run 2 (live binary, HEAD 1aaf2b2, tmux 120x36 unless noted)

Verdict: WARN

Untrusted -l commands exit 1 with the documented messages; mcp add -l warns. Startup prompt was redesigned (options: Don't trust this time (default), Trust this session only, Always trust this folder, Trust the parent folder, Never trust this folder), session-only not saved, Never trust writes false, /trust parent saves true and removes child, sibling inherits and loads padding 2, --no-approve overrides for one run.

No model calls were needed. Isolated HOME, TYPO_AGENT_DIR under the scratchpad.

## Findings
- F2-029-1 [medium] open (prev F-029-001): At 80 cols the '/trust' line 'Saved decision: trusted (inherited from /private/.../s' is hard-cut with no ellipsis; the option line below is ellipsized.
- F2-029-2 [medium] fixed (prev F-029-002): Layout collapsed after /trust save
- F2-029-3 [suggestion] open (prev None): Story text stale: prompt title 'Trust this folder?', five different options and order, lists '1 MCP server that Typo would start'.

Pane captures: screens-run2/

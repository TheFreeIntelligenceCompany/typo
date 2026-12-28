# STORY-011 walk report, run 2 (live, OpenRouter, HEAD 1aaf2b2)

Verdict: **WARN**. Terminal 120x36 in tmux, isolated agent dir, real OpenRouter key (openai/gpt-4o-mini).
Scope walked: /scoped-models, /thinking.

Previous findings: fixed 0, open 2, unverified 2.

## Findings

| id | sev | status | prev | summary |
|---|---|---|---|---|
| F2-011-01 | medium | unverified | F-STORY-011-01 | Unavailable enabledModels in /scoped-models (not re-checked) |
| F2-011-02 | medium | unverified | F-STORY-011-02 | /thinking and Shift+Tab output corrupting the Skills line (not reproduced) |
| F2-011-03 | medium | open | F-STORY-011-03 | Reasoning model ends at 'thinking off' after switching from a non-reasoning model |
| F2-011-04 | low | open | F-STORY-011-04 | Alt vs Option and ^S vs Ctrl+S |
| F2-011-05 | low | open | - | /scoped-models Ctrl+P cycles a provider filter but the active provider is never named; list also contains ever |

## Flow log
Steps taken matched the story steps; hesitations are listed in the findings. Pane captures: screens-run2/ (where cited). Note: the shell environment leaked a real (invalid) OPENAI_API_KEY, GOOGLE and HF keys into the session, so those provider tabs showed up; this is why 'openai' appears credentialed.

# STORY-010 walk report, run 2 (live, OpenRouter, HEAD 1aaf2b2)

Verdict: **FAIL**. Terminal 120x36 in tmux, isolated agent dir, real OpenRouter key (openai/gpt-4o-mini).
Scope walked: /model picker, Ctrl+S default, search.

Previous findings: fixed 2, open 1, unverified 0.

## Findings

| id | sev | status | prev | summary |
|---|---|---|---|---|
| F2-010-01 | high | open | F-STORY-010-01 | '/model sonn' + Enter switches to top fuzzy match instead of opening the picker |
| F2-010-02 | medium | fixed | F-STORY-010-02 | Status message corrupts Skills line |
| F2-010-03 | medium | fixed | F-STORY-010-03 | Ctrl+U does not clear Search in picker |
| F2-010-04 | medium | open | - | Ctrl+S 'set default' gives no confirmation: picker closes, settings.json got defaultModel=openai/gpt-4o-mini,  |
| F2-010-05 | medium | open | - | Picker does not open on, or mark, the current model. Current model is openai/gpt-4o-mini via OpenRouter; list  |
| F2-010-06 | medium | open | - | Search across tabs auto-switches to the tab with the best score, but tabs show no per-tab match counts and the |
| F2-010-07 | low | open | - | The picker overlay is drawn over the Welcome Card/Skills text; text bleeds out on both sides of the box (e.g.  |
| F2-010-08 | low | unverified | - | Story expects Tab scope toggle ('Scope: all <key>'); Tab in picker did nothing and no scope row or hint is sho |

## Flow log
Steps taken matched the story steps; hesitations are listed in the findings. Pane captures: screens-run2/ (where cited). Note: the shell environment leaked a real (invalid) OPENAI_API_KEY, GOOGLE and HF keys into the session, so those provider tabs showed up; this is why 'openai' appears credentialed.

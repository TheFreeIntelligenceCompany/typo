# STORY-008 walk report, run 2 (live, OpenRouter, HEAD 1aaf2b2)

Verdict: **PASS**. Terminal 120x36 in tmux, isolated agent dir, real OpenRouter key (openai/gpt-4o-mini).
Scope walked: custom provider wizard (5 steps).

Previous findings: fixed 3, open 0, unverified 0.

## Findings

| id | sev | status | prev | summary |
|---|---|---|---|---|
| F2-008-01 | high | fixed | F-STORY-008-01 | Base URL without scheme is now validated inline |
| F2-008-02 | high | fixed | F-STORY-008-02 | Custom provider completion message now persists |
| F2-008-03 | low | fixed | F-STORY-008-03 | Provider id sanitisation no longer leaves a trailing hyphen |
| F2-008-04 | low | open | - | Step 2 says '(leave blank to use placeholder)' but the field is pre-filled with https://api.example.com/v1, so |

## Flow log
Steps taken matched the story steps; hesitations are listed in the findings. Pane captures: screens-run2/ (where cited). Note: the shell environment leaked a real (invalid) OPENAI_API_KEY, GOOGLE and HF keys into the session, so those provider tabs showed up; this is why 'openai' appears credentialed.

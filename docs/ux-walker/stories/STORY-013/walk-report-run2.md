# STORY-013 walk report, run 2 (live, OpenRouter, HEAD 1aaf2b2)

Verdict: **WARN**. Terminal 120x36 in tmux, isolated agent dir, real OpenRouter key (openai/gpt-4o-mini).
Scope walked: headless --list-models, auth CLI, -p overrides.

Previous findings: fixed 0, open 1, unverified 1.

## Findings

| id | sev | status | prev | summary |
|---|---|---|---|---|
| F2-013-01 | medium | open | F-STORY-013-01 | print-api-key --model fails for models.json provider with inline apiKey |
| F2-013-02 | low | unverified | F-STORY-013-02 | lastChangelogVersion written on interactive --models launch |
| F2-013-03 | low | open | - | '--list-models nosuch' prints 'No models matching "nosuch"' and exits 0 |
| F2-013-04 | low | open | - | 'typo -p "msg"' waits forever when stdin is an open pipe that never closes (in an agent shell); needed </dev/n |
| F2-013-05 | low | fixed | - | Good: --thinking bogus warns with valid values; unknown provider error is clear; auth check exit codes 0/1/2 a |

## Flow log
Steps taken matched the story steps; hesitations are listed in the findings. Pane captures: screens-run2/ (where cited). Note: the shell environment leaked a real (invalid) OPENAI_API_KEY, GOOGLE and HF keys into the session, so those provider tabs showed up; this is why 'openai' appears credentialed.

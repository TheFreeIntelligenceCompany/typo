# STORY-007 walk report, run 2 (live, OpenRouter, HEAD 1aaf2b2)

Verdict: **PASS**. Terminal 120x36 in tmux, isolated agent dir, real OpenRouter key (openai/gpt-4o-mini).
Scope walked: /provider with OpenRouter key.

Previous findings: fixed 3, open 0, unverified 0.

## Findings

| id | sev | status | prev | summary |
|---|---|---|---|---|
| F2-007-01 | high | fixed | F-STORY-007-01 | Save confirmation is no longer erased by a Welcome Card redraw |
| F2-007-02 | medium | fixed | F-STORY-007-02 | Thinking level after /provider key setup matches a relaunch |
| F2-007-03 | low | fixed | F-STORY-007-03 | Dialog title repetition |
| F2-007-04 | low | open | - | Fresh agent dir does not start in the 'not set' state the story assumes: Welcome Card shows 'Model: ● free-pi/ |
| F2-007-05 | low | open | - | Setup auto-selects openrouter/moonshotai/kimi-k2.6 as default after the OpenRouter key; user is not asked and  |
| F2-007-06 | low | open | - | Provider search is loose: typing 'openr' lists OpenRouter and 'Azure OpenAI (azure-openai-responses)' |

## Flow log
Steps taken matched the story steps; hesitations are listed in the findings. Pane captures: screens-run2/ (where cited). Note: the shell environment leaked a real (invalid) OPENAI_API_KEY, GOOGLE and HF keys into the session, so those provider tabs showed up; this is why 'openai' appears credentialed.

# STORY-012 walk report, run 2 (live, OpenRouter, HEAD 1aaf2b2)

Verdict: **FAIL**. Terminal 120x36 in tmux, isolated agent dir, real OpenRouter key (openai/gpt-4o-mini).
Scope walked: /logout (OAuth/cloud login not walked).

Previous findings: fixed 1, open 2, unverified 1.

## Findings

| id | sev | status | prev | summary |
|---|---|---|---|---|
| F2-012-01 | high | fixed | F-STORY-012-01 | Login/logout messages erased |
| F2-012-02 | high | open | F-STORY-012-02 | /logout of the active provider leaves the session fully authenticated |
| F2-012-03 | medium | open | F-STORY-012-03 | Thinking off after interactive selection vs medium on relaunch |
| F2-012-04 | low | unverified | F-STORY-012-04 | Corrupt auth.json error scrolls Welcome Card |
| F2-012-05 | medium | unverified | - | OAuth, Bedrock, Vertex, Cloudflare and llama.cpp login flows |

## Flow log
Steps taken matched the story steps; hesitations are listed in the findings. Pane captures: screens-run2/ (where cited). Note: the shell environment leaked a real (invalid) OPENAI_API_KEY, GOOGLE and HF keys into the session, so those provider tabs showed up; this is why 'openai' appears credentialed.

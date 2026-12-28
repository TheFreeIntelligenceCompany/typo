# STORY-009 walk report, run 2 (live, OpenRouter, HEAD 1aaf2b2)

Verdict: **PASS**. Terminal 120x36 in tmux, isolated agent dir, real OpenRouter key (openai/gpt-4o-mini).
Scope walked: /model add wizard.

Previous findings: fixed 3, open 0, unverified 0.

## Findings

| id | sev | status | prev | summary |
|---|---|---|---|---|
| F2-009-01 | high | fixed | F-STORY-009-01 | /model add now opens the wizard |
| F2-009-02 | high | fixed | F-STORY-009-02 | Invalid context window now shows an inline error |
| F2-009-03 | high | fixed | F-STORY-009-03 | Add Model confirmation now persists |
| F2-009-04 | low | open | - | Wizard accepts a model id that does not exist at the provider (acme/test-model) and silently switches to it; f |
| F2-009-05 | low | open | - | Display name prompt pre-fills Model ID as an editable value, context prompt pre-fills 200000; both labelled 'P |

## Flow log
Steps taken matched the story steps; hesitations are listed in the findings. Pane captures: screens-run2/ (where cited). Note: the shell environment leaked a real (invalid) OPENAI_API_KEY, GOOGLE and HF keys into the session, so those provider tabs showed up; this is why 'openai' appears credentialed.

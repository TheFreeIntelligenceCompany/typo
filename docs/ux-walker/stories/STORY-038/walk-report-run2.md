# Walk report run 2: STORY-038

Result: warn
Terminal 120x36 in tmux, real model openrouter/openai/gpt-4o-mini, typo HEAD debug binary.

Global and Project Local toggling walked in an untrusted workspace with no .pi.

Previous findings: fixed 0, open 2, unverified 0 (see findings-run2.json; evidence in screens-run2/).

Flow: no extra steps beyond the story; no hesitations except where noted in findings.

## Evidence
After first Space on code-review in Project Local mode, .pi/settings.json:
`"skills": ["/…/agent37/skills/code-review/SKILL.md", "-/…/agent37/skills/code-review/SKILL.md"]`
Second Space: bare + `+` entry. Enter: `"skills": []`. Header in the untrusted workspace read `Global Resources   Tab switch mode · Space toggle · Esc close`.

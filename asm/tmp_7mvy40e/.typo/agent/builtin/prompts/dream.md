---
description: Review recent agent sessions and suggest better prompts, new skills and scripts that make Typo cheaper to run
---
Review how agents have been working in recorded sessions, then suggest changes that make Typo more reliable and cheaper to run. Period to review: $1 (if blank, 14d; the form is 24h, 7d or all).

1. Run `typo dream --since <period>`. It counts failures, repeated commands and file reads, large outputs, how sessions start, and where the user corrected the agent. If the command is not found, say Typo needs updating and stop.
2. Pick the three to five signals that look most expensive or most repeated. For each, look at the real evidence: the digest names the session file under the sessions folder it prints. Search that file for the tool call or message (`rg -n 'text' <file>`) and read only a small window around it. Never read a whole session file: that is the token waste you are looking for.
3. Decide what each one is:
   - The agent misread something, guessed, or did what the user then corrected: a rule for `AGENTS.md` or the system prompt.
   - A routine of several steps done the same way again and again: a skill (`typo guide skills`), or a script the skill calls.
   - A command or file whose large output was mostly unused, or a file read again and again: a script that returns only what is needed, or a rule to use limits and search.
   - A tool failing for the same reason: fix its setting or add a line saying what to do instead (`typo guide settings`).
4. Report at most seven findings, most valuable first. For each give: what happened with the numbers and session names, the change to make, where it goes (system prompt, `AGENTS.md`, a skill, a script, a setting) and a rough saving per session, with its basis (about 4 characters per token). Say so plainly if nothing in the digest is worth changing.
5. Change nothing yet. End by asking which suggestions to apply, then apply only those, following `typo guide <topic>` for how.

Quote no secrets and no long passages from the sessions. Do not suggest what the evidence does not show.

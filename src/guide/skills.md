# Skills, prompts, agents and extensions

Skills are folders of instructions the agent loads when a task matches.

Layout: `~/.typo/agent/skills/<name>/SKILL.md` or `~/.agents/skills/<name>/SKILL.md` (global), or `<project>/.pi/skills/<name>/SKILL.md` / `<project>/.agents/skills/<name>/SKILL.md` (trusted projects). Built-in skills (`typo` and `browser`) are synced automatically under `~/.typo/agent/builtin/skills/`. The file starts with frontmatter:

```markdown
---
name: release-notes
description: Write release notes from merged pull requests. Use when asked for a changelog or release notes.
---
Steps and details go here.
```

The description decides when the skill is used, so say what it does and when. Run one directly with `/skill:release-notes`. When more than 15 skills are installed, Typo inlines only built-in and project skills in the system prompt and exposes `search_skills(query)` so global skills don't bloat every turn's context.

The agent can create or update skills, agents, prompts, and plugins directly via `load_tools("save_capability")` → `save_capability(kind: "skill" | "agent" | "prompt" | "plugin", ...)`; it writes to the right folder and reloads automatically. Do not run `ls`/`find` over `~/.typo/agent/` (which contains private credentials and is blocked by the safety floor) — use `save_capability` or read specific guide/builtin files directly. You can also load a skill for a single run with `--skill PATH`, or disable discovery with `-ns`.

In a trusted FreePi session, `/dream --dry-run` previews changes to project and global instructions and reusable skills from past sessions. `/dream` reviews proposed files before saving. `/dream --reset` resets the review date for the current folder. A custom dream prompt takes precedence. With personal providers the built-in prompt continues to use the local `typo dream` digest.

## Agents (`agents/*.md`)

Global agents live in `~/.typo/agent/agents/<name>.md`; trusted project agents live in `<project>/.pi/agents/<name>.md`. Built-in agents (`coordinator` and `tutorial`) are synced automatically under `~/.typo/agent/builtin/agents/`.

```markdown
---
name: planner
description: Breaks complex tasks into clear sections before delegating execution.
provider: openrouter
model: anthropic/claude-sonnet-4.5
thinking: medium
replace_system_prompt: true
tools:
  - read
  - ls
  - find
  - grep
  - bash
  - subagent
  - wait_subagent
  - todo
---
System prompt instructions for this agent go here.
```

All frontmatter keys except `name` and `description` are optional (`mode: read_only|coding` and `max_subagent_depth` are also supported; `replace_system_prompt: true` gives the agent a clean standalone system prompt instead of appending to Typo's default prompt). Switch interactively with `/agent <name>` (hot-reloads `agents/*.md` from disk and starts a clean fresh session; pass `--compact` to carry a factual-only summary or `--keep` to switch in place) or `/tutorial [topic|off]` (CLI: `--tutorial` or `--agent <name>`), or let `subagent(agent: "<name>", task: "...")` delegate to one.

`tools:` limits the agent to the tools it lists. `grep`, `find` and `ls` are added when listed, unless you excluded them with `--exclude-tools` or `--no-builtin-tools`, or chose the tools with `--tools` or `defaultTools`.

Other resources:
- Prompt templates: Markdown files in `prompts/` become `/name` commands.
- Extensions: JavaScript or TypeScript in `extensions/` (needs Node.js 24 or newer). Load one for a run with `-e PATH`.
- Packages: `typo install <source>` adds shared resources.

Skills, prompts, agents, extensions and themes reload with `/reload`.

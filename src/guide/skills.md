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

The description decides when the skill is used, so say what it does and when. Run one directly with `/skill:release-notes`.

The agent can save its own with the `save_capability` tool (kinds: `skill`, `plugin`, `agent`, `prompt`); it then reloads. You can also load one for a single run with `--skill PATH`, or disable discovery with `-ns`.

Other resources:
- Prompt templates: Markdown files in `prompts/` become `/name` commands.
- Agents: `agents/*.md` personas with YAML frontmatter (`name`, `description`, `provider`, `model`, `thinking`, `mode: read_only|coding`, `tools`, `replace_system_prompt: true`). Built-in agents (`coordinator` and `tutorial`) are synced automatically under `~/.typo/agent/builtin/agents/`. Switch interactively with `/agent <name>` (hot-reloads `agents/*.md` from disk and starts a clean fresh session; pass `--compact` to carry a factual-only summary or `--keep` to switch in place) or `/tutorial [topic|off]` (CLI: `--tutorial` or `--agent <name>`), or let `subagent` delegate to one.
- Extensions: JavaScript or TypeScript in `extensions/` (needs Node.js 24 or newer). Load one for a run with `-e PATH`.
- Packages: `typo install <source>` adds shared resources.

Skills, prompts, agents, extensions and themes reload with `/reload`.
The documentation folder named in the system prompt has the full format for each.

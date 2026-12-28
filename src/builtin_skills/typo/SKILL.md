---
name: typo
description: How to use, configure and improve Typo itself. Load this when asked to change Typo's settings, model, theme or permissions, to add an MCP server, hook, skill, schedule or webhook, to store a secret, to extend what Typo can do, or when Typo is misbehaving.
---

# Using and improving Typo

Typo's own documentation is a set of short topic files in the `guide/` folder beside this file. They always match the running version, so read them with the read tool instead of relying on memory:

- `guide/settings.md`, `models.md`, `tools.md`, `mcp.md`, `skills.md`, `secrets.md`, `subagents.md`, `hooks.md`, `extensions.md`, `extensions-reference.md`, `schedule.md`, `statusline.md`, `permissions.md`, `automation.md`, and `index.md` for the layout of the agent folder.
- `typo guide <topic>` prints the same text, but the `typo` on the PATH may be an older version, so prefer the files.
- `typo --help` lists every flag.

## Change a setting

1. Read `guide/settings.md` for the keys and the file's location (`~/.typo/agent/settings.json`; a trusted project may add `.pi/settings.json`). Use a documented key: do not invent files or settings that Typo does not read.
2. Read the file, change only the key you need, and keep it valid JSON. A syntax error makes Typo ignore the whole file.
3. Tell the user to type `/reload` so it takes effect. If they would rather click through it, `/settings` changes the same file.

## Pick the smallest mechanism

When asked to make Typo do something new, use the first of these that fits:

| The user wants | Use |
|---|---|
| A different model, theme, mode or screen layout | a setting (`guide/settings.md`) |
| Minimal bash-only harness with self-managed context | Freehand mode: `/freehand [on\|off\|status]` or `--freehand` (`guide/tools.md`) |
| Savable, reusable multi-agent DAG workflows | `/workflow` (`/wf`) or `load_tools("workflow")` (`guide/subagents.md`) |
| Interactive hands-on walkthrough of Typo features | Tutorial mode: `/tutorial [topic\|off]` or `--tutorial` (`guide/skills.md`) |
| Optional periodic or on-demand session summary & visual dashboard | `/journal [now\|on\|off\|15m\|model <p/m>\|html]` or `typo journal` (`guide/settings.md`) |
| Pure orchestrator delegating to persistent worker sessions | `/agent coordinator` or `--agent coordinator` (`guide/subagents.md`) |
| A custom agent with its own system prompt and toolset | `save_capability(kind: "agent")` or `agents/<name>.md` (`replace_system_prompt: true`, `tools:`), then hot-load with `/agent <name>` (`guide/skills.md`) |
| Inspect, tail, or stop background shell tasks | `/shells` (`guide/tools.md`) |
| Drive a headless browser against a page or dev server | the built-in `browser` skill (`agent-browser`) |
| Freepi sign-in, credits, or hosted tools | `/login`, `/usage`, `/dashboard`, `/buy-credits` (`guide/tools.md`) |
| A tool or data source Typo does not have | an MCP server (`guide/mcp.md`) |
| Instructions for a kind of task, loaded when relevant | a skill (`guide/skills.md`) |
| A command to run before or after tools, or when the agent stops | a hook (`guide/hooks.md`) |
| Work on a schedule, or when another app calls in | `typo cron` or `typo trigger` (`guide/schedule.md`) |
| A token or password kept for use by commands | the vault (`guide/secrets.md`) |
| Changed behavior that none of these can express | an extension: `typo extension new NAME`, then `typo extension check NAME` (`guide/extensions.md`) |

Write global things under `~/.typo/agent/` and project-only things under `<project>/.pi/`. After creating one, run it once to prove it works, then tell the user to `/reload`.

## Review how agents have been doing

The user can type `/dream` to have an agent read a digest of recent sessions (`typo dream`) and suggest better prompts, skills or scripts. Offer it when the user complains that Typo is slow, costly or keeps repeating a mistake.

## Rules that always apply

- Never ask the user to paste a password, token or API key into the chat, and never write one into a file or command line. Read `guide/secrets.md`.
- Do not read or edit `auth.json` or `secrets.json`.
- Do not widen permissions (`permissionMode`, `permissions.json`) unless the user asked for that.
- Say what you changed and where, so the user can undo it.

## When the current folder is the Typo source repository

Read its `AGENTS.md` first. Build and test with `cargo build --locked` and `cargo test --locked`, change docs together with code, and never add simulated or mock modes: test with the real binary.

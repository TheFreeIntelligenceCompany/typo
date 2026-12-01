# Using Typo

## Keys

| Key | Action |
|---|---|
| `Enter` | Send, or steer while it works |
| `Alt+Enter` | Queue a follow-up |
| `Shift+Enter` | New line |
| `Esc` | Stop |
| `Ctrl+C` twice | Quit |

## Commands

| Command | Does |
|---|---|
| `/model` | Choose a model |
| `/permissions` | Control what tools may do |
| `/resume`, `/tree` | Reopen or branch a session |
| `/goal <objective>` | Work until the task is verified |
| `/theme` | Change colors |

Start a line with `!` to run a shell command. Run `typo -c` to continue your last session. Typo reads `AGENTS.md` and `CLAUDE.md` from your project.

## Permissions

| Mode | What happens |
|---|---|
| `unrestricted` | Default. Everything runs unless a rule denies it |
| `ask` | You approve changes and shell commands |
| `auto` | A classifier model approves low-risk calls and asks about the rest |
| `read-only` | Nothing can be changed |

Switch during a session:

```text
/permissions ask
```

Or set it for good in `~/.typo/agent/settings.json`:

```json
{ "permissionMode": "ask" }
```

:::more Allow and deny specific commands
Add rules to `~/.typo/agent/permissions.json`. `deny` beats `allow`.

```json
{
  "mode": "ask",
  "deny": [{ "tool": "bash", "command": "*git push --force*" }],
  "allow": [{ "tool": "bash", "command": "cargo test*" }]
}
```
:::

> Permissions are not a sandbox. Run untrusted code in a container or virtual machine.

## Subagents

Ask Typo to split work between parallel agents:

```text
Use two read-only subagents: one reviews error handling, one checks the tests.
```

`/tasks` shows what each is doing. In scripts, add `--subagents`.

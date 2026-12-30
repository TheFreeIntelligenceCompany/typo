# Hooks

Hooks are shell commands Typo runs at fixed points of a session, to check, block, log or add to what the agent does. Add them under `hooks` in `~/.typo/agent/settings.json`, or in a project's `.pi/settings.json` (only in trusted projects; both lists run). The shape matches Claude Code's, so its hooks carry over.

```json
{
  "hooks": {
    "PreToolUse": [
      { "matcher": "bash", "hooks": [ { "type": "command", "command": "~/bin/check-command.sh", "timeout": 10 } ] }
    ],
    "PostToolUse": [
      { "matcher": "edit|write", "hooks": [ { "command": "~/bin/format-changed.sh" } ] }
    ],
    "Stop": [ { "hooks": [ { "command": "~/bin/run-tests.sh" } ] } ]
  }
}
```

`/hooks` lists what is configured and any mistakes in the config.

## Events

| Event | When | A block means |
|---|---|---|
| `SessionStart` | a session starts or resumes (matcher: `startup`, `resume`, `new`, `fork`) | n/a; plain output is added to the next prompt |
| `UserPromptSubmit` | the user sends a prompt | the prompt is dropped and the reason is shown (`-p` and `--mode json` then exit with 1) |
| `PreToolUse` | before a tool runs (matcher: tool name) | the tool does not run; the reason goes to the model |
| `PostToolUse` | after a tool ran | the reason is added to the tool result for the model |
| `Stop` | the agent is about to finish | the agent keeps going, with the reason as its next instruction (3 rounds at most) |
| `Notification` | Typo is waiting for approval (matcher: `permission_prompt`) | n/a |
| `SessionEnd` | the session ends | n/a |

A `matcher` is a regular expression matched against the whole name, ignoring case: `bash`, `edit|write`, `mcp__.*`. Leave it out or use `*` for everything. A `bash` or `powershell` matcher also checks `background_shell` when it starts a command; `tool_name` is then `background_shell`.

## What a command receives and returns

Standard input is one JSON object: `session_id`, `transcript_path`, `cwd`, `hook_event_name`, plus `prompt` (UserPromptSubmit), `tool_name`, `tool_input` and `tool_use_id` (tool events), `tool_response` (PostToolUse: `content`, `is_error`), `source` (SessionStart), `reason` (SessionEnd), `stop_hook_active` (Stop). `tool_input.path` is also given as `file_path`. The environment has `TYPO_PROJECT_DIR` (also `CLAUDE_PROJECT_DIR`) and `TYPO_HOOK_EVENT`.

- Exit 0: continue. For `SessionStart` and `UserPromptSubmit`, plain standard output is added to the model's context.
- Exit 2: block. Standard error is the reason.
- Any other exit: a warning for the user; nothing is blocked. Warnings and `systemMessage` appear in the chat; those of `SessionEnd` appear in the terminal after Typo closes.
- A JSON object on standard output (exit 0) can say more:
  - `{"decision": "block", "reason": "..."}` blocks.
  - `{"hookSpecificOutput": {"permissionDecision": "allow" | "ask" | "deny", "permissionDecisionReason": "...", "updatedInput": {...}, "additionalContext": "..."}}` for `PreToolUse`: `allow` skips the approval prompt, `ask` forces it, `deny` refuses, `updatedInput` replaces all of the tool's arguments: the chat shows what changed, an approval prompt shows the new arguments, and the model is told with the tool's result. For a call from a Code Mode script the script gets the plain result, or the plain error when the call is refused, and its output ends with the calls that were changed and what they ran with. A hook can never allow what a `deny` rule, the hard safety floor or the credential-file guard refuses, but its `allow` does skip the approval prompt, so only trusted projects' hooks should be able to say it.
  - `{"systemMessage": "..."}` shows the user a message.

Only the first 1 MiB of standard output is read, and you are told when more was written. A cut-off JSON reply to `PreToolUse` or `UserPromptSubmit` blocks, since what it decided cannot be known.

A hook that fails to start, times out, or exits with anything but 0 or 2 does not block: it only warns. A security check must exit 2 to enforce anything. Commands for one event run at the same time. A command that runs past its `timeout` (default 60 seconds) is killed and reported. While a `Stop` hook runs, the working line says `Running your Stop hook`, and a message you enter waits. Stopping the turn (Esc or Ctrl+C) kills the hooks that are running, and a `PreToolUse` or `UserPromptSubmit` hook stopped that way blocks; in the chat the unsent message goes back into the message box. While sessions change (`/new`, `/resume`), one `Esc` stops the `SessionEnd` hooks and the `SessionStart` hooks after them; the session still changes. When Typo closes, `SessionEnd` hooks run to the end; a second Ctrl+C in `-p` mode ends them too. If hooks disagree the strictest wins (`deny`, then `ask`, then `allow`).

## Tips

- Keep hooks fast: `PreToolUse` and `PostToolUse` run on every matching tool call.
- A `Stop` hook should check `stop_hook_active` and let the agent stop when it is true.
- Never put a secret in a hook command. Use `typo secret run NAME -- cmd` (see `typo guide secrets`).

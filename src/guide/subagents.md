# Subagents

Subagents run a focused task in their own context, in parallel. They are on by default in the terminal and off in `-p`, `--mode json` and `--mode rpc` unless you pass `--subagents`.

- `subagent` starts one (several calls in one turn run concurrently); `background: true` returns a handle
- `wait_subagent` waits for, inspects or aborts them
- `send_message` and `list_peers` let agents talk to each other; `--peer-bus` connects separate Typo sessions in the same folder

Limits per task tree: depth 3 (`--max-subagent-depth N` changes it), 6 running at once and 24 in total. For more parallel agents, start separate `typo` processes, for example with `--mode rpc`.

`/tasks` shows running and finished subagents. An agent persona from `agents/*.md` can be chosen per subagent.

## Coordinator Mode & Persistent Worker Sessions

- Switch into the built-in **Coordinator** agent with `/agent coordinator` (or start directly with `typo --agent coordinator --subagents`). Switching via `/agent <name>` hot-reloads `agents/*.md` from disk and starts a clean fresh session with the agent's dedicated system prompt and tools (pass `--compact` to carry over a factual-only summary of what you were working on, or `--keep` to switch in place).
- In Coordinator mode, the main session is restricted to orchestration tools (`subagent`, `wait_subagent`, `send_message`, `list_peers`, `todo`, `load_tools`, `workflow_*`) so it never edits files or runs shell commands directly — while spawned worker sessions still receive full coding tools.
- Pass `persistent: true` or `session_id: "<id>"` to `subagent` to create or reopen a persistent Typo worker session. Follow-up `subagent` calls with the same `session_id` resume that worker's full conversation history.

## Savable, Reusable Workflows

Multi-step parallel pipelines can be saved as JSON DAGs under `~/.typo/agent/workflows/<name>.json` (or `<project>/.pi/workflows/<name>.json` in trusted projects):
- Load the deferred workflow tools via `load_tools("workflow")`: `workflow_save`, `workflow_list`, `workflow_run`, `workflow_status`.
- Steps whose `dependsOn` are satisfied run concurrently via `SubagentManager`, with `{{inputs.<k>}}` and `{{steps.<id>}}` template interpolation and per-step `agent`, `model`, `tools`, `readOnly`, and `onError` (`fail` | `continue`).
- Every run persists its state to `~/.typo/agent/workflow-runs/<run-id>.json` (`0600`) so failed runs can be resumed from the failing step without re-running completed stages.
- Interactive command: `/workflow [list|show|run|runs|status|resume|delete]` (alias `/wf`); CLI: `typo workflow list|show|runs|status|delete`.

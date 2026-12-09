# Subagents

Subagents run a focused task in their own context, in parallel. They are on by default in the terminal and off in `-p`, `--mode json` and `--mode rpc` unless you pass `--subagents`.

- `subagent` starts one (several calls in one turn run concurrently); `background: true` returns a handle
- `wait_subagent` waits for, inspects or aborts them
- `send_message` and `list_peers` let agents talk to each other; `--peer-bus` connects separate Typo sessions in the same folder

Limits per task tree: depth 3 (`--max-subagent-depth N` changes it), 6 running at once and 24 in total. For more parallel agents, start separate `typo` processes, for example with `--mode rpc`.

`/tasks` shows running and finished subagents. An agent persona from `agents/*.md` can be chosen per subagent.

## Savable, Reusable Workflows

Multi-step parallel pipelines can be saved as JSON DAGs under `~/.typo/agent/workflows/<name>.json` (or `<project>/.pi/workflows/<name>.json` in trusted projects):
- Load the deferred workflow tools via `load_tools("workflow")`: `workflow_save`, `workflow_list`, `workflow_run`, `workflow_status`.
- Steps whose `dependsOn` are satisfied run concurrently via `SubagentManager`, with `{{inputs.<k>}}` and `{{steps.<id>}}` template interpolation and per-step `agent`, `model`, `tools`, `readOnly`, and `onError` (`fail` | `continue`).
- Every run persists its state to `~/.typo/agent/workflow-runs/<run-id>.json` (`0600`) so failed runs can be resumed from the failing step without re-running completed stages.
- Interactive command: `/workflow [list|show|run|runs|status|resume|delete]` (alias `/wf`); CLI: `typo workflow list|show|runs|status|delete`.

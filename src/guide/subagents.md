# Subagents

Subagents run a focused task in their own context, in parallel. They are on by default in the terminal and off in `-p`, `--mode json` and `--mode rpc` unless you pass `--subagents`.

- `subagent` starts one (several calls in one turn run concurrently); `background: true` returns a handle
- `wait_subagent` waits for, inspects or aborts them
- `send_message` and `list_peers` let agents talk to each other; `--peer-bus` connects separate Typo sessions in the same folder

Limits per task tree: depth 3 (`--max-subagent-depth N` changes it), 6 running at once and 24 in total. For more parallel agents, start separate `typo` processes, for example with `--mode rpc`.

`/tasks` shows running and finished subagents. An agent persona from `agents/*.md` can be chosen per subagent.

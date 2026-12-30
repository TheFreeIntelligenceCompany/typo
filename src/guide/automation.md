# Scripts, editors and scheduled work

- `typo -p "question"` prints the final answer and exits. Piped input and `@file` arguments are included. If a hook blocks the prompt it prints no answer and exits with 1, and cron and triggers record the run as failed.
- `typo --mode json` streams events as JSON lines; it exits with 1 if the run ends in an error or without an answer, also after writing every event. `--mode rpc` accepts commands on stdin (see `typo --help` for the list). `typo --describe` prints the full schema.
- `typo acp` lets an editor or another harness drive Typo over the Agent Client Protocol.
- `typo mcp serve` exposes Typo itself as an MCP server (`--read-only` limits it).
- Background commands end with the process that started them, including after `-p`, `--mode json`, a cron run or `typo mcp serve`; stderr names the ones that were stopped.
- `typo classify` runs fast yes/no questions in batch.
- `typo cron` runs scheduled headless jobs and `typo trigger` starts runs from other apps' requests (see `typo guide schedule`).
- Inside a session: `/goal` keeps working until a goal is verified, `/loop` and the `cron_*` tools schedule repeated work, and `todo` keeps a checklist.

Run many agents by starting many `typo --mode rpc` processes; each idle process is small.

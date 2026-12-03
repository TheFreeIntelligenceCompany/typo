# Tools

Built-in tools: `read`, `bash`, `edit` and `write` by default. `grep`, `find`, `ls` (and `powershell` on Windows) are available too.

Choose them with flags:
- `-t read,grep,find` allows exactly those tools
- `-xt bash` excludes some
- `-nt` disables the default set, `-nbt` disables every built-in tool

Typo's rarely used tools are not declared on every request, which would cost thousands of tokens a session never uses. `load_tools` loads them on demand: describe what is needed in a few words (`schedule a daily job`) and the best matches are added to the tool list from the next call. They are `scheduled_job`, `cron_create`/`cron_list`/`cron_update`/`cron_delete`, `classify`, `save_capability` and `reload_harness`. Asking for one by name in `--tools` declares it up front. MCP tools have their own `tool_search`.

Other tools appear when their feature is on:
- Subagents: `subagent`, `wait_subagent`, `send_message`, `list_peers` (see `typo guide subagents`)
- Self-extension (via `load_tools`): `save_capability` saves a skill, plugin, agent or prompt template; `reload_harness` reloads resources
- Planning and scheduling: `todo`, and via `load_tools` `scheduled_job`, `cron_create`, `cron_list`, `cron_update`, `cron_delete`
- MCP tools from servers you add (see `typo guide mcp`)

In the terminal, `/` lists commands. Ctrl+O expands or collapses tool output.

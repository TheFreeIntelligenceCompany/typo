# Tools

Built-in tools: `read`, `bash`, `edit` and `write` by default. `grep`, `find`, `ls` (and `powershell` on Windows) are available too.

Choose them with flags:
- `-t read,grep,find` allows exactly those tools
- `-xt bash` excludes some
- `-nt` disables the default set, `-nbt` disables every built-in tool

Other tools appear when their feature is on:
- Subagents: `subagent`, `wait_subagent`, `send_message`, `list_peers` (see `typo guide subagents`)
- Self-extension: `save_capability` saves a skill, plugin, agent or prompt template; `reload_harness` reloads resources
- Planning and scheduling: `todo`, `cron_create`, `cron_list`, `cron_update`, `cron_delete`
- MCP tools from servers you add (see `typo guide mcp`)

In the terminal, `/` lists commands. Ctrl+O expands or collapses tool output.

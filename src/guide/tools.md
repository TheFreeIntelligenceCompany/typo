# Tools

Built-in tools: `read`, `bash`, `edit` and `write` by default. `grep`, `find`, `ls` (and `powershell` on Windows) are available too.

Choose them with flags:
- `-t read,grep,find` allows exactly those tools
- `-xt bash` excludes some
- `-nt` disables the default set, `-nbt` disables every built-in tool

Typo's rarely used tools are not declared on every request, which would cost thousands of tokens a session never uses. `load_tools` loads them on demand: describe what is needed in a few words (`schedule a daily job` or `workflow`) and the best matches are added to the tool list from the next call. They are `scheduled_job`, `cron_create`/`cron_list`/`cron_update`/`cron_delete`, `workflow_save`/`workflow_list`/`workflow_run`/`workflow_status`, `classify`, `save_capability` and `reload_harness`. Asking for one by name in `--tools` declares it up front. MCP tools have their own `tool_search`, and large global skill catalogs (>15 skills) automatically use `search_skills` so skill descriptions don't bloat the system prompt.

Other tools appear when their feature is on:
- Subagents: `subagent`, `wait_subagent`, `send_message`, `list_peers` (see `typo guide subagents`)
- Self-extension (via `load_tools`): `save_capability` saves a skill, plugin, agent or prompt template; `reload_harness` reloads resources
- Planning and scheduling: `todo`, and via `load_tools` `scheduled_job`, `cron_create`, `cron_list`, `cron_update`, `cron_delete`
- Freepi hosted tools (when using the `free-pi` provider): `web_search`, `docs_lookup`, `generate_image`, `look_at_image`, `free_pi_usage`, `free_pi_buy_credits`, `free_pi_docs`, `freepi_stack`, `create_website`, `manage_websites`, `create_video`, `resume_video`
- MCP tools from servers you add (see `typo guide mcp`)

Modes and background shells:
- Freehand mode (`--freehand` or `/freehand [on|off|status]`): switches to a minimal ~160-word runtime prompt, exposes only the shell tool (`bash`/`powershell`), disables auto-compaction, and writes an editable `<session>.freehand.json` context file with automatic rollback on API rejection.
- Background shell tasks: use the `background_shell` tool (`start`, `list`, `status`, `wait`, `stop`) to run long builds, tests, or servers without blocking; active background shells and subagents appear in a live status bar under the input prompt, and `/shells` opens the interactive inspector/tail drawer.

In the terminal, `/` lists commands. Ctrl+O expands or collapses tool output.

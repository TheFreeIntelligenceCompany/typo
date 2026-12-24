# Tools

Built-in tools: `read`, `bash`, `edit` and `write` by default. `grep`, `find`, `ls` (and `powershell` on Windows) are available too.

Choose them with flags:
- `-t read,grep,find` allows exactly those tools
- `-xt bash` excludes some
- `-nt` disables the default set, `-nbt` disables every built-in tool

Typo's rarely used tools are not declared on every request, which would cost thousands of tokens a session never uses. `load_tools` loads them on demand: describe what is needed in a few words (`schedule a daily job` or `workflow`) and the best matches are added to the tool list from the next call. They are `scheduled_job`, `cron_create`/`cron_list`/`cron_update`/`cron_delete`, `workflow_save`/`workflow_list`/`workflow_run`/`workflow_status`, `classify`, `save_capability` and `reload_harness`. Asking for one by name in `--tools` declares it up front. MCP tools have their own `tool_search`, and large global skill catalogs (>15 skills) automatically use `search_skills` so skill descriptions don't bloat the system prompt.

Other tools appear when their feature is on:
- Subagents: `subagent`, `wait_subagent`, `send_message`, `list_peers` (see `typo guide subagents`). With FreePi and subagents enabled on Unix, `delegate_external_agent` uses the same harnesses and asks for local confirmation. Use `/agents` to list them.
- Self-extension (via `load_tools`): `save_capability` saves a skill, plugin, agent or prompt template; `reload_harness` reloads resources
- Planning and scheduling: `todo`, and via `load_tools` `scheduled_job`, `cron_create`, `cron_list`, `cron_update`, `cron_delete`
- Web search (Freepi): once signed in to Freepi with `/login` (not a guest trial), every model has `web_search` and `docs_lookup`, also on another provider. Only the query is sent to Freepi. Switch off with `-xt web_search,docs_lookup`, `"defaultTools": ["-web_search", "-docs_lookup"]` or a `deny` rule.
- FreePi tools available with a FreePi model include `web_search`, `docs_lookup`, `generate_image`, `look_at_image`, `free_pi_usage`, `free_pi_buy_credits`, `free_pi_docs`, `freepi_stack`, `create_website`, `manage_websites`, `create_video`, `resume_video`
- `find_skill` loads specialized FreePi guidance by one short task query, exact guide ID, or a resource handle from a loaded guide. Local skills take precedence.
- `/tools compact|full|hidden` changes the FreePi transcript. Errors and media cards stay visible. For `bash` with `background: true`, pass `structuredContent.job_id` to `bg_output` or `bg_stop`.
- Use `preview_media` for images, grids, audio and videos. `preview_3d_model` displays OBJ and STL meshes. Drag to rotate in fullscreen, or use `/preview --left FILE`. `capture_screenshot` supports project files, the screen and loopback pages. `mobile_device` works with iOS simulators and Android emulators.
- `generate_image` saves under `images/`. `look_at_image` attaches images directly to a vision model. `image_to_svg` exports a vector. `create_video` asks before spending credits. Use `resume_video` with the existing job ID to retrieve a render.
- Save local reports with `create_artifact` and draft social posts with `draft_tweet`. Use `/drive setup` before `agent_drive_save`, `agent_drive_get` or `agent_drive_list`.
- `bg_list`, `bg_output` and `bg_stop` use the same processes as `/shells`. `ask_user` offers interactive choices when enabled. A planner can return structured tasks with `submit_plan`.
- With the Fusion model, `fusion_plan` passes read-only findings to the planner before the executor starts editing.
- MCP tools from servers you add (see `typo guide mcp`)
- `codemode` runs a JavaScript script that calls other tools. It is on when an MCP server uses it, when a saved tool exists, or with `"defaultTools": ["+codemode"]`. A script saves a reusable function with `saveTool({name, description, inputs, run, example, scope})`: `project` goes to `.pi/codemode/`, `global` to `~/.typo/agent/codemode/` after the user approves. Later scripts find it with `searchTools()` and call `tools.<name>(args)`. `/codemode [list|show|global|delete]` manages them.

File tools:
- `edit` works on UTF-8 text up to 100 MiB; it refuses other files and leaves them untouched. It changes only the text each `oldText` names.
- `read` opens files up to 100 MiB; use `bash` (`head`, `sed`, `rg`) for larger ones.
- `grep` shows up to 1000 context lines around a match.
- `read`, `edit` and `grep` refuse pipes and devices (`/dev/null` reads as empty).

Modes and background shells:
- Freehand mode (`--freehand` or `/freehand [on|off|status]`): switches to a minimal ~160-word runtime prompt, exposes only the shell tool (`bash`/`powershell`), disables auto-compaction, and writes an editable `<session>.freehand.json` context file with automatic rollback on API rejection.
- Background shell tasks: use the `background_shell` tool (`start`, `list`, `status`, `wait`, `stop`) to run long builds, tests, or servers without blocking (a job stays running while processes it started still write to it, and `stop` ends them); active background shells and subagents appear in a live status bar under the input prompt, and `/shells` opens the interactive inspector/tail drawer.

In the terminal, `/` lists commands. Ctrl+O expands or collapses tool output, and the summaries that `/compact` and `/tree` leave in the conversation.

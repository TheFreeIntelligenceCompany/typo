# Parity ledger

What the Rust version has and what works in this build. DESIGN.md defines the states:
`done` names the test or command that showed it, `untested` what was missing, `blocked`
the reason. `scripts/parity.py` adds rows from the Rust sources and checks this file;
states are edited by hand. A flag is `done` when it does its work, not when it is parsed.
Tests are named as `make test` prints them.

213 done, 39 untested, 1058 open, 7 blocked.

## Modes

| Name | State | Evidence or reason |
| --- | --- | --- |
| interactive terminal | open | chats, runs tools, asks for approval, compacts, stops, queues and continues sessions (`chat:*`, `tui:*`, `policy_turns:the_terminal_asks`, `policy_session:commands_in_the_terminal`, `context:commands`); answers are drawn as Markdown (`screens:*`); missing: pickers, panels, title line, answer times, the slash commands open below |
| print (`-p`) | done | `turns:flags_without_a_server`, `turns:print_mode_answers` |
| `--mode text` | done | `turns:flags_without_a_server`, `turns:print_mode_answers` |
| `--mode json` | done | `turns:openai_completions_turns`, `turns:openai_responses_turns`, `turns:anthropic_messages_turns` compare every event. Retry and compaction events have rows of their own |
| `--mode rpc` | open | `turns:rpc_answers_without_a_server`, `turns:rpc_conversation`, `context:switches`; still missing: the commands open below, skills, `contextUsage`, approval questions |
| `--mode acp` | open |  |
| TUI mode `regular` | open | works (`chat:*`, `tui:*`); what the interactive terminal lacks is missing here too |
| TUI mode `fullscreen` | open | scrolls and resizes (`tui:fullscreen_scroll_and_resize`); no search, selection or panels |

## Command line flags

| Name | State | Evidence or reason |
| --- | --- | --- |
| `--help` | done | `cli:help`, `cli:help_on_terminals`; flags of extensions are a row of their own |
| `-h` | done | `cli:help` |
| `--version` | done | `cli:version` |
| `-v` | done | `cli:version` |
| `--describe` | done | `agent:describe`, the same bytes as the Rust version |
| `--continue` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `-c` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `--new` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `--import` | open | parsed as in the Rust version, without effect yet |
| `--resume` | open | only the refusal without a terminal (`session_store:resume_needs_terminal`); no picker |
| `-r` | open | only the refusal without a terminal (`session_store:resume_needs_terminal`); no picker |
| `--no-session` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `--no-tools` | done | `turns:flags_without_a_server` |
| `-nt` | done | `turns:flags_without_a_server` |
| `--no-builtin-tools` | done | `turns:flags_without_a_server` |
| `-nbt` | done | `turns:flags_without_a_server` |
| `--no-extensions` | open | parsed as in the Rust version, without effect yet |
| `-ne` | open | parsed as in the Rust version, without effect yet |
| `--no-skills` | open | accepted; this build finds no skills yet |
| `-ns` | open | accepted; this build finds no skills yet |
| `--no-prompt-templates` | open | parsed as in the Rust version, without effect yet |
| `-np` | open | parsed as in the Rust version, without effect yet |
| `--no-themes` | open | parsed as in the Rust version, without effect yet |
| `--no-context-files` | done | `turns:flags_without_a_server` |
| `-nc` | done | `turns:flags_without_a_server` |
| `--subagents` | open | parsed as in the Rust version, without effect yet |
| `--no-subagents` | open | parsed as in the Rust version, without effect yet |
| `--peer-bus` | open | parsed as in the Rust version, without effect yet |
| `--freehand` | open | parsed as in the Rust version, without effect yet |
| `--tutorial` | open | parsed as in the Rust version, without effect yet |
| `--agent` | open | parsed as in the Rust version, without effect yet |
| `--fast` | open | parsed as in the Rust version, without effect yet |
| `--service-tier` | open | parsed as in the Rust version, without effect yet |
| `--max-subagent-depth` | open | parsed as in the Rust version, without effect yet |
| `--coordinator` | open | parsed as in the Rust version, without effect yet |
| `--auto-hot-reload` | open | parsed as in the Rust version, without effect yet |
| `--allow-self-exec` | open | parsed as in the Rust version, without effect yet |
| `--hot-reload-policy` | open | parsed as in the Rust version, without effect yet |
| `--spend-limit` | done | `policy_turns:spending_limit`, `policy_session:spending_limit_of_a_continued_session`, `limits:spending_limit_is_not_ignored` |
| `--permission-mode` | open | `ask`, `read-only` and `unrestricted` work (`policy:floor_and_modes`, `policy_turns:*`); `auto` has no classifier, so what the rules do not decide is asked or refused (`policy:look_only_and_auto`) |
| `--reload-handoff` | open | parsed as in the Rust version, without effect yet |
| `--verbose` | open | parsed as in the Rust version, without effect yet |
| `--offline` | open | accepted; nothing in this build goes online on its own yet |
| `--timp` | open | parsed as in the Rust version, without effect yet |
| `--provider` | done | `turns:flags_without_a_server`, `limits:model_flags_without_a_prompt` |
| `--model` | done | `turns:flags_without_a_server`, `limits:model_flags_without_a_prompt` |
| `--api-key` | done | `turns:flags_without_a_server`, `limits:model_flags_without_a_prompt`, `limits:api_key_names_its_model` |
| `--system-prompt` | done | `turns:flags_without_a_server` |
| `--session` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `--session-id` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `--fork` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `--session-dir` | done | `turns:session_flags_without_a_server`, `session_store:*` |
| `--export` | open | parsed as in the Rust version, without effect yet |
| `--append-system-prompt` | done | `turns:flags_without_a_server` |
| `--extension` | open | parsed as in the Rust version, without effect yet |
| `-e` | open | parsed as in the Rust version, without effect yet |
| `--skill` | open | parsed as in the Rust version, without effect yet |
| `--prompt-template` | open | parsed as in the Rust version, without effect yet |
| `--theme` | open | parsed as in the Rust version, without effect yet |
| `--models` | done | `turns:flags_without_a_server`, `limits:model_flags_without_a_prompt` |
| `--tools` | done | `turns:flags_without_a_server` |
| `-t` | done | `turns:flags_without_a_server` |
| `--exclude-tools` | done | `turns:flags_without_a_server` |
| `-xt` | done | `turns:flags_without_a_server` |
| `--approve` | done | `session_models:project_settings_need_trust`, `turns:flags_without_a_server` |
| `-a` | done | `session_models:project_settings_need_trust`, `turns:flags_without_a_server` |
| `--no-approve` | done | `session_models:project_settings_need_trust`, `turns:flags_without_a_server` |
| `-na` | done | `session_models:project_settings_need_trust`, `turns:flags_without_a_server` |
| `--name` | done | `turns:flags_without_a_server` |
| `-n` | done | `turns:flags_without_a_server` |
| `--print` | done | `turns:flags_without_a_server` |
| `-p` | done | `turns:flags_without_a_server` |
| `--list-models` | done | `session_models:list_every_key`, `session_models:list_queries` |
| `--device-login` | open | parsed as in the Rust version, without effect yet |
| `--redeem` | open | parsed as in the Rust version, without effect yet |
| `--ref` | open | parsed as in the Rust version, without effect yet |
| `--src` | open | parsed as in the Rust version, without effect yet |
| `--thinking` | done | `turns:flags_without_a_server` |
| `--mode` | open | text, json and rpc work; acp does not |
| `--tui-mode` | done | `tui:fullscreen_scroll_and_resize`, `chat:chat_and_tools` |
| `--use-theme` | open | parsed as in the Rust version, without effect yet |

## Command line behaviour

| Name | State | Evidence or reason |
| --- | --- | --- |
| argument errors: every message, stream and exit code | done | `cli:argument_errors` compares 73 command lines with the Rust version |
| `@file` arguments | done | text, empty, missing and folder: `turns:flags_without_a_server`, `chat:prompt_and_file_from_the_command_line`; pictures are attached without resizing: row images |
| arguments behind `--` | done | `turns:flags_without_a_server` |
| piped stdin as part of the prompt | done | `turns:flags_without_a_server`, `limits:piped_input_is_whole` |
| a misplaced subcommand is reported | done | `cli:argument_errors` |
| arguments that are not UTF-8 are refused | done | `cli:invalid_utf8_argument` |
| session flags that conflict are refused | done | `cli:argument_errors` |
| unknown `--flags` go to extensions, or are refused | open | refused as in the Rust version (`turns:flags_without_a_server`); no extension can register one yet |
| `--help` laid out for terminals under 80 columns | done | `cli:help_on_terminals`, 20 to 100 columns |
| `--help` lists flags of extensions | open |  |

## Subcommands

| Name | State | Evidence or reason |
| --- | --- | --- |
| `typo auth` | open |  |
| `typo install` | open |  |
| `typo remove` | open |  |
| `typo uninstall` | open |  |
| `typo list` | open |  |
| `typo update` | open |  |
| `typo extension` | open |  |
| `typo extensions` | open |  |
| `typo mcp` | open | `login` and `bus-bridge` are missing; the other subcommands have rows of their own |
| `typo preview` | open |  |
| `typo config` | open |  |
| `typo timp` | open |  |
| `typo secret` | done | `policy_secret:*` |
| `typo trigger` | open |  |
| `typo cron` | open |  |
| `typo dream` | open |  |
| `typo journal` | open |  |
| `typo guide` | done | `cli:guide`, every topic |
| `typo harnesses` | open |  |
| `typo panel` | open |  |
| `typo classify` | open |  |
| `typo acp` | open |  |
| `typo workflow` | done | `agents_workflow:*`; running one is the tool `workflow` |
| `typo logout` | open |  |
| `typo cron add` | open |  |
| `typo cron list` | open |  |
| `typo cron show` | open |  |
| `typo cron run` | open |  |
| `typo cron pause` | open |  |
| `typo cron resume` | open |  |
| `typo cron rm` | open |  |
| `typo cron logs` | open |  |
| `typo cron next` | open |  |
| `typo cron tick` | open |  |
| `typo cron install` | open |  |
| `typo cron uninstall` | open |  |
| `typo cron status` | open |  |
| `typo trigger add` | open |  |
| `typo trigger list` | open |  |
| `typo trigger rm` | open |  |
| `typo trigger fire` | open |  |
| `typo trigger serve` | open |  |
| `typo trigger install` | open |  |
| `typo trigger uninstall` | open |  |
| `typo trigger status` | open |  |
| `typo mcp list` | done | `mcp:list_stdio_servers`, `mcp:list_the_reference_server`, `mcp:list_time_limit` |
| `typo mcp add` | done | `mcp:add_and_remove_write_what_rust_writes`, `mcp:add_keeps_the_file_and_its_indentation`, `mcp:rejections` |
| `typo mcp remove` | done | `mcp:add_and_remove_write_what_rust_writes`, `mcp:rejections` |
| `typo mcp login` | open | fails with a message: no OAuth |
| `typo mcp logout` | done | `mcp:list_and_logout_without_a_server` |
| `typo mcp serve` | open | works, with rules and modes (`mcp:serve_*`); `typo_classify`, `typo_todo`, `read_only` of `typo_prompt` and prompt templates are missing |
| `typo mcp bus-bridge` | open | not written |
| `typo secret set` | done | `policy_secret:store_list_get_remove`, `policy_secret:hidden_prompt` |
| `typo secret list` | done | `policy_secret:store_list_get_remove`, `policy_secret:broken_vault` |
| `typo secret rm` | done | `policy_secret:store_list_get_remove` |
| `typo secret get` | done | `policy_secret:store_list_get_remove` |
| `typo secret run` | done | `policy_secret:run` |
| `typo secret path` | done | `policy_secret:refusals` |
| `typo extension new` | open |  |
| `typo extension list` | open |  |
| `typo extension check` | open |  |
| `typo auth check` | open |  |
| `typo auth print-api-key` | open |  |
| `typo auth print-bearer-token` | open |  |
| `typo workflow list` | done | `agents_workflow:list_and_show`, `agents_workflow:refused_files` |
| `typo workflow show` | done | `agents_workflow:list_and_show`, `agents_workflow:long_chain` |
| `typo workflow runs` | done | `agents_workflow:runs` |
| `typo workflow status` | done | `agents_workflow:runs` |
| `typo workflow delete` | done | `agents_workflow:delete` |
| `typo harnesses list` | open |  |
| `typo harnesses check` | open |  |

## Slash commands

| Name | State | Evidence or reason |
| --- | --- | --- |
| `/settings` | open |  |
| `/provider` | open |  |
| `/card` | open |  |
| `/theme` | open | says that it is missing |
| `/help` | open | lists this build's commands only |
| `/drive` | open |  |
| `/hive` | open |  |
| `/remote` | open |  |
| `/d` | open |  |
| `/agents` | open |  |
| `/undo` | open |  |
| `/secret-shield` | open |  |
| `/spend-bonus-credits` | open |  |
| `/jobs` | open |  |
| `/preview` | open |  |
| `/model` | open | takes a name (`chat:command_names`); no picker |
| `/tree` | open |  |
| `/thinking` | open | takes a name (`chat:command_names`); no picker |
| `/favourites` | open |  |
| `/favorites` | open |  |
| `/scoped-models` | open |  |
| `/export` | open |  |
| `/import` | open |  |
| `/share` | open |  |
| `/bug` | open |  |
| `/copy` | open | written; seen by hand only, the clipboard was not read back |
| `/name` | done | `chat:continue_rename_and_new`, `chat:command_names` |
| `/session` | open | shows the numbers as JSON, not the Rust layout |
| `/status` | open | shows the numbers as JSON, not the Rust layout |
| `/wallet` | open |  |
| `/timp` | open |  |
| `/proof` | open |  |
| `/keeper` | open |  |
| `/copy-code` | open |  |
| `/rename` | done | `chat:continue_rename_and_new`, `chat:command_names` |
| `/tools` | open |  |
| `/todos` | untested | same code as `/todo`; not typed in a test |
| `/panel` | open |  |
| `/tasks` | open |  |
| `/subagents` | open |  |
| `/workflow` | open | `list`, `show`, `status` (`agents:slash_commands`); running one is missing |
| `/wf` | open |  |
| `/codemode` | open |  |
| `/shells` | open | list, start and stop (`agents:slash_commands`); no panel |
| `/todo` | done | `context:commands` |
| `/goal` | done | `context:commands`, `chat:goal_goes_on` |
| `/loop` | done | `context:commands`, `context:loop_says_one_time` |
| `/permissions` | open | `status`, modes, `save`, `forget`, `reload` (`policy_session:commands_in_the_terminal`); without an argument it prints, it has no chooser |
| `/peers` | open |  |
| `/fast` | open |  |
| `/freehand` | open |  |
| `/agent` | open |  |
| `/mode` | open |  |
| `/coordinator` | open |  |
| `/doc` | open |  |
| `/aside` | open |  |
| `/tutorial` | open |  |
| `/journal` | open |  |
| `/sound` | open |  |
| `/changelog` | open |  |
| `/hotkeys` | open | shows this build's keys (`chat:command_names`), not the Rust list |
| `/fork` | open |  |
| `/clone` | open |  |
| `/trust` | open |  |
| `/login` | open |  |
| `/logout` | open |  |
| `/new` | done | `chat:continue_rename_and_new`, `chat:command_names` |
| `/clear` | done | `chat:continue_rename_and_new`, `chat:command_names` |
| `/compact` | done | `chat:compact_waits_for_the_run`, `chat:compact_in_the_terminal`; the summary itself is `context:compaction` |
| `/resume` | open |  |
| `/reload` | open |  |
| `/hooks` | done | `policy_session:commands_in_the_terminal` |
| `/reload-app` | open |  |
| `/exit` | done | `chat:command_names` |
| `/context` | open | the summary line (`context:commands`); not compared in full, `/context` over a long session untested |
| `/skills` | open |  |
| `/extensions` | open |  |
| `/cost` | open |  |
| `/price` | open |  |
| `/shortcuts` | open | shows this build's keys (`chat:command_names`), not the Rust list |
| `/keys` | open | shows this build's keys (`chat:command_names`), not the Rust list |
| `/quit` | done | `chat:command_names` |
| `/free` | open |  |
| `/usage` | open |  |
| `/buy-credits` | open |  |
| `/dashboard` | open |  |
| `/tos` | open |  |
| `/privacy-policy` | open |  |
| `/close-other-session` | open |  |
| `/invite` | open |  |
| `/referrals` | open |  |
| `/redeem` | open |  |
| `/feedback` | open |  |
| `/whats-new` | open |  |
| `/update` | open |  |
| `/mcp` | open | unknown to this build |
| `/llama` | open |  |
| commands of extensions, prompt templates and skills | open |  |

## Tools

| Name | State | Evidence or reason |
| --- | --- | --- |
| `ls` | done | `tools:ls`, `tools:file_urls` |
| `find` | done | `tools:find`, `tools:nul_in_a_search`, `tools:file_urls` |
| `grep` | done | `tools:grep`, `tools:nul_in_a_search`, `tools:file_urls` |
| `read` | done | `tools:read`, `tools:read_ranges`, `chat:chat_and_tools`; pictures: row images, `tools:file_urls`, `turns:a_path_that_is_refused` |
| `write` | done | `tools:write`, `chat:chat_and_tools`, `tools:file_urls` |
| `edit` | done | `tools:edit`, `tools:edit_random`, `chat:chat_and_tools`, `tools:file_urls` |
| `bash` | done | `tools:bash`, `tools:bash_processes`, `chat:chat_and_tools` |
| `powershell` | blocked | Windows-only: ../src/shell.rs refuses it elsewhere |
| `scheduled_job` | open |  |
| `background_shell` | done | `agents:background_turn`, `agents:shell_life`, `agents:background_bash_turn` |
| `codemode` | open |  |
| `classify` | open |  |
| `load_tools` | open |  |
| `share_document` | open |  |
| `ask_user` | open |  |
| `submit_plan` | open |  |
| `delegate_external_agent` | open |  |
| `fusion_plan` | open |  |
| `bg_output` | open |  |
| `bg_stop` | open |  |
| `bg_list` | open |  |
| `mobile_device` | open |  |
| `save_capability` | open |  |
| `reload_harness` | open |  |
| `tool_search` | done | `mcp:turn_tool_search`, `mcp:turn_search_then_call` |
| `capture_screenshot` | open |  |
| `search_skills` | open |  |
| `subagent` | open |  |
| `send_message` | open |  |
| `list_peers` | open |  |
| `wait_subagent` | open |  |
| `git_inspect` | open |  |
| `submit_review` | open |  |
| `todo` | done | `context:todo_tool`, `policy_turns:own_tools_of_other_modules` |
| `cron_create` | untested | same code as `/loop` (`context:commands`); no model called it in a test |
| `cron_list` | untested | same code as `/loop` (`context:commands`); no model called it in a test |
| `cron_update` | untested | no model called it in a test |
| `cron_delete` | untested | same code as `/loop` (`context:commands`); no model called it in a test |
| `workflow` | open | `list`, `status` and the refusals (`agents:workflow_tool`, `agents:workflow_turn`); it cannot start agents |
| `poll_messages` | open |  |
| `wait_for_message` | open |  |
| `typo_prompt` | open | over `typo mcp serve` (`mcp:serve_prompt_and_sessions`); `read_only` and `goal_max_continuations` are refused |
| `typo_classify` | open |  |
| `typo_todo` | open |  |
| `typo_sessions` | done | `mcp:serve_prompt_and_sessions` |
| `typo_models` | open | lists the models (`mcp:serve_protocol`), but no classifier models |
| `typo_goal` | open |  |
| `find_skill` | open |  |
| `free_pi_usage` | open |  |
| `free_pi_buy_credits` | open |  |
| `free_pi_docs` | open |  |
| `preview_3d_model` | open |  |
| `preview_media` | open |  |
| `web_search` | open |  |
| `docs_lookup` | open |  |
| `freepi_stack` | open |  |
| `create_website` | open |  |
| `manage_websites` | open |  |
| `generate_image` | open |  |
| `look_at_image` | open |  |
| `create_video` | open |  |
| `resume_video` | open |  |
| `image_to_svg` | open |  |
| `draft_tweet` | open |  |
| `create_artifact` | open |  |
| `agent_drive_save` | open |  |
| `agent_drive_get` | open |  |
| `agent_drive_list` | open |  |
| `mcp__<server>__<tool>` | open | called, with progress, images and links (`mcp:turn_*`); arguments are not checked against the schema, no codemode |
| tools of extensions | open |  |

## RPC commands

| Name | State | Evidence or reason |
| --- | --- | --- |
| `prompt` | done | `turns:rpc_conversation`, `turns:rpc_answers_without_a_server` |
| `steer` | done | `turns:rpc_queues_during_a_run`; queueing while idle is `agent:rpc_queues` |
| `follow_up` | done | `turns:rpc_queues_during_a_run`; queueing while idle is `agent:rpc_queues` |
| `abort` | done | `turns:rpc_abort_stops_the_command` |
| `abort_subagent` | open |  |
| `list_subagents` | open | answers that there are none (`agents:rpc_without_agents`) |
| `list_peers` | open |  |
| `send_bus_message` | open |  |
| `poll_bus_inbox` | open |  |
| `get_state` | done | `turns:rpc_answers_without_a_server`, `limits:state_without_a_model` |
| `get_messages` | done | `turns:rpc_answers_without_a_server` |
| `get_last_assistant_text` | done | `turns:rpc_conversation`, `turns:rpc_answers` |
| `get_session_stats` | open | lacks `contextUsage` |
| `get_available_models` | open | lacks the Claude Code models |
| `set_model` | done | `turns:rpc_answers_without_a_server` |
| `set_thinking_level` | done | `turns:rpc_answers_without_a_server` |
| `compact` | done | `context:compaction`, `context:compaction_too_small`, `context:compaction_summary_fails` |
| `new_session` | done | `turns:rpc_answers_without_a_server`, `turns:rpc_session_change_ends_the_run` |
| `switch_session` | done | `session_store:new_and_switch`, `turns:rpc_fork_clone_new_and_switch`, `turns:rpc_answers_without_a_server`, `limits:switch_to_a_session_that_cannot_be` |
| `fork` | done | `turns:rpc_fork_clone_new_and_switch`, `turns:rpc_answers_without_a_server` |
| `clone` | done | `turns:rpc_fork_clone_new_and_switch`, `turns:rpc_answers_without_a_server` |
| `export_html` | open |  |
| `bash` | done | `agent:rpc_shell_command`, `agent:rpc_abort_shell_command`, `saving:rpc_says_what_was_not_saved`, `limits:nul_in_an_rpc_command`, `limits:output_of_an_rpc_command`, `limits:vault_values_in_shell_output` |
| `abort_bash` | done | `agent:rpc_shell_command`, `agent:rpc_abort_shell_command`, `limits:background_writer_does_not_block_rpc` |
| `get_entries` | done | `turns:rpc_answers_without_a_server` |
| `get_tree` | done | `tree:shapes`, `tree:labels`, `tree:random_trees`, `tree:deep_branch` |
| `get_commands` | open | answers an empty list |
| `get_fork_messages` | done | `turns:rpc_answers_without_a_server` |
| `get_available_thinking_levels` | done | `turns:rpc_answers_without_a_server` |
| `cycle_thinking_level` | done | `turns:rpc_answers_without_a_server` |
| `cycle_model` | done | `turns:rpc_answers_without_a_server` |
| `set_session_name` | done | `turns:rpc_answers_without_a_server` |
| `set_steering_mode` | done | `turns:rpc_answers_without_a_server` |
| `set_follow_up_mode` | done | `turns:rpc_answers_without_a_server` |
| `clear_queue` | done | `turns:rpc_queues_during_a_run`, `agent:rpc_queues` |
| `set_auto_compaction` | done | `context:switches` |
| `set_auto_retry` | done | `context:switches` |
| `abort_retry` | done | `context:switches` |
| `extension_ui_response` | open |  |

## Events (JSON and RPC output)

| Name | State | Evidence or reason |
| --- | --- | --- |
| `response` | done | `turns:rpc_answers_without_a_server` |
| `agent_start` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `turn_start` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `message_start` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `message_update` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `message_end` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `tool_execution_start` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `tool_execution_update` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `tool_execution_end` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `subagent_update` | open |  |
| `agent_message` | open |  |
| `turn_end` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `agent_end` | done | `turns:openai_completions_turns`, `turns:tools_run_in_parallel` |
| `agent_settled` | done | `turns:rpc_conversation` |
| `compaction_start` | done | `context:overflow_and_threshold`, `context:compaction_too_small` |
| `compaction_end` | done | `context:overflow_and_threshold`, `context:compaction_too_small` |

## Provider APIs

| Name | State | Evidence or reason |
| --- | --- | --- |
| `openai-completions` | done | `provider:chat_requests_match_rust`, `provider:server_text_replies_match_rust` and `provider:server_tool_calls_match_rust` with a published model on a real llama.cpp server; hosted services have rows of their own |
| `openai-responses` | done | `provider:responses_requests_match_rust`, `provider:server_text_replies_match_rust` and `provider:server_tool_calls_match_rust` with a published model on a real llama.cpp server; hosted services have rows of their own |
| `anthropic-messages` | done | `provider:anthropic_requests_match_rust`, `provider:server_text_replies_match_rust` and `provider:server_tool_calls_match_rust` with a published model on a real llama.cpp server; hosted services have rows of their own |
| `google-generative-ai` | open |  |
| `google-vertex` | open |  |
| `bedrock-converse-stream` | open |  |
| `mistral-conversations` | open |  |
| `azure-openai-responses` | open |  |
| `openai-codex-responses` | open |  |
| `pi-messages` | open |  |
| external harness (Claude Code) | open |  |

## Providers

| Name | State | Evidence or reason |
| --- | --- | --- |
| `amazon-bedrock` | open |  |
| `ant-ling` | untested | needs a key; its API is done above |
| `anthropic` | untested | needs a key; its API is done above |
| `azure-openai-responses` | open |  |
| `baseten` | untested | needs a key; its API is done above |
| `boundless` | open |  |
| `cerebras` | untested | needs a key; its API is done above |
| `cloudflare-ai-gateway` | untested | needs a key; its API is done above |
| `cloudflare-workers-ai` | untested | needs a key; its API is done above |
| `deepseek` | untested | needs a key; its API is done above |
| `fireworks` | untested | needs a key; its API is done above |
| `free-pi` | open |  |
| `free-pi-defense` | open |  |
| `google` | open |  |
| `google-vertex` | open |  |
| `github-copilot` | open |  |
| `radius` | open |  |
| `typesafe` | open |  |
| `groq` | untested | needs a key; its API is done above |
| `huggingface` | untested | needs a key; its API is done above |
| `kimi-coding` | untested | needs a key; its API is done above |
| `meta` | untested | needs a key; its API is done above |
| `minimax` | untested | needs a key; its API is done above |
| `minimax-cn` | untested | needs a key; its API is done above |
| `mistral` | open |  |
| `moonshotai` | untested | needs a key; its API is done above |
| `moonshotai-cn` | untested | needs a key; its API is done above |
| `nvidia` | untested | needs a key; its API is done above |
| `openai` | untested | needs a key; its API is done above |
| `opencode` | open |  |
| `opencode-go` | untested | needs a key; its API is done above |
| `openrouter` | untested | needs a key; its API is done above |
| `qwen-token-plan` | untested | needs a key; its API is done above |
| `qwen-token-plan-cn` | untested | needs a key; its API is done above |
| `qwen-token-plan-individual` | untested | needs a key; its API is done above |
| `together` | untested | needs a key; its API is done above |
| `timp` | open |  |
| `vercel-ai-gateway` | untested | needs a key; its API is done above |
| `xai` | untested | needs a key; its API is done above |
| `xiaomi` | untested | needs a key; its API is done above |
| `xiaomi-token-plan-ams` | untested | needs a key; its API is done above |
| `xiaomi-token-plan-cn` | untested | needs a key; its API is done above |
| `xiaomi-token-plan-sgp` | untested | needs a key; its API is done above |
| `zai` | untested | needs a key; its API is done above |
| `zai-coding-cn` | untested | needs a key; its API is done above |

## Known provider addresses

| Name | State | Evidence or reason |
| --- | --- | --- |
| `302ai` | open |  |
| `abacus` | open |  |
| `ai21` | open |  |
| `aihubmix` | open |  |
| `aimlapi` | open |  |
| `alibaba` | open |  |
| `alibaba-cn` | open |  |
| `alibaba-coding-plan` | open |  |
| `amazon-nova` | open |  |
| `arcee` | open |  |
| `berget` | open |  |
| `byteplus` | open |  |
| `cheaperinference` | open |  |
| `chutes` | open |  |
| `cohere` | open |  |
| `cortecs` | open |  |
| `crusoe` | open |  |
| `deepinfra` | open |  |
| `digitalocean` | open |  |
| `edenai` | open |  |
| `evroc` | open |  |
| `featherless` | open |  |
| `friendli` | open |  |
| `gmicloud` | open |  |
| `greenpt` | open |  |
| `helicone` | open |  |
| `hetzner` | open |  |
| `hpc-ai` | open |  |
| `hyperbolic` | open |  |
| `inception` | open |  |
| `inference-net` | open |  |
| `io-net` | open |  |
| `jan` | open |  |
| `kilo` | open |  |
| `llama-cpp` | open |  |
| `llmgateway` | open |  |
| `lmstudio` | open |  |
| `longcat` | open |  |
| `lyber` | open |  |
| `modelscope` | open |  |
| `morph` | open |  |
| `nano-gpt` | open |  |
| `nearai` | open |  |
| `nebius` | open |  |
| `novita` | open |  |
| `nscale` | open |  |
| `ollama` | open |  |
| `ollama-cloud` | open |  |
| `opper` | open |  |
| `ovhcloud` | open |  |
| `parasail` | open |  |
| `perplexity` | open |  |
| `phala` | open |  |
| `poe` | open |  |
| `poolside` | open |  |
| `prime-intellect` | open |  |
| `qiniu` | open |  |
| `regolo` | open |  |
| `reka` | open |  |
| `requesty` | open |  |
| `sakana` | open |  |
| `sambanova` | open |  |
| `sarvam` | open |  |
| `scaleway` | open |  |
| `siliconflow` | open |  |
| `siliconflow-cn` | open |  |
| `stackit` | open |  |
| `stepfun` | open |  |
| `stepfun-cn` | open |  |
| `surplusintelligence` | open |  |
| `synthetic` | open |  |
| `tencent` | open |  |
| `tinfoil` | open |  |
| `upstage` | open |  |
| `venice` | open |  |
| `vllm` | open |  |
| `volcengine` | open |  |
| `vultr` | open |  |
| `wandb` | open |  |
| `writer` | open |  |
| `zenmux` | open |  |
| `zhipuai` | open |  |

## Sign-in flows

| Name | State | Evidence or reason |
| --- | --- | --- |
| `chatgpt_oauth.rs` | open |  |
| `codex_oauth.rs` | open |  |
| `copilot_oauth.rs` | open |  |
| `kimi_oauth.rs` | open |  |
| `meta_oauth.rs` | open |  |
| `openrouter_oauth.rs` | open |  |
| `radius_oauth.rs` | open |  |
| `xai_oauth.rs` | open |  |
| FreePi browser sign-in | open |  |
| FreePi device code | open |  |
| API key entry | open |  |
| token refresh under the credentials lock | open |  |

## File formats

| Name | State | Evidence or reason |
| --- | --- | --- |
| `settings.json` (global and project settings) | open | read, merged and trusted (`session_models:*`); most settings have no effect yet, nothing writes the file |
| `auth.json` (keys and tokens) | open | read (`session_models:list_auth_file`); no sign-in writes it |
| `models.json` (custom providers and models) | done | `session_models:list_custom_provider`, `session_models:models_json_errors`, `session_models:no_model_and_broken_models_json`, `limits:model_flags_without_a_prompt` |
| `trust.json` (trusted folders) | open | read (`session_models:project_settings_need_trust`); no command changes it |
| `permissions.json` (tool permissions) | done | `policy:rules`, `policy:broken_rules`, `policy_session:commands_in_the_terminal` |
| `keybindings.json` (keys) | open | read for the actions this interface has (`screens:keybindings`) |
| `mcp.json` (MCP servers) | open | read and written (`mcp:*`); OAuth options and codemode have no effect |
| `harnesses.json` (external harnesses) | open |  |
| `coordinators.json` (coordinator profiles) | open |  |
| `secrets.json` (`typo secret` store) | done | `policy_secret:*` |
| `accounts.json` (several accounts) | open |  |
| `freepi.json` (FreePi state) | open |  |
| `package.json` (package manifests) | open |  |
| session `.jsonl`, version 3 (Pi) | done | `session_store:*`, `turns:each_program_continues_the_others_session` |
| older session versions, migrated | done | `session_store:read_old_versions` |
| sessions in the agent folder, migrated | done | `session_store:old_layouts_are_migrated` |
| `oauth.json` and `settings.json` keys, migrated | done | `session_store:old_layouts_are_migrated` |
| `AGENTS.md`, `CLAUDE.md` and other context files | done | `agent:prompt_context_files`, `agent:prompt_parent_folders` |
| `SKILL.md` | open |  |
| prompt templates | open |  |
| agent modes (Markdown with frontmatter) | open |  |
| themes (JSON) | open | colour Markdown (`screens:theme_colours`, `screens:theme_variants`), not yet the rest of the terminal |
| models.dev and bundled model catalog | open | bundled (`session_models:list_every_key`, `session_models:catalog_index`); no refresh from models.dev |
| cron and trigger jobs | open |  |
| journal entries | open |  |
| HTML export | open |  |
| imported Claude Code, Codex and OpenCode histories | open |  |
| images: PNG, JPEG, GIF, WebP, BMP, TIFF, ICO | open |  |
| 3D models: OBJ, STL | open |  |
| secret references (`$NAME`, `!command`, `typo secret`) in keys | open |  |

## Environment variables read or passed on

| Name | State | Evidence or reason |
| --- | --- | --- |
| `AGENT_DRIVE_API_URL` | open |  |
| `AGENT_DRIVE_CONFIG` | open |  |
| `AGENT_DRIVE_CREDENTIALS` | open |  |
| `AI_AGENT` | open |  |
| `AI_GATEWAY_API_KEY` | open |  |
| `ANDROID_AVD_HOME` | open |  |
| `ANDROID_HOME` | open |  |
| `ANDROID_SDK_ROOT` | open |  |
| `ANDROID_USER_HOME` | open |  |
| `ANTHROPIC_API_KEY` | open |  |
| `ANTHROPIC_AUTH_TOKEN` | open |  |
| `ANTHROPIC_BASE_URL` | open |  |
| `ANTHROPIC_FEDERATION_RULE_ID` | open |  |
| `ANTHROPIC_IDENTITY_TOKEN_FILE` | open |  |
| `ANTHROPIC_OAUTH_TOKEN` | open |  |
| `ANTHROPIC_ORGANIZATION_ID` | open |  |
| `ANTHROPIC_PROFILE` | open |  |
| `ANTHROPIC_SERVICE_ACCOUNT_ID` | open |  |
| `ANTHROPIC_WORKSPACE_ID` | open |  |
| `ANT_LING_API_KEY` | open |  |
| `AWS_ACCESS_KEY_ID` | open |  |
| `AWS_BEARER_TOKEN_BEDROCK` | open |  |
| `AWS_BEDROCK_FORCE_CACHE` | open |  |
| `AWS_BEDROCK_FORCE_HTTP1` | open |  |
| `AWS_BEDROCK_SKIP_AUTH` | open |  |
| `AWS_CONFIG_FILE` | open |  |
| `AWS_CONTAINER_CREDENTIALS_FULL_URI` | open |  |
| `AWS_CONTAINER_CREDENTIALS_RELATIVE_URI` | open |  |
| `AWS_DEFAULT_PROFILE` | open |  |
| `AWS_DEFAULT_REGION` | open |  |
| `AWS_PROFILE` | open |  |
| `AWS_REGION` | open |  |
| `AWS_SECRET_ACCESS_KEY` | open |  |
| `AWS_SESSION_TOKEN` | open |  |
| `AWS_SHARED_CREDENTIALS_FILE` | open |  |
| `AWS_WEB_IDENTITY_TOKEN_FILE` | open |  |
| `AZURE_OPENAI_API_KEY` | open |  |
| `AZURE_OPENAI_API_VERSION` | open |  |
| `AZURE_OPENAI_BASE_URL` | open |  |
| `AZURE_OPENAI_DEPLOYMENT_NAME_MAP` | open |  |
| `AZURE_OPENAI_RESOURCE_NAME` | open |  |
| `BASETEN_API_KEY` | open |  |
| `BSDTAR_OPTIONS` | open |  |
| `CEREBRAS_API_KEY` | open |  |
| `CI` | open |  |
| `CLAUDE_AGENT_SDK_MCP_NO_PREFIX` | open |  |
| `CLAUDE_CODE_CHILD_NOTES_DIR` | open |  |
| `CLAUDE_CODE_CHILD_SESSION` | open |  |
| `CLAUDE_CODE_DISABLE_ATTACHMENTS` | open |  |
| `CLAUDE_CODE_DISABLE_AUTO_MEMORY` | open |  |
| `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS` | open |  |
| `CLAUDE_CODE_DISABLE_CLAUDE_MDS` | open |  |
| `CLAUDE_CODE_ENTRYPOINT` | open |  |
| `CLAUDE_CODE_EXECPATH` | open |  |
| `CLAUDE_CODE_MAX_MCP_DESCRIPTION_LENGTH` | open |  |
| `CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT` | open |  |
| `CLAUDE_CODE_MESSAGING_SOCKET` | open |  |
| `CLAUDE_CODE_MESSAGING_TOKEN` | open |  |
| `CLAUDE_CODE_OAUTH_REFRESH_TOKEN` | open |  |
| `CLAUDE_CODE_OAUTH_SCOPES` | open |  |
| `CLAUDE_CODE_OAUTH_TOKEN` | open |  |
| `CLAUDE_CODE_SESSION_ATTENDED` | open |  |
| `CLAUDE_CODE_SESSION_ID` | open |  |
| `CLAUDE_CODE_SSE_PORT` | open |  |
| `CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS` | open |  |
| `CLAUDE_CODE_USE_ANTHROPIC_AWS` | open |  |
| `CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD` | open |  |
| `CLAUDE_CODE_USE_BEDROCK` | open |  |
| `CLAUDE_CODE_USE_FOUNDRY` | open |  |
| `CLAUDE_CODE_USE_MANTLE` | open |  |
| `CLAUDE_CODE_USE_VERTEX` | open |  |
| `CLAUDE_CONFIG_DIR` | open |  |
| `CLAUDE_EFFORT` | open |  |
| `CLAUDE_PID` | open |  |
| `CLAUDE_PROJECT_DIR` | open |  |
| `CLOUDFLARE_ACCOUNT_ID` | open |  |
| `CLOUDFLARE_API_KEY` | open |  |
| `CLOUDFLARE_GATEWAY_ID` | open |  |
| `COLORFGBG` | open |  |
| `COLORTERM` | open |  |
| `COPILOT_GITHUB_TOKEN` | open |  |
| `DBUS_SESSION_BUS_ADDRESS` | open |  |
| `DEEPSEEK_API_KEY` | open |  |
| `DISPLAY` | open |  |
| `FIREWORKS_API_KEY` | open |  |
| `FREEPI_API_KEY` | open |  |
| `FREEPI_BASE_URL` | open |  |
| `FREEPI_BYO` | open |  |
| `FREEPI_BYO_ALLOW_ORIGIN` | open |  |
| `FREEPI_CHOICE` | open |  |
| `FREEPI_DEVICE_LOGIN` | open |  |
| `FREEPI_HERDR` | open |  |
| `FREEPI_KEEP_ENV_PROVIDERS` | open |  |
| `FREEPI_MAX_AUTONOMOUS_COMPACTIONS` | open |  |
| `FREEPI_MAX_AUTONOMOUS_TURNS` | open |  |
| `FREEPI_NO_CHOICE` | open |  |
| `FREEPI_NO_GRAVITY_PIXEL` | open |  |
| `FREEPI_NO_INTRO` | open |  |
| `FREEPI_NO_LOOP_GUARD` | open |  |
| `FREEPI_NO_TIPS` | open |  |
| `FREEPI_REF` | open |  |
| `FREEPI_SRC` | open |  |
| `FREEPI_TIMP_ENCLAVE_URL` | open |  |
| `FREEPI_TIMP_EXPECTED_MRTD` | open |  |
| `FREEPI_TIMP_EXPECTED_RTMR0` | open |  |
| `FREEPI_TIMP_EXPECTED_RTMR1` | open |  |
| `FREEPI_TIMP_EXPECTED_RTMR2` | open |  |
| `FREEPI_TIMP_EXPECTED_RTMR3` | open |  |
| `FREEPI_TIMP_MODEL` | open |  |
| `FREEPI_TIMP_STREAM` | open |  |
| `FREEPI_TIMP_UPSTREAM_BASE_URL` | open |  |
| `FREEPI_TIMP_UPSTREAM_TOKEN` | open |  |
| `GCLOUD_PROJECT` | open |  |
| `GEMINI_API_KEY` | open |  |
| `GHOSTTY_RESOURCES_DIR` | open |  |
| `GIT_ALLOW_PROTOCOL` | open |  |
| `GIT_ALTERNATE_OBJECT_DIRECTORIES` | open |  |
| `GIT_AUTHOR_DATE` | open |  |
| `GIT_AUTHOR_EMAIL` | open |  |
| `GIT_AUTHOR_NAME` | open |  |
| `GIT_CEILING_DIRECTORIES` | open |  |
| `GIT_COMMITTER_DATE` | open |  |
| `GIT_COMMITTER_EMAIL` | open |  |
| `GIT_COMMITTER_NAME` | open |  |
| `GIT_COMMON_DIR` | open |  |
| `GIT_CONFIG` | open |  |
| `GIT_CONFIG_COUNT` | open |  |
| `GIT_CONFIG_GLOBAL` | open |  |
| `GIT_CONFIG_NOSYSTEM` | open |  |
| `GIT_CONFIG_PARAMETERS` | open |  |
| `GIT_DIR` | open |  |
| `GIT_DISCOVERY_ACROSS_FILESYSTEM` | open |  |
| `GIT_EDITOR` | open |  |
| `GIT_EXEC_PATH` | open |  |
| `GIT_EXTERNAL_DIFF` | open |  |
| `GIT_INDEX_FILE` | open |  |
| `GIT_LITERAL_PATHSPECS` | open |  |
| `GIT_NAMESPACE` | open |  |
| `GIT_NO_LAZY_FETCH` | open |  |
| `GIT_OBJECT_DIRECTORY` | open |  |
| `GIT_OPTIONAL_LOCKS` | open |  |
| `GIT_PAGER` | open |  |
| `GIT_TERMINAL_PROMPT` | open |  |
| `GIT_TRACE` | open |  |
| `GIT_TRACE2` | open |  |
| `GIT_TRACE2_EVENT` | open |  |
| `GIT_TRACE2_PERF` | open |  |
| `GIT_TRACE_SETUP` | open |  |
| `GIT_WORK_TREE` | open |  |
| `GOOGLE_APPLICATION_CREDENTIALS` | open |  |
| `GOOGLE_CLOUD_API_KEY` | open |  |
| `GOOGLE_CLOUD_LOCATION` | open |  |
| `GOOGLE_CLOUD_PROJECT` | open |  |
| `GOOGLE_CLOUD_QUOTA_PROJECT` | open |  |
| `GROQ_API_KEY` | open |  |
| `HERDR_BIN_PATH` | open |  |
| `HERDR_ENV` | open |  |
| `HERDR_PANE_ID` | open |  |
| `HF_HOME` | open |  |
| `HF_TOKEN` | open |  |
| `HF_TOKEN_PATH` | open |  |
| `HOME` | open |  |
| `HTTPS_PROXY` | open |  |
| `HTTP_PROXY` | open |  |
| `ITERM_SESSION_ID` | open |  |
| `KIMI_API_KEY` | open |  |
| `KIMI_CODE_OAUTH_HOST` | open |  |
| `KIMI_OAUTH_HOST` | open |  |
| `KITTY_WINDOW_ID` | open |  |
| `LANG` | open |  |
| `LC_ALL` | open |  |
| `LLAMA_API_KEY` | open |  |
| `LLAMA_BASE_URL` | open |  |
| `MAX_MCP_OUTPUT_TOKENS` | open |  |
| `MCP_TOOL_TIMEOUT` | open |  |
| `META_API_KEY` | open |  |
| `MINIMAX_API_KEY` | open |  |
| `MINIMAX_CN_API_KEY` | open |  |
| `MISTRAL_API_KEY` | open |  |
| `MOONSHOT_API_KEY` | open |  |
| `MOSH_CONNECTION` | open |  |
| `NODE_OPTIONS` | open |  |
| `NODE_PATH` | open |  |
| `NO_COLOR` | open |  |
| `NVIDIA_API_KEY` | open |  |
| `OPENAI_API_KEY` | open |  |
| `OPENCODE_API_KEY` | open |  |
| `OPENCODE_CONFIG_CONTENT` | open |  |
| `OPENCODE_PERMISSION` | open |  |
| `OPENROUTER_API_KEY` | open |  |
| `PATH` | open |  |
| `PI_ARCHIVE` | open |  |
| `PI_CACHE_RETENTION` | open |  |
| `PI_CLEAR_ON_SHRINK` | open |  |
| `PI_CODING_AGENT` | open |  |
| `PI_CODING_AGENT_DIR` | done | `cli:agent_folder` |
| `PI_CODING_AGENT_SESSION_DIR` | open |  |
| `PI_EXTRACT_DIR` | open |  |
| `PI_HARDWARE_CURSOR` | open |  |
| `PI_HYPERLINKS` | open |  |
| `PI_IMAGE_PROTOCOL` | open |  |
| `PI_INSTALLER_API_BASE` | open |  |
| `PI_LATEST_VERSION_URL` | open |  |
| `PI_MANAGED_INSTALL_ROOT` | open |  |
| `PI_MODEL` | open |  |
| `PI_OAUTH_CALLBACK_HOST` | open |  |
| `PI_OFFLINE` | open |  |
| `PI_PACKAGE_DIR` | open |  |
| `PI_PORT_EXTERNAL_EDITOR_FILE` | open |  |
| `PI_PROVIDER` | open |  |
| `PI_RADIUS_GATEWAY` | open |  |
| `PI_REASONING_LEVEL` | open |  |
| `PI_SESSION_FILE` | open |  |
| `PI_SESSION_ID` | open |  |
| `PI_SHARE_VIEWER_URL` | open |  |
| `PI_SKIP_VERSION_CHECK` | open |  |
| `PI_TRUE_COLOR` | open |  |
| `PI_TUI_ESC_TIMEOUT` | open |  |
| `PULSE_SERVER` | open |  |
| `QWEN_TOKEN_PLAN_API_KEY` | open |  |
| `QWEN_TOKEN_PLAN_CN_API_KEY` | open |  |
| `RADIUS_API_KEY` | open |  |
| `SHELL` | open |  |
| `SSH_CLIENT` | open |  |
| `SSH_CONNECTION` | open |  |
| `SSH_TTY` | open |  |
| `TAR_OPTIONS` | open |  |
| `TERM` | open |  |
| `TERMINAL_EMULATOR` | open |  |
| `TERMUX_VERSION` | open |  |
| `TERM_PROGRAM` | open |  |
| `TERM_PROGRAM_VERSION` | open |  |
| `TIMP_AMOUNT` | open |  |
| `TIMP_API_KEY` | open |  |
| `TIMP_BUYER_PRIVATE_KEY` | open |  |
| `TIMP_CONTRACT` | open |  |
| `TIMP_CONTRACT_ADDRESS` | open |  |
| `TIMP_DB_PATH` | open |  |
| `TIMP_DEST` | open |  |
| `TIMP_DRY_RUN` | open |  |
| `TIMP_EXPECTED_CHAIN_ID` | open |  |
| `TIMP_KEEPER_STATUS_URL` | open |  |
| `TIMP_MARKET_ADDRESS` | open |  |
| `TIMP_MARKET_POLICY` | open |  |
| `TIMP_NO_AUTO_INSTALL` | open |  |
| `TIMP_PROVIDERS` | open |  |
| `TIMP_PROXY_ALLOW_ORIGIN` | open |  |
| `TIMP_PROXY_TOKEN` | open |  |
| `TIMP_PROXY_URL` | open |  |
| `TIMP_PYTHON` | open |  |
| `TIMP_READER_PRIVATE_KEY` | open |  |
| `TIMP_REGISTRY_PATH` | open |  |
| `TIMP_REGISTRY_URL` | open |  |
| `TIMP_RPC_URL` | open |  |
| `TIMP_USDC_ADDR` | open |  |
| `TMUX` | open |  |
| `TOGETHER_API_KEY` | open |  |
| `TYPESAFE_API_KEY` | open |  |
| `TYPO_AGENT_DIR` | done | `cli:agent_folder` |
| `TYPO_AUTOMATION` | open |  |
| `TYPO_AUTO_UPDATE` | open |  |
| `TYPO_BUS_SOCKET` | open |  |
| `TYPO_BUS_TOKEN` | open |  |
| `TYPO_CHROME_PATH` | open |  |
| `TYPO_CLAUDE_CODE_ASKS` | open |  |
| `TYPO_DEV_RELOAD` | open |  |
| `TYPO_FRAME_MARK` | open |  |
| `TYPO_HARNESS_NAME` | open |  |
| `TYPO_HOOK_EVENT` | done | `policy_session:what_hooks_read_and_when_a_session_ends` |
| `TYPO_HOT_RELOAD_POLICY` | open |  |
| `TYPO_JOB_ID` | open |  |
| `TYPO_JOB_NAME` | open |  |
| `TYPO_OFFLINE` | open |  |
| `TYPO_PROJECT_DIR` | open |  |
| `TYPO_RELOAD_HANDOFF` | open |  |
| `TYPO_SELF_UPDATE` | open |  |
| `TYPO_SESSION_DIR` | open |  |
| `TYPO_SESSION_ID` | open |  |
| `TYPO_SKIP_ONBOARDING` | open |  |
| `TYPO_SOUND` | open |  |
| `TYPO_SUBAGENT_ACCOUNTS` | open |  |
| `TYPO_SUBAGENT_ALLOW_EDITS` | open |  |
| `TYPO_SUBAGENT_API_KEY` | open |  |
| `TYPO_SUBAGENT_ASK` | open |  |
| `TYPO_SUBAGENT_CONVERSATIONS` | open |  |
| `TYPO_SUBAGENT_CUSTOM_API` | open |  |
| `TYPO_SUBAGENT_CUSTOM_BASE_URL` | open |  |
| `TYPO_SUBAGENT_CUSTOM_MODEL` | open |  |
| `TYPO_SUBAGENT_CUSTOM_PROVIDER` | open |  |
| `TYPO_SUBAGENT_DEPTH` | open |  |
| `TYPO_SUBAGENT_DETACHED` | open |  |
| `TYPO_SUBAGENT_FIRST_CHILD` | open |  |
| `TYPO_SUBAGENT_FREEPI_SESSION` | open |  |
| `TYPO_SUBAGENT_HANDLE` | open |  |
| `TYPO_SUBAGENT_HAS_RULES` | open |  |
| `TYPO_SUBAGENT_ID` | open |  |
| `TYPO_SUBAGENT_MAX_DEPTH` | open |  |
| `TYPO_SUBAGENT_MODEL` | open |  |
| `TYPO_SUBAGENT_PARENT` | open |  |
| `TYPO_SUBAGENT_READ_ONLY` | open |  |
| `TYPO_SUBAGENT_REMAINING_SECS` | open |  |
| `TYPO_SUBAGENT_RESULT_FILE` | open |  |
| `TYPO_SUBAGENT_ROLE` | open |  |
| `TYPO_SUBAGENT_ROOT` | open |  |
| `TYPO_SUBAGENT_RULE_ANCHOR` | open |  |
| `TYPO_SUBAGENT_SERVICE_TIER` | open |  |
| `TYPO_SUBAGENT_TOTAL_REMAINING` | open |  |
| `TYPO_TIMP` | open |  |
| `TYPO_TRIGGER` | open |  |
| `TYPO_WAV_PATH` | open |  |
| `TZ` | open |  |
| `USERPROFILE` | open |  |
| `WARP_SESSION_ID` | open |  |
| `WARP_TERMINAL_SESSION_UUID` | open |  |
| `WAYLAND_DISPLAY` | open |  |
| `WEZTERM_PANE` | open |  |
| `WINDIR` | open |  |
| `WSL_DISTRO_NAME` | open |  |
| `WSL_INTEROP` | open |  |
| `WT_SESSION` | open |  |
| `XAI_API_KEY` | open |  |
| `XAUTHORITY` | open |  |
| `XDG_CACHE_HOME` | open |  |
| `XDG_CONFIG_HOME` | open |  |
| `XDG_RUNTIME_DIR` | open |  |
| `XDG_SESSION_TYPE` | open |  |
| `XIAOMI_API_KEY` | open |  |
| `XIAOMI_TOKEN_PLAN_AMS_API_KEY` | open |  |
| `XIAOMI_TOKEN_PLAN_CN_API_KEY` | open |  |
| `XIAOMI_TOKEN_PLAN_SGP_API_KEY` | open |  |
| `ZAI_API_KEY` | open |  |
| `ZAI_CODING_CN_API_KEY` | open |  |

## Key actions

| Name | State | Evidence or reason |
| --- | --- | --- |
| `tui.editor.historyPrevious` | done | `tui:shell_commands_history_and_abort`, the default key |
| `tui.editor.historyNext` | done | `tui:shell_commands_history_and_abort`, the default key |
| `app.thinking.cycle` | open |  |
| `app.model.cycleForward` | open |  |
| `app.model.cycleBackward` | open |  |
| `app.model.select` | open |  |
| `app.message.copy` | open |  |
| `app.message.copyCode` | open |  |
| `app.message.pickCode` | open |  |
| `app.clipboard.pasteImage` | open |  |
| `app.session.tree` | open |  |
| `app.session.new` | open |  |
| `app.session.fork` | open |  |
| `app.session.resume` | open |  |
| `app.interrupt` | done | `tui:shell_commands_history_and_abort`, the default key |
| `app.clear` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `app.exit` | done | `tui:terminal_is_restored`, the default key |
| `app.editor.external` | open |  |
| `tui.editor.undo` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.deleteToLineEnd` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.deleteToLineStart` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.deleteWordBackward` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.deleteWordForward` | open |  |
| `tui.editor.deleteCharBackward` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.deleteCharForward` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.yank` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.yankPop` | open |  |
| `tui.editor.cursorLineStart` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.cursorLineEnd` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.cursorWordLeft` | open |  |
| `tui.editor.cursorWordRight` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.input.newLine` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.input.submit` | done | `tui:commands`, the default key |
| `tui.input.tab` | open |  |
| `tui.editor.cursorUp` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.cursorDown` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.cursorRight` | done | `tui:editing_keys`, the default key; rebinding is the row `keybindings.json` |
| `tui.editor.cursorLeft` | open |  |
| `tui.editor.pageUp` | open |  |
| `tui.editor.pageDown` | open |  |
| `tui.editor.jumpForward` | open |  |
| `tui.editor.jumpBackward` | open |  |
| `app.panel` | open |  |
| `tui.select.up` | open |  |
| `tui.select.down` | open |  |
| `tui.select.pageUp` | open |  |
| `tui.select.pageDown` | open |  |
| `tui.select.confirm` | open |  |
| `tui.select.cancel` | open |  |
| `app.models.save` | open |  |
| `app.thinking.save` | open |  |
| `app.tree.foldOrUp` | open |  |
| `app.tree.unfoldOrDown` | open |  |
| `app.tree.editLabel` | open |  |
| `app.tree.toggleLabelTimestamp` | open |  |
| `app.tools.expand` | done | `tui:fullscreen_scroll_and_resize`, the default key |
| `app.thinking.toggle` | open |  |
| `app.session.toggleNamedFilter` | open |  |
| `app.session.togglePath` | open |  |
| `app.session.toggleSort` | open |  |
| `app.suspend` | open |  |
| `app.message.followUp` | done | `chat:alt_up_takes_the_queue`, the default key |
| `app.message.dequeue` | done | `chat:alt_up_takes_the_queue`, the default key |
| `tui.input.copy` | open |  |
| `tui.altScreen.pageUp` | done | `tui:fullscreen_scroll_and_resize`, the default key |
| `tui.altScreen.pageDown` | done | `tui:fullscreen_scroll_and_resize`, the default key |
| `tui.altScreen.halfPageUp` | open |  |
| `tui.altScreen.halfPageDown` | open |  |
| `tui.altScreen.lineUp` | open |  |
| `tui.altScreen.lineDown` | open |  |
| `tui.altScreen.previousPrompt` | open |  |
| `tui.altScreen.nextPrompt` | open |  |
| `tui.altScreen.search` | open |  |
| `tui.altScreen.searchNext` | open |  |
| `tui.altScreen.searchPrevious` | open |  |
| `tui.altScreen.searchClose` | open |  |
| `tui.altScreen.top` | open |  |
| `tui.altScreen.bottom` | open |  |
| `app.session.rename` | open |  |
| `app.session.delete` | open |  |
| `app.session.deleteNoninvasive` | open |  |
| `app.models.enableAll` | open |  |
| `app.models.clearAll` | open |  |
| `app.models.toggleProvider` | open |  |
| `app.models.reorderUp` | open |  |
| `app.models.reorderDown` | open |  |
| `app.tree.filter.default` | open |  |
| `app.tree.filter.noTools` | open |  |
| `app.tree.filter.userOnly` | open |  |
| `app.tree.filter.labeledOnly` | open |  |
| `app.tree.filter.all` | open |  |
| `app.tree.filter.cycleForward` | open |  |
| `app.tree.filter.cycleBackward` | open |  |

## Settings

| Name | State | Evidence or reason |
| --- | --- | --- |
| `apiKeys` | open |  |
| `asideEnabled` | open |  |
| `asideIntervalSecs` | open |  |
| `asideModel` | open |  |
| `authServerMetadataUrl` | open |  |
| `autoResize` | open |  |
| `baseDelayMs` | done | `context:retry`, `context:switches` |
| `blockImages` | open |  |
| `bytesPerToolToken` | open |  |
| `callbackPort` | open |  |
| `callbackUrl` | open |  |
| `clientId` | open |  |
| `clientName` | open |  |
| `clientSecret` | open |  |
| `colorBlindFriendly` | open |  |
| `compaction` | done | `context:overflow_and_threshold`, `context:switches`, `context:budget_settings` |
| `contextBudget` | untested | read and reported as in the Rust version (`context:budget_settings`); a prompt that had to be cut to fit was not compared |
| `defaultClassifierModel` | open |  |
| `defaultModel` | done | `session_models:settings_default_model` |
| `defaultProvider` | done | `session_models:settings_default_model` |
| `defaultThinkingLevel` | open |  |
| `defaultTools` | open |  |
| `deviceId` | open |  |
| `editorPaddingX` | open |  |
| `enabled` | open |  |
| `enabledModels` | open |  |
| `enableSkillCommands` | open |  |
| `freeModeAtStartup` | open |  |
| `freepiSecretShield` | open |  |
| `fullscreenBottomMargin` | open |  |
| `fullscreenExitOutput` | open |  |
| `harnesses` | open |  |
| `hooks` | done | `policy_session:*`, `policy_turns:hooks_around_a_call`, `policy_turns:a_stop_hook_sends_the_model_on`, `limits:nul_in_a_configured_command` |
| `httpIdleTimeoutMs` | open |  |
| `httpProxy` | open |  |
| `idleCompaction` | untested | written; no test waits for an idle session |
| `images` | open |  |
| `journal` | open |  |
| `keepRecentTokens` | done | `context:overflow_and_threshold` |
| `lastChangelogVersion` | open |  |
| `maxAgentDelayMs` | open |  |
| `maxRequests` | open |  |
| `maxRetries` | done | `context:retry` |
| `maxSubagents` | open |  |
| `maxSubagentsTotal` | open |  |
| `modelOverrides` | open |  |
| `modelThinkingLevels` | open |  |
| `npmCommand` | open |  |
| `outputPad` | open |  |
| `packages` | open |  |
| `permissionClassifierThreshold` | open |  |
| `permissionMode` | open | as `--permission-mode` (`policy:modes_of_files`, `limits:modes_that_cannot_be_read_stop_the_tools`); `auto` has no classifier |
| `reserveTokens` | open |  |
| `retry` | done | `context:retry`, `context:switches` |
| `scope` | open |  |
| `serviceTier` | open |  |
| `sessionSpendLimit` | done | `context:spending_limit_stops_compaction`, `policy_session:spending_limit_of_a_continued_session`, `limits:spending_limit_is_not_ignored` |
| `shellCommandPrefix` | done | `tools:bash_settings`, for the user's own commands `limits:output_of_an_rpc_command` |
| `shellPath` | done | `tools:bash_settings` |
| `showResponseStats` | open |  |
| `skills` | open |  |
| `skipPrompt` | open |  |
| `sound` | open |  |
| `statusLine` | open |  |
| `steeringMode` | open |  |
| `taskRetention` | open |  |
| `telemetry` | open |  |
| `theme` | open | colours Markdown only (`screens:theme_colours`) |
| `thinkingBudgets` | open |  |
| `transport` | open |  |
| `tuiMode` | open |  |
| `websockets` | open |  |
| `allowSelfBinaryExec` | open |  |
| `autocompleteMaxVisible` | open |  |
| `autoUpdate` | open |  |
| `branchSummary` | open |  |
| `cacheWarming` | open |  |
| `claudeCodeUseApiKey` | open |  |
| `codemode` | open |  |
| `collapseChangelog` | open |  |
| `defaultProjectTrust` | open |  |
| `doubleEscapeAction` | open |  |
| `enableInstallTelemetry` | open |  |
| `extensions` | open |  |
| `externalEditor` | open |  |
| `followUpMode` | open |  |
| `fullscreenCopyOnSelect` | open |  |
| `fullscreenScrollbar` | open |  |
| `fullscreenWheelScrollLines` | open |  |
| `hideThinkingBlock` | open |  |
| `hotReloadMaxPerWindow` | open |  |
| `hotReloadPolicy` | open |  |
| `maxSubagentDepth` | open |  |
| `peerBus` | open |  |
| `permissionClassifierModel` | open |  |
| `quietStartup` | open |  |
| `removedDefaultProvider` | open |  |
| `sessionDir` | open |  |
| `shellToolTimeoutSeconds` | open |  |
| `showCacheMissNotices` | open |  |
| `showHardwareCursor` | open |  |
| `spendBonusCredits` | open |  |
| `subagents` | open |  |
| `terminal` | open |  |
| `treeFilterMode` | open |  |

## Exit codes

| Name | State | Evidence or reason |
| --- | --- | --- |
| 0: Success | done | `cli:version` |
| 1: Error or aborted request | done | `cli:argument_errors`, `turns:flags_without_a_server`, `limits:model_flags_without_a_prompt`, `limits:piped_input_is_whole` |
| 3: Spending limit reached (-p and --mode json) | done | `policy_turns:spending_limit` |
| 129: Terminated by SIGHUP | done | `agent:signal_while_waiting_for_stdin`, `turns:interrupt_in_print_mode` |
| 130: Terminated by SIGINT | done | `agent:signal_while_waiting_for_stdin`, `turns:interrupt_in_print_mode` |
| 143: Terminated by SIGTERM | done | `agent:signal_while_waiting_for_stdin`, `turns:interrupt_in_print_mode`, `saving:signal_records_a_shell_command` |

## Other platforms

| Name | State | Evidence or reason |
| --- | --- | --- |
| Windows console input and output | blocked | Windows-only |
| Windows clipboard and sound | blocked | Windows-only |
| macOS sound (`afplay`) | blocked | macOS-only |
| macOS clipboard (`pbcopy`, `osascript`) | blocked | macOS-only |
| macOS screenshots (`screencapture`) | blocked | macOS-only |
| macOS scheduled jobs (`launchd`) | blocked | macOS-only |

## Interactive and runtime behaviour

| Name | State | Evidence or reason |
| --- | --- | --- |
| first start: how to start (free models or own account) | open | src/freepi/choice.rs, src/interactive/auth.rs, src/interactive.rs; Esc asks again next time, Ctrl+C leaves and saves nothing |
| first start: theme picker with live preview | open | src/interactive/settings/theme.rs, src/interactive/settings.rs; key `c` for colour-blind colours, `TYPO_SKIP_ONBOARDING` skips it |
| first start: how to work (ask me first or run freely) | open | src/interactive.rs, src/permissions.rs; until it is answered Typo asks before changes |
| trust question for a project folder | open | src/lib.rs, src/resources.rs, src/interactive.rs; lists what the folder would load, code first; here an undecided folder is not asked about |
| start card: model, folder and tips | open | src/interactive.rs, src/canvas.rs; model and folder are drawn (`tui:terminal_is_restored` sees the card), its layout at each width and its tips were not compared |
| start listing of context files, skills, prompts, extensions and themes | open | src/interactive/startup.rs; `quietStartup`, `--verbose`, conflicts between skills |
| start warnings: theme, `models.json`, `mcp.json`, settings, packages that do not load | open | src/interactive.rs, src/lib.rs; broken permission modes and rules are named (`limits:terminal_says_that_it_asks`), the others are not |
| notes of a new version shown once at start | open | src/interactive/changelog.rs; `lastChangelogVersion`, `collapseChangelog` |
| rotating tips at the prompt and during a long wait | open | src/working_indicator.rs, src/interactive.rs; `FREEPI_NO_TIPS` |
| message kept in the box when no model is connected | open | src/interactive.rs; opens the provider list; not tested here |
| leaving asks when agents or background commands work | open | src/interactive.rs; `/quit` a second time during a reply |
| `exit`, `quit`, `:q` and `bye` as a whole message leave | open | src/interactive.rs; here only `/quit` and `/exit` do |
| resume command shown on leaving | open | src/interactive.rs, src/lib.rs; `typo --session …`; here only a goodbye line |
| conversation printed on leaving full screen | open | src/interactive.rs, src/editor_viewport.rs; `fullscreenExitOutput` set to `transcript` |
| terminal given back on exit and on SIGTERM, SIGHUP and SIGINT | done | `tui:terminal_is_restored`: modes, main screen, cursor and exit code, in both screen modes |
| suspend and continue (Ctrl+Z, `fg`) redraws the screen | open | src/editor.rs, src/terminal.rs; written, no test |
| window title with session name and folder | open | src/interactive.rs, src/events.rs |
| terminal progress report (OSC 9;4) | open | src/events.rs; `terminal.showTerminalProgress` |
| hostile or broken terminal input never crashes the interface | done | `tui:hostile_input` |
| text in the conversation cannot send terminal commands | done | `tui:transcript_of_events`, `tui:shell_commands_history_and_abort` |
| keyboard protocols: Kitty, modifyOtherKeys, plain | open | src/keyboard_protocol.rs, src/stdin_buffer.rs, src/terminal.rs; written, tested only with the keys that tmux sends |
| terminal colours asked for (OSC 10 and 11) and light or dark theme chosen from them | open | src/terminal_palette.rs, src/system_theme.rs; here only from `COLORFGBG` (`screens:theme_variants`) |
| colour depth: 24 bit, 256 colours, `TERM=dumb` | open | src/canvas.rs, src/terminal_image.rs; Markdown in 24 bit and 256 colours is the same (`screens:theme_variants`); `terminal.trueColor` and `dumb` missing |
| links clickable in terminals that support it, also through tmux | open | src/terminal_image.rs, src/interactive/markdown.rs; written, the link targets were not compared; no `terminal.hyperlinks`, no question to tmux |
| terminal resize wraps everything again | open | src/editor_viewport.rs, src/interactive.rs; full screen works (`tui:fullscreen_scroll_and_resize`); regular mode not tested |
| narrow windows never overflow | open | src/wrap.rs, src/editor_layout.rs, src/footer.rs; drawn at 1 to 45 columns without a crash (`tui:narrow_transcript_never_overflows`); the width of the rows is not measured |
| inner margins of editor and output, bottom margin, shrinking frame, hardware cursor | open | src/editor_layout.rs, src/editor.rs, src/canvas.rs; `editorPaddingX`, `outputPad`, `fullscreenBottomMargin`, `terminal.clearOnShrink`, `showHardwareCursor` |
| theme applied to the whole screen | open | src/canvas.rs, src/interactive/markdown.rs; background, editor, footer, cards and diffs; here only Markdown (`screens:theme_colours`) |
| mouse wheel scrolls the conversation, faster on quick turns | open | src/wheel_scroll.rs, src/editor.rs; here a fixed number of rows, without a test; `terminal.fullscreenWheelScrollLines` |
| mouse selection copies text, over the edge of the screen too | open | src/editor_viewport.rs, src/editor.rs; `terminal.fullscreenCopyOnSelect`, and a note that it was copied |
| mouse in the message box: click places the cursor | open | src/editor.rs, src/editor_layout.rs |
| mouse in dialogs, pickers and panels | open | src/session_picker.rs, src/modal.rs, src/interactive/panel/mod.rs; click a choice, a tab or a key, wheel to scroll |
| scrollbar in full screen | open | src/editor_viewport.rs; drawn, dragged, hidden after a second; `terminal.fullscreenScrollbar` |
| scroll position kept while a reply streams, with a way back to the end | open | src/editor_viewport.rs; scrolling is there, the button and the pinning to a new prompt are not |
| transcript search | open | src/transcript_search.rs, src/editor_viewport.rs; overlay, count, next and previous, marks in the text |
| Markdown: headings, emphasis, lists, tasks, quotes, code blocks, rules, HTML | done | `screens:markdown_dark`, `screens:markdown_narrow`, `screens:markdown_very_narrow`, the same cells and colours as the Rust version |
| Markdown: tables, also wider than the window | done | `screens:markdown_dark`, `screens:markdown_narrow`, `screens:markdown_very_narrow` |
| Markdown: links, references and bare addresses | done | `screens:markdown_dark`; text and colours; the clickable part is a row of its own |
| Markdown: LaTeX formulas | open | src/interactive/markdown/latex.rs, src/interactive/markdown.rs; `$…$`, `$$…$$`, `\(…\)`, `\[…\]`; here only prices and variables stay as they are (`screens:markdown_dark`) |
| Markdown: a reply that is still being written | open | src/interactive/markdown.rs, src/turn_input.rs; half a fence or formula is held back and the text does not jump; the fence is written, no test |
| user messages with chevron and tinted background | open | src/interactive/markdown.rs; the chevron is drawn (`tui:transcript_of_events`), the look was not compared |
| reasoning: heading, bar at the side, collapsed or hidden | open | src/interactive/transcript.rs; shown before the answer (`chat:reasoning_is_shown`); look not compared, `hideThinkingBlock` not read or saved |
| live reasoning: last three lines while the model thinks | open | src/working_indicator.rs |
| working line: time, stop key, tokens, speed, what runs | open | src/working_indicator.rs; names a slow shell command; here a spinner and `Esc to interrupt` |
| answer time, speed and date under a finished reply | open | src/interactive/transcript.rs; `showResponseStats` |
| tool rows: calls of one tool share a row that counts up | open | src/interactive/tool_rows.rs; here a row for each call |
| tool rows: folded results and Ctrl+O to open all | open | src/interactive/transcript.rs; Ctrl+O works for shell output (`tui:fullscreen_scroll_and_resize`); the summary line of each tool was not compared |
| tool rows: preview of an edit or a new file with coloured diff | open | src/interactive/transcript.rs, src/edit.rs; the diff is shown (`tui:transcript_of_events`); colours, line numbers and folding not compared |
| tool rows: denied, stopped and never run calls | open | src/interactive/transcript.rs; denied is shown (`policy_turns:the_terminal_asks`); a saved call without a result is not marked as not run |
| tool rows: MCP and extension tools as `server · tool key=value` | open | src/interactive/transcript.rs |
| tool rows: live output of a running command | open | src/interactive/transcript.rs, src/turn_input.rs; not compared |
| tool rows: pictures from `read` and other tools | open | src/terminal_image.rs, src/image_render.rs, src/interactive/transcript.rs; `terminal.showImages`, `terminal.imageWidthCells` |
| failed requests in plain words with what to do | open | src/interactive/transcript.rs; an unreachable server is (`limits:unreachable_server_in_words`); refused key, unknown model, limits, no credit, model without tools not tested |
| compaction and branch summaries as one line until opened | open | src/interactive/transcript.rs |
| a continued session shows its earlier conversation | open | src/interactive.rs, src/interactive/transcript.rs; messages and answers (`chat:continue_rename_and_new`, `screens:markdown_dark`); saved tool, shell and summary entries not compared |
| cache miss notices | open | src/cache_stats.rs, src/interactive.rs; `showCacheMissNotices` |
| footer: folder, branch, tokens, cost, context, model and thinking level | open | src/footer.rs; drawn, without a comparison; cache hit rate and what is cut first in narrow windows not checked |
| footer: cost of the current model apart from the session, unknown prices, limits left of a subscription, TIMP | open | src/footer.rs, src/plan_usage.rs, src/timp_proxy.rs |
| footer: permission mode, planning, agent mode, coordinator, freehand, speed tier | open | src/footer.rs; only the permission mode (`limits:terminal_says_that_it_asks`) |
| footer: background commands and agents at work | open | src/footer.rs, src/background_shells.rs |
| footer: branch follows a checkout | open | src/footer.rs; here it is read once |
| title line above the message box | open | src/footer.rs, src/interactive.rs; the session's name, else the first message |
| message box wraps and moves by what is seen | done | `tui:editor_wraps_like_rust`, `tui:widths`, `tui:editing_keys` |
| bracketed paste: a long paste becomes a marker, sent whole | open | src/editor.rs; the marker is one unit (`tui:paste_collapses`); that the text is sent whole has no test; paste into a search field missing |
| prompt history, also from the continued session | open | src/editor.rs, src/interactive.rs; within one run (`tui:shell_commands_history_and_abort`); for a continued session no test |
| draft kept across dialogs, commands and failed sends | open | src/editor.rs, src/interactive.rs |
| external editor for the message | open | src/editor.rs; written for `$VISUAL` and `$EDITOR`, no test; setting `externalEditor` missing; Ctrl+C there must not end Typo |
| picture from the clipboard as an attachment | open | src/clipboard_image.rs, src/clipboard_native_linux.rs, src/clipboard_command.rs; X11, Wayland, WSL; a numbered marker |
| dropped picture file as an attachment with thumbnail | open | src/editor.rs, src/image_render.rs |
| copy to the clipboard: helpers on the desktop, OSC 52 over SSH | open | src/clipboard.rs, src/clipboard_command.rs; here only OSC 52 |
| double Esc on an empty prompt opens tree or fork | open | src/editor.rs, src/interactive.rs; `doubleEscapeAction` |
| `@path` that names no file holds the message once | open | src/interactive.rs |
| mistyped command: suggestion, second Enter sends it as text | open | src/interactive.rs, src/turn_input.rs; held once (`tui:commands`); no `Did you mean` |
| completion: names of commands | open | src/editor_completion.rs, src/fuzzy.rs; same rows for `/th` (`tui:command_list_like_rust`); other words for a command, templates, skills and extension commands missing; `autocompleteMaxVisible` |
| completion: files after `@` | open | src/editor_completion.rs, src/fuzzy.rs; also quoted names, folders, ignored files |
| completion: paths with Tab | open | src/editor_completion.rs |
| completion: models after `/model` | open | src/editor_completion.rs |
| completion: providers after `/login` and `/provider` | open | src/editor_completion.rs, src/interactive/auth.rs |
| completion: arguments of the other commands | open | src/editor_completion.rs; `/theme`, `/thinking`, `/permissions`, `/panel`, `/fast`, `/agent`, `/coordinator`, `/aside`, `/tasks`, `/peers`, `/jobs`, `/timp` |
| one box for all dialogs, with footer keys and what Esc does | open | src/modal.rs, docs/UX_RULES.md; at 60x18, 80x24, 100x30 and 120x36; only the approval question exists |
| search in lists: ignores hyphens, one wrong letter, words anywhere | open | src/fuzzy.rs, src/session_picker.rs |
| picker: sessions (`--resume`, `/resume`) | open | src/session_picker.rs, src/session_list.rs; search with words, quotes and patterns, sort, named only, all folders, rename, delete |
| picker: models, with provider tabs, prices, favourites and thinking level | open | src/session_picker.rs, src/interactive.rs, src/catalog/account_models.rs; the first choice becomes the default |
| picker: favourite models with order | open | src/interactive/scoped_models.rs, src/model_scope.rs |
| picker: thinking level, remembered for each model | open | src/interactive.rs, src/interactive/settings_thinking.rs |
| picker: session tree with folding, filters and labels | open | src/interactive/tree.rs; `treeFilterMode` |
| leaving a branch in the tree can summarize it | open | src/interactive/tree.rs, src/compaction.rs; own instructions, Esc stops it, setting `branchSummary` |
| picker: message to fork from | open | src/session_picker.rs, src/interactive.rs; the message returns to the box |
| picker: themes with live preview | open | src/interactive/settings/theme.rs |
| picker: settings with search and submenus, saved at once | open | src/interactive/settings.rs |
| picker: providers, sign-in methods and address of an own server | open | src/interactive/provider_setup.rs, src/interactive/provider_setup/setup.rs, src/interactive/provider_setup/endpoint.rs; finds the model list and format, checks the key before it saves |
| provider page: what is connected and what is left | open | src/interactive/provider_setup/overview.rs, src/balance.rs; replace, add and remove keys |
| several Claude or Codex accounts: add, rename, switch, remove | open | src/accounts.rs, src/account_records.rs, src/interactive/provider_setup/claude_accounts.rs, src/interactive/provider_setup/codex_accounts.rs |
| sign-in dialog: link, code, copy with Tab, pasted redirect | open | src/interactive/sign_in.rs, src/interactive/auth.rs |
| picker: MCP servers with error, reconnect, exposure and removal | open | src/interactive/panel/mcp.rs, src/interactive.rs, src/mcp/registry.rs |
| approval question: what runs, once, until exit or deny | done | `policy_turns:the_terminal_asks`, `policy_turns:allowed_in_the_terminal`, both programs; `policy:session_answers` |
| approval question: long command or edit read in pages before allowing | open | src/session_picker.rs, src/permissions.rs; pages are written, no test; must start on Deny while a line is out of sight |
| approval question: typing goes to the message box and never answers | open | src/session_picker.rs, src/terminal.rs; an early Enter is refused here, but typed text is dropped; no test |
| approval question: several at once, and those of agents | open | src/session_picker.rs, src/terminal.rs, src/subagent/ask.rs; several are answered in order here, no test |
| spending limit question in the terminal | open | src/agent/spend.rs, src/spend_limit.rs; continue for the same amount or stop; the stop without a terminal is `policy_turns:spending_limit` |
| panel: sections, tabs, keys, search and `N` for a new task | open | src/interactive/panel/mod.rs, src/interactive/panel/view.rs, src/interactive/panel/open.rs; also while a reply runs |
| panel: Now | open | src/interactive/panel/now.rs, src/interactive/panel/source.rs |
| panel: Agents, also `/tasks` | open | src/interactive/tasks.rs; output, message, stop, stop all, peers |
| panel: Changes with diffs, staging and commits | open | src/interactive/panel/changes.rs, src/interactive/panel/git.rs |
| panel: Schedule | open | src/interactive/panel/schedule.rs |
| panel: MCP | open | src/interactive/panel/mcp.rs |
| panel: Skills | open | src/interactive/panel/skills.rs |
| panel: Permissions | open | src/interactive/panel/permissions.rs |
| panel: Usage | open | src/interactive/panel/usage.rs |
| document panel: open, scroll, close and reopen beside the chat | open | src/doc_panel.rs; by `/doc` and by the agent, updated live with changed words marked |
| document panel: comments on a block, answered by a model | open | src/doc_panel.rs |
| todo list and goal shown while they run | open | src/tasks_loop.rs, src/interactive.rs; the list as text is `context:commands` |
| Esc stops the reply and puts waiting messages before the draft | done | `chat:stop_returns_the_queue`, the same session as the Rust version |
| next message tells the model that the last reply was stopped | done | `chat:stop_returns_the_queue` |
| next message tells the model that Typo was closed during the last reply | open | src/session.rs; after a crash or kill; nothing here says it |
| signal during a turn saves the stopped reply | done | `saving:signal_records_the_stopped_turn`, `saving:signal_records_a_shell_command`, in RPC mode; `turns:interrupt_in_print_mode` |
| retry countdown in the terminal, with reason and Esc | open | src/working_indicator.rs, src/interactive/transcript.rs; the retries are `context:retry`; how they look was not tested |
| requests of all Typo processes share a line for each provider | open | src/request_line.rs; spacing after a refusal, `maxRequests`, several keys, the wait shown |
| reply cut off by the output limit is named | open | src/lib.rs, src/interactive/transcript.rs, src/agent.rs; written, no test; its tool calls do not run |
| tool calls of a changed model are repaired for the new provider | open | src/tool_history.rs, src/session_message.rs; ids and calls without a result; written for the three APIs here, switching between them in a session not tested |
| model or level changed during a reply counts from the next request | open | src/interactive.rs, src/turn_input.rs |
| commands typed while a reply runs | open | src/turn_input.rs, src/interactive.rs; `/compact` waits (`chat:compact_waits_for_the_run`); `/session`, `/name`, `/panel`, `/todo` and shell commands not tested |
| calls of one reply run side by side, changes to one file in order | done | `turns:tools_run_in_parallel`, `tools:queue`, `tools:write_pipes_and_locks` |
| automatic compaction shown, stopped with Esc | open | src/working_indicator.rs, src/interactive.rs; the line is written, no test; the compaction is `context:overflow_and_threshold` |
| idle compaction saves a work log and says where | open | src/idle_compaction.rs, src/idle_handoff.rs; written, no test waits for it |
| prompt cache kept warm | open | src/cache_warmer.rs; `cacheWarming`; written, no test |
| context size that Ollama really loaded | open | src/ollama.rs, src/agent.rs; footer, compaction and a warning under 16,000 tokens |
| model answers without tools or images it cannot take | open | src/image.rs, src/anthropic.rs, src/provider.rs; a note stands for a picture the model does not accept; written, no test |
| pictures made smaller for the model or kept back | open | src/image.rs; at most 2000x2000, `images.autoResize`, `images.blockImages`, turned as the camera held it |
| tools that call tools: progress, nested results and summed usage | open | src/nested_calls.rs, src/codemode.rs |
| plan mode asks before the first change | open | src/interactive.rs, src/agent.rs, src/builtin_files.rs; `/plan`, `/plan off` |
| agent mode limits every tool call | open | src/agents_mode.rs, src/agent.rs; `tools` and `mode` of the file |
| built-in `typo` skill and guide files written to the agent folder | open | src/builtin_files.rs, src/guide.rs |
| shell commands stop at the time limit of the settings | done | `tools:bash_settings`, setting `shellToolTimeoutSeconds` |
| cut shell output names a file with all of it | done | `tui:long_shell_output_is_kept`, `tools:bash_output` |
| vault values are taken out of tool and shell output | done | `policy_turns:secrets_are_redacted`, `limits:vault_values_in_shell_output` |
| search programs `rg` and `fd` found or downloaded | open | src/tools_manager.rs; checked by SHA-256, offline skips it |
| subagents: one task, its row and card | open | src/subagent.rs, src/interactive/transcript.rs |
| subagents: a group of tasks side by side, with queue | open | src/subagent/group.rs, src/subagent/group_result.rs; `maxSubagents`, `maxSubagentsTotal` |
| subagents: in the background, continued with a message | open | src/subagent.rs; the end is told to the model and the user |
| subagents: depth limit and rights never wider than the parent's | open | src/subagent.rs, src/permissions.rs; `maxSubagentDepth`, rules, trust, money left |
| subagents: their questions reach the user, or the parent answers | open | src/subagent/ask.rs, src/subagent/answer.rs |
| subagents: live panel above the message box | open | src/interactive/tasks.rs, src/crew.rs; state, time, tokens, activity |
| subagents: failures named, stopped with the parent | open | src/subagent.rs; no process is left behind, also when Typo is killed |
| workflow `build`: plan, workers and review rounds | open | src/subagent/review.rs, src/subagent/workflow.rs, src/workflows.rs |
| Claude Code, Codex, OpenCode and ACP programs as agents | open | src/harness/mod.rs, src/harness/claude.rs, src/harness/codex.rs, src/harness/opencode.rs, src/harness/acp.rs, src/harness/process.rs; rights, trust and keys taken out of their environment |
| background commands: end reported at the prompt | open | src/background_shells.rs; how they start and stop is `agents:shell_life` and `agents:slash_commands` |
| background commands stopped and named when Typo ends | open | src/background_shells.rs, src/lib.rs; written, no test |
| scheduled prompts run while the terminal waits | open | src/tasks_loop.rs, src/interactive.rs; `context:loop_says_one_time` shows only the making of one |
| one Typo at a time works in a session | done | `saving:one_typo_works_in_a_session`, `saving:terminal_shows_that_another_typo_works` |
| a session file changed by another program is not overwritten | done | `saving:terminal_says_what_was_not_saved`, `saving:rpc_says_what_was_not_saved`, `saving:print_stops_when_nothing_can_be_saved` |
| damaged session files are read as far as they go | done | `session_store:read_damaged_session` |
| continued session restores model and thinking level, or says what it uses | done | `session_store:resume_restores_model`, `saving:resume_adds_only_what_is_missing`, `saving:terminal_names_the_model_it_could_not_restore` |
| session whose folder is gone asks where to go on | open | src/startup_session.rs, src/interactive.rs, src/lib.rs |
| file checkpoint before each message | open | src/freepi/checkpoints.rs; with and without git, only in trusted folders; `/undo` restores it |
| settings and credentials written under a lock, unknown keys kept | open | src/resources.rs, src/fsutil.rs; two programs at once, stale lock, broken file kept as `.bak`; only the vault, `mcp.json` and the permission mode are written here |
| hot reload of settings, skills, prompts, themes, keys and extensions | open | src/agent.rs, src/interactive.rs, src/resources.rs; `/reload` in a running session |
| hot reload of the program keeps session, agents and schedule | open | src/hot_reload.rs, src/interactive.rs; a new build is noticed; `TYPO_DEV_RELOAD` |
| reload asked for by the model: policy, question and limit | open | src/hot_reload.rs, src/agent.rs; `hotReloadPolicy`, `allowSelfBinaryExec`, `hotReloadMaxPerWindow` |
| update check in the background and what each way of installing does | open | src/auto_update.rs, src/packages/managed_update.rs, src/packages/self_update.rs; `autoUpdate` |
| sounds and bell when a reply ends or a question waits | open | src/sound.rs, src/events.rs; on Linux the terminal bell, off unless `sound` is set |
| media cards: pictures side by side, video frames, waveform, 3D model | open | src/media.rs, src/media/view.rs, src/image_render.rs, src/video_card.rs, src/waveform.rs, src/mesh.rs |
| pictures in Kitty and iTerm2 terminals, half blocks elsewhere | open | src/terminal_image.rs, src/image_render.rs; kept through redraws and scrolling, freed again |
| media cards: turn a model with the mouse, play sound, open the file | open | src/media/view.rs, src/audio_card.rs; refused over SSH |
| media files are checked before they are shown or sent | open | src/media_file.rs; inside the project, size, kind, links |
| Secret Shield: known secrets are masked in what is sent | open | src/freepi/shield.rs; formats, addresses with passwords, 2 MiB limit; a request it cannot check is not sent |
| Secret Shield: tool calls get the real value back | open | src/freepi/shield.rs, src/agent.rs; also across pieces of a stream and inside JSON arguments; masked again for hosted tools |
| Secret Shield: offered in the first session, badge in the footer | open | src/freepi/shield_prompt.rs, src/footer.rs |
| FreePi: switching privacy question between own and free models | open | src/interactive.rs, src/interactive/auth.rs, src/freepi/auth.rs; continue, start fresh or cancel; consent to the terms |
| FreePi: questions before saved or paid credits are used | open | src/freepi/spending.rs, src/freepi/credits.rs; a declined message returns to the box |
| FreePi: errors, outages and limits in plain words, offer of another model | open | src/freepi/errors.rs, src/interactive.rs |
| FreePi: pause after 40 turns or three compactions on its own, second try for a silent reply | open | src/freepi/recovery.rs |
| FreePi: header, streak, meter, notices and cards | open | src/freepi/header.rs, src/freepi/credits.rs, src/crew.rs, src/freepi/recap.rs |
| FreePi: banner above the message box | open | src/freepi/ads.rs; switched off in the Rust version (`ADS_ON`), the request says so |
| FreePi: guides by `/skill:<id>` with release pins | open | src/freepi/skill_lookup.rs, src/agent/hosted_skills.rs, src/freepi/skills.rs |
| FreePi: shared rooms and Telegram: what others may do | open | src/freepi/rooms.rs, src/freepi/room_policy.rs, src/freepi/relay.rs; prompts are read before they are sent, trust mark in the session |
| FreePi: private models only with a verified enclave | open | src/freepi/private.rs; no way back to a public request |
| extensions: found, trusted, loaded in a Node.js process | open | src/extensions.rs, src/extensions/host.cjs; load order, conflicts, 30 second limit, Node.js missing or too old, `process` ended with Typo |
| extensions: tools with progress and own drawing | open | src/extensions.rs, src/extensions/render-components.mjs, src/agent.rs; schemas checked before the call, exposure, `defaultActive` |
| extensions: commands and shortcuts | open | src/extensions.rs, src/interactive.rs; Esc stops one, also during a reply |
| extensions: events around tools can block or change a call | open | src/extensions.rs, src/agent.rs; `tool_call`, `tool_result`, `user_bash`; rules apply again after a change |
| extensions: events around prompts and requests | open | src/agent.rs, src/extensions.rs; `input`, `before_agent_start`, `context`, payload, headers, stream events |
| extensions: events of runs, sessions, compaction and tree can cancel or continue | open | src/agent.rs, src/extensions/boundary.rs |
| extensions: messages, entries, labels and session changes | open | src/agent.rs, src/extensions/session-manager.mjs |
| extensions: dialogs in the terminal | open | src/extensions/custom_ui.rs, src/session_picker.rs; notify, select, confirm, input, editor |
| extensions: status, widgets, header, footer, title and working line | open | src/extensions/custom_ui.rs, src/footer.rs, src/working_indicator.rs, src/editor.rs |
| extensions: own components, editor and key input | open | src/extensions/custom_ui.rs, src/extensions/custom-ui.mjs, src/editor.rs |
| extensions: own completion and Markdown changes | open | src/editor_completion.rs, src/extensions/render-components.mjs |
| extensions: providers, virtual models, sign-in and MCP servers | open | src/extensions/oauth.rs, src/extensions/builtin-oauth.mjs, src/extensions/model-stream.mjs, src/agent.rs |
| extensions: errors are reported and the session goes on | open | src/extensions.rs, src/events.rs; `extension_error` in RPC |
| packages: missing ones are installed at start, project ones only when trusted | open | src/package_startup.rs, src/packages.rs, src/package_resources.rs |
| MCP: servers start in the background and their tools arrive later | open | src/mcp/registry.rs, src/agent.rs; direct tools work (`mcp:session_direct_tools`); late, changed and failed servers in the terminal not tested |
| MCP: large results are cut and saved whole | open | src/mcp/result.rs; `MAX_MCP_OUTPUT_TOKENS`; not tested here |
| MCP: server processes and their children are ended | done | `mcp:stdio_processes_are_ended` |
| print mode without a prompt prints the last answer | open | src/lib.rs; `typo -c -p`; not tested here |
| several prompts in print mode run one after the other | open | src/lib.rs; written; compared only when the first request fails (`turns:flags_without_a_server`) |
| print and RPC mode refuse commands of the terminal by name | open | src/editor_completion.rs, src/rpc.rs; RPC does (`agent:rpc_terminal_command`), print mode too (`turns:flags_without_a_server`); a list of all names was not compared |
| a call that nobody can approve is refused with what to do | done | `policy_turns:nobody_to_ask`, `policy:session_answers` |
| RPC: a client that closes its end or stops reading does not hold Typo | open | src/rpc.rs, src/rpc/output.rs; exit code 1 and stopped commands, or the rest dropped after 3 seconds; not tested here |
| RPC: commands answered while a reply runs | open | src/rpc.rs; queues are done (`turns:rpc_queues_during_a_run`); the other commands during a reply not compared |
| RPC: approval questions of an agent as `permission_request` | open | src/rpc.rs, src/subagent/ask.rs |
| API keys never appear in a process list | done | `turns:key_is_not_in_the_process_list` |

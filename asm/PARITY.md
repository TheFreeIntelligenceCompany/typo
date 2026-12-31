# Parity ledger

What the Rust version has and what works in this build. DESIGN.md defines the states:
`done` names the test or command that showed it, `untested` what was missing, `blocked`
the reason. `scripts/parity.py` adds rows from the Rust sources and checks this file;
states are edited by hand. A flag is `done` when it does its work, not when it is parsed.
Tests are named as `make test` prints them.

191 done, 39 untested, 845 open, 7 blocked.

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

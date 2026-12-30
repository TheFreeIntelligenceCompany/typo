# Parity ledger

What the Rust version has and what works in this build. DESIGN.md defines the states:
`done` names the test or command that showed it, `untested` what was missing, `blocked`
the reason. `scripts/parity.py` adds rows from the Rust sources and checks this file;
states are edited by hand. A flag is `done` when it does its work, not when it is parsed.
Tests are named as `make test` prints them.

13 done, 0 untested, 1062 open, 7 blocked.

## Modes

| Name | State | Evidence or reason |
| --- | --- | --- |
| interactive terminal | open |  |
| print (`-p`) | open |  |
| `--mode text` | open |  |
| `--mode json` | open |  |
| `--mode rpc` | open |  |
| `--mode acp` | open |  |
| TUI mode `regular` | open |  |
| TUI mode `fullscreen` | open |  |

## Command line flags

| Name | State | Evidence or reason |
| --- | --- | --- |
| `--help` | done | `cli:help`, `cli:help_on_terminals`; flags of extensions are a row of their own |
| `-h` | done | `cli:help` |
| `--version` | done | `cli:version` |
| `-v` | done | `cli:version` |
| `--describe` | open | parsed as in the Rust version, without effect yet |
| `--continue` | open | parsed as in the Rust version, without effect yet |
| `-c` | open | parsed as in the Rust version, without effect yet |
| `--new` | open | parsed as in the Rust version, without effect yet |
| `--import` | open | parsed as in the Rust version, without effect yet |
| `--resume` | open | parsed as in the Rust version, without effect yet |
| `-r` | open | parsed as in the Rust version, without effect yet |
| `--no-session` | open | parsed as in the Rust version, without effect yet |
| `--no-tools` | open | parsed as in the Rust version, without effect yet |
| `-nt` | open | parsed as in the Rust version, without effect yet |
| `--no-builtin-tools` | open | parsed as in the Rust version, without effect yet |
| `-nbt` | open | parsed as in the Rust version, without effect yet |
| `--no-extensions` | open | parsed as in the Rust version, without effect yet |
| `-ne` | open | parsed as in the Rust version, without effect yet |
| `--no-skills` | open | parsed as in the Rust version, without effect yet |
| `-ns` | open | parsed as in the Rust version, without effect yet |
| `--no-prompt-templates` | open | parsed as in the Rust version, without effect yet |
| `-np` | open | parsed as in the Rust version, without effect yet |
| `--no-themes` | open | parsed as in the Rust version, without effect yet |
| `--no-context-files` | open | parsed as in the Rust version, without effect yet |
| `-nc` | open | parsed as in the Rust version, without effect yet |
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
| `--spend-limit` | open | parsed as in the Rust version, without effect yet |
| `--permission-mode` | open | parsed as in the Rust version, without effect yet |
| `--reload-handoff` | open | parsed as in the Rust version, without effect yet |
| `--verbose` | open | parsed as in the Rust version, without effect yet |
| `--offline` | open | parsed as in the Rust version, without effect yet |
| `--timp` | open | parsed as in the Rust version, without effect yet |
| `--provider` | open | parsed as in the Rust version, without effect yet |
| `--model` | open | parsed as in the Rust version, without effect yet |
| `--api-key` | open | parsed as in the Rust version, without effect yet |
| `--system-prompt` | open | parsed as in the Rust version, without effect yet |
| `--session` | open | parsed as in the Rust version, without effect yet |
| `--session-id` | open | parsed as in the Rust version, without effect yet |
| `--fork` | open | parsed as in the Rust version, without effect yet |
| `--session-dir` | open | parsed as in the Rust version, without effect yet |
| `--export` | open | parsed as in the Rust version, without effect yet |
| `--append-system-prompt` | open | parsed as in the Rust version, without effect yet |
| `--extension` | open | parsed as in the Rust version, without effect yet |
| `-e` | open | parsed as in the Rust version, without effect yet |
| `--skill` | open | parsed as in the Rust version, without effect yet |
| `--prompt-template` | open | parsed as in the Rust version, without effect yet |
| `--theme` | open | parsed as in the Rust version, without effect yet |
| `--models` | open | parsed as in the Rust version, without effect yet |
| `--tools` | open | parsed as in the Rust version, without effect yet |
| `-t` | open | parsed as in the Rust version, without effect yet |
| `--exclude-tools` | open | parsed as in the Rust version, without effect yet |
| `-xt` | open | parsed as in the Rust version, without effect yet |
| `--approve` | open | parsed as in the Rust version, without effect yet |
| `-a` | open | parsed as in the Rust version, without effect yet |
| `--no-approve` | open | parsed as in the Rust version, without effect yet |
| `-na` | open | parsed as in the Rust version, without effect yet |
| `--name` | open | parsed as in the Rust version, without effect yet |
| `-n` | open | parsed as in the Rust version, without effect yet |
| `--print` | open | parsed as in the Rust version, without effect yet |
| `-p` | open | parsed as in the Rust version, without effect yet |
| `--list-models` | open | parsed as in the Rust version, without effect yet |
| `--device-login` | open | parsed as in the Rust version, without effect yet |
| `--redeem` | open | parsed as in the Rust version, without effect yet |
| `--ref` | open | parsed as in the Rust version, without effect yet |
| `--src` | open | parsed as in the Rust version, without effect yet |
| `--thinking` | open | parsed as in the Rust version, without effect yet |
| `--mode` | open | parsed as in the Rust version, without effect yet |
| `--tui-mode` | open | parsed as in the Rust version, without effect yet |
| `--use-theme` | open | parsed as in the Rust version, without effect yet |

## Command line behaviour

| Name | State | Evidence or reason |
| --- | --- | --- |
| argument errors: every message, stream and exit code | done | `cli:argument_errors` compares 73 command lines with the Rust version |
| `@file` arguments | open | parsed; only refused in RPC mode so far |
| arguments behind `--` | open | parsed; nothing uses them yet |
| piped stdin as part of the prompt | open |  |
| a misplaced subcommand is reported | done | `cli:argument_errors` |
| arguments that are not UTF-8 are refused | done | `cli:invalid_utf8_argument` |
| session flags that conflict are refused | done | `cli:argument_errors` |
| unknown `--flags` go to extensions, or are refused | open | collected; nothing checks them yet |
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
| `typo mcp` | open |  |
| `typo preview` | open |  |
| `typo config` | open |  |
| `typo timp` | open |  |
| `typo secret` | open |  |
| `typo trigger` | open |  |
| `typo cron` | open |  |
| `typo dream` | open |  |
| `typo journal` | open |  |
| `typo guide` | done | `cli:guide`, every topic |
| `typo harnesses` | open |  |
| `typo panel` | open |  |
| `typo classify` | open |  |
| `typo acp` | open |  |
| `typo workflow` | open |  |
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
| `typo mcp list` | open |  |
| `typo mcp add` | open |  |
| `typo mcp remove` | open |  |
| `typo mcp login` | open |  |
| `typo mcp logout` | open |  |
| `typo mcp serve` | open |  |
| `typo mcp bus-bridge` | open |  |
| `typo secret set` | open |  |
| `typo secret list` | open |  |
| `typo secret rm` | open |  |
| `typo secret get` | open |  |
| `typo secret run` | open |  |
| `typo secret path` | open |  |
| `typo extension new` | open |  |
| `typo extension list` | open |  |
| `typo extension check` | open |  |
| `typo auth check` | open |  |
| `typo auth print-api-key` | open |  |
| `typo auth print-bearer-token` | open |  |
| `typo workflow list` | open |  |
| `typo workflow show` | open |  |
| `typo workflow runs` | open |  |
| `typo workflow status` | open |  |
| `typo workflow delete` | open |  |
| `typo harnesses list` | open |  |
| `typo harnesses check` | open |  |

## Slash commands

| Name | State | Evidence or reason |
| --- | --- | --- |
| `/settings` | open |  |
| `/provider` | open |  |
| `/card` | open |  |
| `/theme` | open |  |
| `/help` | open |  |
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
| `/model` | open |  |
| `/tree` | open |  |
| `/thinking` | open |  |
| `/favourites` | open |  |
| `/favorites` | open |  |
| `/scoped-models` | open |  |
| `/export` | open |  |
| `/import` | open |  |
| `/share` | open |  |
| `/bug` | open |  |
| `/copy` | open |  |
| `/name` | open |  |
| `/session` | open |  |
| `/status` | open |  |
| `/wallet` | open |  |
| `/timp` | open |  |
| `/proof` | open |  |
| `/keeper` | open |  |
| `/copy-code` | open |  |
| `/rename` | open |  |
| `/tools` | open |  |
| `/todos` | open |  |
| `/panel` | open |  |
| `/tasks` | open |  |
| `/subagents` | open |  |
| `/workflow` | open |  |
| `/wf` | open |  |
| `/codemode` | open |  |
| `/shells` | open |  |
| `/todo` | open |  |
| `/goal` | open |  |
| `/loop` | open |  |
| `/permissions` | open |  |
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
| `/hotkeys` | open |  |
| `/fork` | open |  |
| `/clone` | open |  |
| `/trust` | open |  |
| `/login` | open |  |
| `/logout` | open |  |
| `/new` | open |  |
| `/clear` | open |  |
| `/compact` | open |  |
| `/resume` | open |  |
| `/reload` | open |  |
| `/hooks` | open |  |
| `/reload-app` | open |  |
| `/exit` | open |  |
| `/context` | open |  |
| `/skills` | open |  |
| `/extensions` | open |  |
| `/cost` | open |  |
| `/price` | open |  |
| `/shortcuts` | open |  |
| `/keys` | open |  |
| `/quit` | open |  |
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
| `/mcp` | open |  |
| `/llama` | open |  |
| commands of extensions, prompt templates and skills | open |  |

## Tools

| Name | State | Evidence or reason |
| --- | --- | --- |
| `ls` | open |  |
| `find` | open |  |
| `grep` | open |  |
| `read` | open |  |
| `write` | open |  |
| `edit` | open |  |
| `bash` | open |  |
| `powershell` | blocked | Windows-only: ../src/shell.rs refuses it elsewhere |
| `scheduled_job` | open |  |
| `background_shell` | open |  |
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
| `tool_search` | open |  |
| `capture_screenshot` | open |  |
| `search_skills` | open |  |
| `subagent` | open |  |
| `send_message` | open |  |
| `list_peers` | open |  |
| `wait_subagent` | open |  |
| `git_inspect` | open |  |
| `submit_review` | open |  |
| `todo` | open |  |
| `cron_create` | open |  |
| `cron_list` | open |  |
| `cron_update` | open |  |
| `cron_delete` | open |  |
| `workflow` | open |  |
| `poll_messages` | open |  |
| `wait_for_message` | open |  |
| `typo_prompt` | open |  |
| `typo_classify` | open |  |
| `typo_todo` | open |  |
| `typo_sessions` | open |  |
| `typo_models` | open |  |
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
| `mcp__<server>__<tool>` | open |  |
| tools of extensions | open |  |

## RPC commands

| Name | State | Evidence or reason |
| --- | --- | --- |
| `prompt` | open |  |
| `steer` | open |  |
| `follow_up` | open |  |
| `abort` | open |  |
| `abort_subagent` | open |  |
| `list_subagents` | open |  |
| `list_peers` | open |  |
| `send_bus_message` | open |  |
| `poll_bus_inbox` | open |  |
| `get_state` | open |  |
| `get_messages` | open |  |
| `get_last_assistant_text` | open |  |
| `get_session_stats` | open |  |
| `get_available_models` | open |  |
| `set_model` | open |  |
| `set_thinking_level` | open |  |
| `compact` | open |  |
| `new_session` | open |  |
| `switch_session` | open |  |
| `fork` | open |  |
| `clone` | open |  |
| `export_html` | open |  |
| `bash` | open |  |
| `abort_bash` | open |  |
| `get_entries` | open |  |
| `get_tree` | open |  |
| `get_commands` | open |  |
| `get_fork_messages` | open |  |
| `get_available_thinking_levels` | open |  |
| `cycle_thinking_level` | open |  |
| `cycle_model` | open |  |
| `set_session_name` | open |  |
| `set_steering_mode` | open |  |
| `set_follow_up_mode` | open |  |
| `clear_queue` | open |  |
| `set_auto_compaction` | open |  |
| `set_auto_retry` | open |  |
| `abort_retry` | open |  |
| `extension_ui_response` | open |  |

## Events (JSON and RPC output)

| Name | State | Evidence or reason |
| --- | --- | --- |
| `response` | open |  |
| `agent_start` | open |  |
| `turn_start` | open |  |
| `message_start` | open |  |
| `message_update` | open |  |
| `message_end` | open |  |
| `tool_execution_start` | open |  |
| `tool_execution_update` | open |  |
| `tool_execution_end` | open |  |
| `subagent_update` | open |  |
| `agent_message` | open |  |
| `turn_end` | open |  |
| `agent_end` | open |  |
| `agent_settled` | open |  |
| `compaction_start` | open |  |
| `compaction_end` | open |  |

## Provider APIs

| Name | State | Evidence or reason |
| --- | --- | --- |
| `openai-completions` | open |  |
| `openai-responses` | open |  |
| `anthropic-messages` | open |  |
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
| `ant-ling` | open |  |
| `anthropic` | open |  |
| `azure-openai-responses` | open |  |
| `baseten` | open |  |
| `boundless` | open |  |
| `cerebras` | open |  |
| `cloudflare-ai-gateway` | open |  |
| `cloudflare-workers-ai` | open |  |
| `deepseek` | open |  |
| `fireworks` | open |  |
| `free-pi` | open |  |
| `free-pi-defense` | open |  |
| `google` | open |  |
| `google-vertex` | open |  |
| `github-copilot` | open |  |
| `radius` | open |  |
| `typesafe` | open |  |
| `groq` | open |  |
| `huggingface` | open |  |
| `kimi-coding` | open |  |
| `meta` | open |  |
| `minimax` | open |  |
| `minimax-cn` | open |  |
| `mistral` | open |  |
| `moonshotai` | open |  |
| `moonshotai-cn` | open |  |
| `nvidia` | open |  |
| `openai` | open |  |
| `opencode` | open |  |
| `opencode-go` | open |  |
| `openrouter` | open |  |
| `qwen-token-plan` | open |  |
| `qwen-token-plan-cn` | open |  |
| `qwen-token-plan-individual` | open |  |
| `together` | open |  |
| `timp` | open |  |
| `vercel-ai-gateway` | open |  |
| `xai` | open |  |
| `xiaomi` | open |  |
| `xiaomi-token-plan-ams` | open |  |
| `xiaomi-token-plan-cn` | open |  |
| `xiaomi-token-plan-sgp` | open |  |
| `zai` | open |  |
| `zai-coding-cn` | open |  |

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
| `settings.json` (global and project settings) | open |  |
| `auth.json` (keys and tokens) | open | only created empty by `--help` (`cli:help`) |
| `models.json` (custom providers and models) | open |  |
| `trust.json` (trusted folders) | open |  |
| `permissions.json` (tool permissions) | open |  |
| `keybindings.json` (keys) | open |  |
| `mcp.json` (MCP servers) | open |  |
| `harnesses.json` (external harnesses) | open |  |
| `coordinators.json` (coordinator profiles) | open |  |
| `secrets.json` (`typo secret` store) | open |  |
| `accounts.json` (several accounts) | open |  |
| `freepi.json` (FreePi state) | open |  |
| `package.json` (package manifests) | open |  |
| session `.jsonl`, version 3 (Pi) | open |  |
| older session versions, migrated | open |  |
| sessions in the agent folder, migrated | open |  |
| `oauth.json` and `settings.json` keys, migrated | open |  |
| `AGENTS.md`, `CLAUDE.md` and other context files | open |  |
| `SKILL.md` | open |  |
| prompt templates | open |  |
| agent modes (Markdown with frontmatter) | open |  |
| themes (JSON) | open |  |
| models.dev and bundled model catalog | open |  |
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
| `TYPO_HOOK_EVENT` | open |  |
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
| `tui.editor.historyPrevious` | open |  |
| `tui.editor.historyNext` | open |  |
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
| `app.interrupt` | open |  |
| `app.clear` | open |  |
| `app.exit` | open |  |
| `app.editor.external` | open |  |
| `tui.editor.undo` | open |  |
| `tui.editor.deleteToLineEnd` | open |  |
| `tui.editor.deleteToLineStart` | open |  |
| `tui.editor.deleteWordBackward` | open |  |
| `tui.editor.deleteWordForward` | open |  |
| `tui.editor.deleteCharBackward` | open |  |
| `tui.editor.deleteCharForward` | open |  |
| `tui.editor.yank` | open |  |
| `tui.editor.yankPop` | open |  |
| `tui.editor.cursorLineStart` | open |  |
| `tui.editor.cursorLineEnd` | open |  |
| `tui.editor.cursorWordLeft` | open |  |
| `tui.editor.cursorWordRight` | open |  |
| `tui.input.newLine` | open |  |
| `tui.input.submit` | open |  |
| `tui.input.tab` | open |  |
| `tui.editor.cursorUp` | open |  |
| `tui.editor.cursorDown` | open |  |
| `tui.editor.cursorRight` | open |  |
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
| `app.tools.expand` | open |  |
| `app.thinking.toggle` | open |  |
| `app.session.toggleNamedFilter` | open |  |
| `app.session.togglePath` | open |  |
| `app.session.toggleSort` | open |  |
| `app.suspend` | open |  |
| `app.message.followUp` | open |  |
| `app.message.dequeue` | open |  |
| `tui.input.copy` | open |  |
| `tui.altScreen.pageUp` | open |  |
| `tui.altScreen.pageDown` | open |  |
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
| `baseDelayMs` | open |  |
| `blockImages` | open |  |
| `bytesPerToolToken` | open |  |
| `callbackPort` | open |  |
| `callbackUrl` | open |  |
| `clientId` | open |  |
| `clientName` | open |  |
| `clientSecret` | open |  |
| `colorBlindFriendly` | open |  |
| `compaction` | open |  |
| `contextBudget` | open |  |
| `defaultClassifierModel` | open |  |
| `defaultModel` | open |  |
| `defaultProvider` | open |  |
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
| `hooks` | open |  |
| `httpIdleTimeoutMs` | open |  |
| `httpProxy` | open |  |
| `idleCompaction` | open |  |
| `images` | open |  |
| `journal` | open |  |
| `keepRecentTokens` | open |  |
| `lastChangelogVersion` | open |  |
| `maxAgentDelayMs` | open |  |
| `maxRequests` | open |  |
| `maxRetries` | open |  |
| `maxSubagents` | open |  |
| `maxSubagentsTotal` | open |  |
| `modelOverrides` | open |  |
| `modelThinkingLevels` | open |  |
| `npmCommand` | open |  |
| `outputPad` | open |  |
| `packages` | open |  |
| `permissionClassifierThreshold` | open |  |
| `permissionMode` | open |  |
| `reserveTokens` | open |  |
| `retry` | open |  |
| `scope` | open |  |
| `serviceTier` | open |  |
| `sessionSpendLimit` | open |  |
| `shellCommandPrefix` | open |  |
| `shellPath` | open |  |
| `showResponseStats` | open |  |
| `skills` | open |  |
| `skipPrompt` | open |  |
| `sound` | open |  |
| `statusLine` | open |  |
| `steeringMode` | open |  |
| `taskRetention` | open |  |
| `telemetry` | open |  |
| `theme` | open |  |
| `thinkingBudgets` | open |  |
| `transport` | open |  |
| `tuiMode` | open |  |
| `websockets` | open |  |

## Exit codes

| Name | State | Evidence or reason |
| --- | --- | --- |
| 0: Success | done | `cli:version` |
| 1: Error or aborted request | open | errors do (`cli:argument_errors`); there are no requests yet |
| 3: Spending limit reached (-p and --mode json) | open |  |
| 129: Terminated by SIGHUP | open |  |
| 130: Terminated by SIGINT | open |  |
| 143: Terminated by SIGTERM | open |  |

## Other platforms

| Name | State | Evidence or reason |
| --- | --- | --- |
| Windows console input and output | blocked | Windows-only |
| Windows clipboard and sound | blocked | Windows-only |
| macOS sound (`afplay`) | blocked | macOS-only |
| macOS clipboard (`pbcopy`, `osascript`) | blocked | macOS-only |
| macOS screenshots (`screencapture`) | blocked | macOS-only |
| macOS scheduled jobs (`launchd`) | blocked | macOS-only |

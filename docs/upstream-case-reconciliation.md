# Upstream case reconciliation — Pi 1.0.0 (B20)

The extractor indexes literal test titles. Parameterized and generated cases need a separate review. REVIEWED identifies cases with an approved parity receipt or assertion mapping, split in the summary between Native Rust verified (exercising Rust production code directly or via binary/IPC differential) and Extension-host/Vendored JS only (exercising Node extension-host or vendored Pi JS modules without a Rust feature path). A matching Rust name, a file-level differential, or a TypeScript exclusion is a review lead. The pending list includes every extracted case without a reviewed mapping here. Other parity documents may already contain evidence.

- Upstream tree: `/tmp/pi-v100-tag-current` (`packages/*/test`)
- Inventory: `docs/upstream-compatibility-inventory.md`
- Rust tests indexed: 1491 normalized keys

## packages/coding-agent/test (309 files)

| Upstream file | Cases | File verdict | Reviewed / Rust name / differential lead / TS-only lead / no lead |
| --- | ---: | --- | --- |
| `agent-session-auto-compaction-queue.test.ts` | 6 | RUST | 6/0/0/0/0 |

Cases in `packages/coding-agent/test/agent-session-auto-compaction-queue.test.ts`:

- L59 `should resume after threshold compaction when only agent-level queued messages exist` → **REVIEWED** tests/reference/agent-session-auto-compaction-queue.py::threshold_resume + tests/rpc.rs::upstream_auto_compaction_queue::runs_custom_followup_sent_by_session_compact_after_threshold
- L135 `should not compact repeatedly after overflow recovery already attempted` → **REVIEWED** tests/reference/agent-session-auto-compaction-queue.py::overflow_guard + tests/rpc.rs::upstream_auto_compaction_queue::compacts_only_once_after_overflow_recovery_already_attempted
- L190 `should ignore stale pre-compaction assistant usage on pre-prompt compaction checks` → **REVIEWED** tests/reference/agent-session-auto-compaction-queue.py::stale_pre_prompt + tests/rpc.rs::upstream_auto_compaction_queue::ignores_stale_pre_compaction_assistant_usage_on_pre_prompt_checks
- L247 `should trigger threshold compaction for error messages using last successful usage` → **REVIEWED** tests/reference/agent-session-auto-compaction-queue.py::error_last_usage + tests/rpc.rs::upstream_auto_compaction_queue::triggers_threshold_compaction_for_error_messages_using_last_successful_usage
- L320 `should not trigger threshold compaction for error messages when no prior usage exists` → **REVIEWED** tests/reference/agent-session-auto-compaction-queue.py::error_no_usage + tests/rpc.rs::upstream_auto_compaction_queue::does_not_trigger_threshold_compaction_for_error_messages_without_prior_usage
- L368 `should not trigger threshold compaction for error messages when only kept pre-compaction usage exists` → **REVIEWED** tests/reference/agent-session-auto-compaction-queue.py::error_kept_stale + tests/rpc.rs::upstream_auto_compaction_queue::does_not_trigger_threshold_compaction_for_errors_when_only_kept_pre_compaction_usage_exists

| `agent-session-branching.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/agent-session-branching.test.ts`:

- L90 `should allow forking from single message` → **UNVERIFIED** —
- L110 `should support in-memory forking in --no-session mode` → **UNVERIFIED** —
- L131 `should fork from middle of conversation` → **UNVERIFIED** —

| `agent-session-compaction.test.ts` | 5 | RUST | 0/0/5/0/0 |

Cases in `packages/coding-agent/test/agent-session-compaction.test.ts`:

- L84 `should trigger manual compaction via compact()` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L110 `should maintain valid session state after compaction` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L135 `should persist compaction to session file` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L163 `should work with --no-session mode (in-memory only)` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L185 `should emit compaction events during manual compaction` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `agent-session-concurrent.test.ts` | 7 | RUST | 0/0/0/0/7 |

Cases in `packages/coding-agent/test/agent-session-concurrent.test.ts`:

- L134 `should throw when prompt() called while streaming` → **UNVERIFIED** —
- L156 `should allow steer() while streaming` → **UNVERIFIED** —
- L172 `should allow followUp() while streaming` → **UNVERIFIED** —
- L188 `should queue extension-origin steering messages while streaming` → **UNVERIFIED** —
- L298 `should allow prompt() after previous completes` → **UNVERIFIED** —
- L343 `should wait for queued agent events before emitting tool_call` → **UNVERIFIED** —
- L491 `should persist message_end events in order with slow extension handlers` → **UNVERIFIED** —

| `agent-session-dynamic-provider.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/agent-session-dynamic-provider.test.ts`:

- L95 `applies top-level registerProvider overrides to the active model` → **UNVERIFIED** —
- L108 `applies session_start registerProvider overrides to the active model` → **UNVERIFIED** —
- L125 `registers native pi-ai providers during extension loading` → **UNVERIFIED** —
- L138 `applies command-time registerProvider overrides without reload` → **UNVERIFIED** —
- L159 `registers native pi-ai providers at command time` → **UNVERIFIED** —

| `agent-session-dynamic-tools.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/agent-session-dynamic-tools.test.ts`:

- L29 `exposes session state before custom bash spawn hooks and supports opting out` → **UNVERIFIED** —
- L99 `refreshes tool registry when tools are registered after initialization` → **UNVERIFIED** —
- L168 `returns source metadata for SDK custom tools` → **UNVERIFIED** —
- L211 `keeps custom tools active but omits them from available tools when promptSnippet is not provided` → **UNVERIFIED** —

| `agent-session-retry.test.ts` | 6 | RUST | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/agent-session-retry.test.ts`:

- L138 `retries after a transient error and succeeds` → **UNVERIFIED** —
- L153 `exhausts max retries and emits failure` → **UNVERIFIED** —
- L170 `caps agent retry delay` → **UNVERIFIED** —
- L183 `prompt waits for retry completion even when assistant message_end handling is delayed` → **UNVERIFIED** —
- L192 `retries provider network_error failures` → **UNVERIFIED** —
- L250 `prompt waits for full agent loop when retry produces tool calls` → **UNVERIFIED** —

| `agent-session-runtime-events.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/agent-session-runtime-events.test.ts`:

- L115 `emits session_before_switch and session_start for new and resume flows` → **UNVERIFIED** —
- L159 `honors session_before_switch cancellation` → **UNVERIFIED** —
- L183 `runs beforeSessionInvalidate after session_shutdown and before rebindSession` → **UNVERIFIED** —
- L209 `emits session_before_fork and session_start and honors cancellation` → **UNVERIFIED** —

| `agent-session-stats.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/agent-session-stats.test.ts`:

- L101 `exposes the current context usage alongside token totals` → **UNVERIFIED** —
- L119 `reports unknown current context usage immediately after compaction` → **UNVERIFIED** —
- L142 `uses post-compaction usage for current context instead of stale kept usage` → **UNVERIFIED** —
- L166 `includes branch summary usage in session totals` → **UNVERIFIED** —
- L188 `includes compaction usage in session totals` → **UNVERIFIED** —
- L211 `includes cache-warming usage exactly once without adding messages` → **UNVERIFIED** —
- L244 `includes tool result usage in session totals` → **UNVERIFIED** —
- L268 `groups tool and summary usage separately from model-attributed usage` → **UNVERIFIED** —
- L293 `ignores zero-usage messages when checking for post-compaction context usage` → **UNVERIFIED** —

| `agent-session-tree-navigation.test.ts` | 10 | RUST | 8/0/0/0/2 |

Cases in `packages/coding-agent/test/agent-session-tree-navigation.test.ts`:

- L29 `should navigate to user message and put text in editor` → **UNVERIFIED** —
- L56 `should navigate to non-user message without editor text` → **REVIEWED** tests/reference/branch-summaries.py::nav_to_assistant (ctx.navigateTree over RPC plus /tree editor-text probe)
- L78 `should create branch summary when navigating with summarize=true` → **UNVERIFIED** —
- L108 `should attach summary to correct parent when navigating to nested user message` → **REVIEWED** tests/reference/branch-summaries.py::nav_summary_nested_user
- L147 `should attach summary to selected node when navigating to assistant message` → **REVIEWED** tests/reference/branch-summaries.py::nav_summary_assistant
- L175 `should handle abort during summarization` → **REVIEWED** tests/reference/branch-summaries.py::nav_abort -> rpc_during_summary(abort=True)
- L214 `should not create summary when navigating without summarize option` → **REVIEWED** tests/reference/branch-summaries.py::nav_without_summary
- L238 `should handle navigation to same position (no-op)` → **REVIEWED** tests/reference/branch-summaries.py::nav_noop
- L257 `should support custom summarization instructions` → **REVIEWED** tests/reference/branch-summaries.py::nav_custom_instructions with branch-summaries.py::summary_text
- L292 `should navigate between branches correctly` → **REVIEWED** tests/reference/branch-summaries.py::nav_between_branches

| `ansi-utils.test.ts` | 5 | UNRESOLVED | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/ansi-utils.test.ts`:

- L77 `matches chalk strip-ansi for generated compatibility inputs` → **UNVERIFIED** —
- L83 `throws the same TypeError as chalk strip-ansi for non-string values` → **UNVERIFIED** —
- L93 `strips RIS without leaking the final byte` → **UNVERIFIED** —
- L97 `strips single-byte ESC sequences without leaking final bytes` → **UNVERIFIED** —
- L106 `strips common ANSI sequences used in tool output` → **UNVERIFIED** —

| `args.test.ts` | 80 | RUST | 80/0/0/0/0 |

Cases in `packages/coding-agent/test/args.test.ts`:

- L6 `parses --version flag` → **REVIEWED** tests/arguments.rs::parses_version_flag_1
- L11 `parses -v shorthand` → **REVIEWED** tests/arguments.rs::parses_v_shorthand_2
- L16 `--version takes precedence over other args` → **REVIEWED** tests/arguments.rs::_version_takes_precedence_over_other_args_3
- L25 `parses --help flag` → **REVIEWED** tests/arguments.rs::parses_help_flag_4
- L30 `parses -h shorthand` → **REVIEWED** tests/arguments.rs::parses_h_shorthand_5
- L37 `parses --print flag` → **REVIEWED** tests/arguments.rs::parses_print_flag_6
- L42 `parses -p shorthand` → **REVIEWED** tests/arguments.rs::parses_p_shorthand_7
- L47 `parses prompt after -p even when it starts with YAML frontmatter` → **REVIEWED** tests/arguments.rs::parses_prompt_after_p_even_when_it_starts_with_yaml_frontmatter_8
- L55 `does not consume options after -p as prompts` → **REVIEWED** tests/arguments.rs::does_not_consume_options_after_p_as_prompts_9
- L64 `parses --continue flag` → **REVIEWED** tests/arguments.rs::parses_continue_flag_10
- L69 `parses -c shorthand` → **REVIEWED** tests/arguments.rs::parses_c_shorthand_11
- L76 `parses --resume flag` → **REVIEWED** tests/arguments.rs::parses_resume_flag_12
- L81 `parses -r shorthand` → **REVIEWED** tests/arguments.rs::parses_r_shorthand_13
- L88 `parses --provider` → **REVIEWED** tests/arguments.rs::parses_provider_14
- L93 `parses --model` → **REVIEWED** tests/arguments.rs::parses_model_15
- L98 `parses --api-key` → **REVIEWED** tests/arguments.rs::parses_api_key_16
- L103 `parses --system-prompt` → **REVIEWED** tests/arguments.rs::parses_system_prompt_17
- L108 `parses --append-system-prompt` → **REVIEWED** tests/arguments.rs::parses_append_system_prompt_18
- L113 `parses multiple --append-system-prompt flags` → **REVIEWED** tests/arguments.rs::parses_multiple_append_system_prompt_flags_19
- L118 `parses --session` → **REVIEWED** tests/arguments.rs::parses_session_20
- L123 `parses --session-id` → **REVIEWED** tests/arguments.rs::parses_session_id_21
- L128 `parses --fork` → **REVIEWED** tests/arguments.rs::parses_fork_22
- L134 `parses --export` → **REVIEWED** tests/arguments.rs::parses_export_23
- L139 `parses --thinking` → **REVIEWED** tests/arguments.rs::parses_thinking_24
- L144 `parses --models as comma-separated list` → **REVIEWED** tests/arguments.rs::parses_models_as_comma_separated_list_25
- L169 `reports a missing --mode value` → **REVIEWED** tests/arguments.rs::reports_a_missing_mode_value_31
- L176 `does not consume another option as a --mode value` → **REVIEWED** tests/arguments.rs::does_not_consume_another_option_as_a_mode_value_32
- L184 `reports an invalid --mode value after a valid one` → **REVIEWED** tests/arguments.rs::reports_an_invalid_mode_value_after_a_valid_one_33
- L193 `parses --name flag with value` → **REVIEWED** tests/arguments.rs::parses_name_flag_with_value_34
- L198 `parses -n shorthand` → **REVIEWED** tests/arguments.rs::parses_n_shorthand_35
- L203 `preserves empty values for main validation` → **REVIEWED** tests/arguments.rs::preserves_empty_values_for_main_validation_36
- L208 `normalizes display names and rejects whitespace-only values` → **REVIEWED** tests/arguments.rs::normalizes_display_names_and_rejects_whitespace_only_values_37
- L213 `reports missing value` → **REVIEWED** tests/arguments.rs::reports_missing_value_38
- L218 `works alongside other flags` → **REVIEWED** tests/arguments.rs::works_alongside_other_flags_39
- L228 `parses --no-session flag` → **REVIEWED** tests/arguments.rs::parses_no_session_flag_40
- L233 `preserves custom session IDs for non-persisting commands` → **REVIEWED** tests/arguments.rs::preserves_custom_session_ids_for_non_persisting_commands_41
- L250 `parses single --extension` → **REVIEWED** tests/arguments.rs::parses_single_extension_42
- L255 `parses -e shorthand` → **REVIEWED** tests/arguments.rs::parses_e_shorthand_43
- L260 `parses multiple --extension flags` → **REVIEWED** tests/arguments.rs::parses_multiple_extension_flags_44
- L267 `parses --no-extensions flag` → **REVIEWED** tests/arguments.rs::parses_no_extensions_flag_45
- L272 `parses --no-extensions with explicit -e flags` → **REVIEWED** tests/arguments.rs::parses_no_extensions_with_explicit_e_flags_46
- L280 `parses single --skill` → **REVIEWED** tests/arguments.rs::parses_single_skill_47
- L285 `parses multiple --skill flags` → **REVIEWED** tests/arguments.rs::parses_multiple_skill_flags_48
- L292 `parses single --prompt-template` → **REVIEWED** tests/arguments.rs::parses_single_prompt_template_49
- L297 `parses multiple --prompt-template flags` → **REVIEWED** tests/arguments.rs::parses_multiple_prompt_template_flags_50
- L304 `parses single --theme` → **REVIEWED** tests/arguments.rs::parses_single_theme_51
- L309 `parses multiple --theme flags` → **REVIEWED** tests/arguments.rs::parses_multiple_theme_flags_52
- L316 `parses --use-theme` → **REVIEWED** tests/arguments.rs::parses_use_theme_53
- L321 `reports when the theme name value is missing` → **REVIEWED** tests/arguments.rs::reports_when_the_theme_name_value_is_missing_54
- L330 `parses --no-skills flag` → **REVIEWED** tests/arguments.rs::parses_no_skills_flag_55
- L337 `parses --no-prompt-templates flag` → **REVIEWED** tests/arguments.rs::parses_no_prompt_templates_flag_56
- L344 `parses --no-themes flag` → **REVIEWED** tests/arguments.rs::parses_no_themes_flag_57
- L351 `parses --no-context-files flag` → **REVIEWED** tests/arguments.rs::parses_no_context_files_flag_58
- L356 `parses -nc shorthand` → **REVIEWED** tests/arguments.rs::parses_nc_shorthand_59
- L363 `parses --approve` → **REVIEWED** tests/arguments.rs::parses_approve_60
- L368 `parses -a shorthand` → **REVIEWED** tests/arguments.rs::parses_a_shorthand_61
- L373 `parses --no-approve` → **REVIEWED** tests/arguments.rs::parses_no_approve_62
- L378 `parses -na shorthand` → **REVIEWED** tests/arguments.rs::parses_na_shorthand_63
- L385 `parses --verbose flag` → **REVIEWED** tests/arguments.rs::parses_verbose_flag_64
- L392 `parses --offline flag` → **REVIEWED** tests/arguments.rs::parses_offline_flag_65
- L404 `rejects invalid modes` → **REVIEWED** tests/arguments.rs::rejects_invalid_modes_68
- L411 `requires a mode` → **REVIEWED** tests/arguments.rs::requires_a_mode_69
- L416 `does not recognize the old --ui-mode flag` → **REVIEWED** tests/arguments.rs::does_not_recognize_the_old_ui_mode_flag_70
- L424 `parses --no-tools flag` → **REVIEWED** tests/arguments.rs::parses_no_tools_flag_71
- L429 `parses -nt shorthand` → **REVIEWED** tests/arguments.rs::parses_nt_shorthand_72
- L434 `parses --no-builtin-tools flag` → **REVIEWED** tests/arguments.rs::parses_no_builtin_tools_flag_73
- L439 `parses -nbt shorthand` → **REVIEWED** tests/arguments.rs::parses_nbt_shorthand_74
- L444 `parses --tools flag` → **REVIEWED** tests/arguments.rs::parses_tools_flag_75
- L449 `parses -t shorthand` → **REVIEWED** tests/arguments.rs::parses_t_shorthand_76
- L454 `parses --exclude-tools flag` → **REVIEWED** tests/arguments.rs::parses_exclude_tools_flag_77
- L459 `parses -xt shorthand` → **REVIEWED** tests/arguments.rs::parses_xt_shorthand_78
- L464 `parses --no-tools with explicit --tools flags` → **REVIEWED** tests/arguments.rs::parses_no_tools_with_explicit_tools_flags_79
- L470 `parses --no-builtin-tools with explicit --tools flags` → **REVIEWED** tests/arguments.rs::parses_no_builtin_tools_with_explicit_tools_flags_80
- L478 `parses plain text messages` → **REVIEWED** tests/arguments.rs::parses_plain_text_messages_81
- L483 `parses @file arguments` → **REVIEWED** tests/arguments.rs::parses_file_arguments_82
- L488 `parses mixed messages and file args` → **REVIEWED** tests/arguments.rs::parses_mixed_messages_and_file_args_83
- L494 `captures unknown long flags with string values` → **REVIEWED** tests/arguments.rs::captures_unknown_long_flags_with_string_values_84
- L500 `captures unknown boolean long flags` → **REVIEWED** tests/arguments.rs::captures_unknown_boolean_long_flags_85
- L505 `captures unknown long flags with equals syntax` → **REVIEWED** tests/arguments.rs::captures_unknown_long_flags_with_equals_syntax_86
- L512 `parses multiple flags together` → **REVIEWED** tests/arguments.rs::parses_multiple_flags_together_87

| `assistant-message.test.ts` | 12 | UNRESOLVED | 0/0/0/0/12 |

Cases in `packages/coding-agent/test/assistant-message.test.ts`:

- L37 `adds OSC 133 zone markers to assistant messages without tool calls` → **UNVERIFIED** —
- L48 `does not add OSC 133 zone markers when assistant message contains tool calls` → **UNVERIFIED** —
- L64 `renders length stops with neutral truncation wording` → **UNVERIFIED** —
- L77 `coalesces adjacent thinking blocks into one hidden thinking label` → **UNVERIFIED** —
- L95 `collapses individual thinking runs when clicked` → **UNVERIFIED** —
- L130 `uses configured output padding for text and thinking` → **UNVERIFIED** —
- L154 `chains Markdown transformers in registration order` → **UNVERIFIED** —
- L174 `identifies partial assistant Markdown as streaming` → **UNVERIFIED** —
- L193 `reapplies Markdown transformers when available width changes` → **UNVERIFIED** —
- L216 `continues the Markdown transformer chain when a transformer throws` → **UNVERIFIED** —
- L245 `transforms text and thinking Markdown without mutating the original message` → **UNVERIFIED** —
- L266 `uses configured output padding for user messages` → **UNVERIFIED** —

| `auth-check.test.ts` | 10 | DIFF | 0/0/10/0/0 |

Cases in `packages/coding-agent/test/auth-check.test.ts`:

- L34 `reports a configured provider as ready` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L44 `resolves the provider from --model` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L57 `reads credentials without refreshing OAuth when requested` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L79 `refreshes OAuth by default` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L102 `reports an unknown provider as not ready` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L112 `does not treat an unresolved stored environment reference as configured` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L124 `reports malformed auth state as invalid` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L136 `does not create an auth file or its parent directory` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L148 `accepts optional JSON output, credential output, and --no-refresh` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L167 `creates an auth-check runtime without catalog storage` → **DIFF** [tests/auth_command.rs::check_is_read_only_and_distinguishes_invalid_missing_and_unknown](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)

| `auth-storage.test.ts` | 24 | DIFF | 8/0/16/0/0 |

Cases in `packages/coding-agent/test/auth-storage.test.ts`:

- L27 `reads and resolves stored API-key credentials` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_reads_and_resolves_stored_api_key_credentials
- L40 `resolves command-backed API-key credentials` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_resolves_command_backed_api_key_credentials
- L46 `returns OAuth credentials unchanged` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L57 `credential-scoped env takes precedence and remains inspectable` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_credential_scoped_env_takes_precedence_and_remains_inspectable
- L72 `coalesces file reloads across concurrent readers and storage instances` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L116 `keeps a coalesced reload alive while another credential reader is waiting` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L158 `modify persists a credential while preserving unrelated external edits` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_modify_persists_credential_while_preserving_external_edits
- L174 `modify with undefined leaves the current credential unchanged` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_modify_with_undefined_leaves_current_credential_unchanged
- L181 `serializes concurrent modifications` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_serializes_concurrent_modifications
- L195 `delete removes one credential while preserving others` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L216 `in-memory storage implements the same credential-store behavior` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L225 `does not write after lock acquisition failure and recovers on retry` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_does_not_write_after_lock_failure_and_recovers_on_retry
- L245 `retries a briefly contended file lock` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L263 `surfaces a compromised file storage lock` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L280 `pre-aborted file operations do not create the backing file or run the mutation` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L293 `aborts while waiting for a held file lock without running the mutation later` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L314 `releases a file lock acquired concurrently with cancellation before mutation` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L333 `holds the file lock until a cancelled active callback settles without committing it` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L373 `cancels a signalled credential read waiting for a held file lock` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L391 `serializes in-memory mutations across providers` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L418 `cancels a queued in-memory mutation without running it later` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L448 `preserves the stored credential after cancelling an active refresh mutation` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L489 `translates a credential-store refresh failure and allows a later retry` → **DIFF** [tests/auth_command.rs::startup_initializes_private_empty_auth_storage](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L544 `does not overwrite malformed auth files` → **REVIEWED** src/resources/auth_storage_tests.rs::upstream_does_not_overwrite_malformed_auth_files

| `bash-close-hang-windows.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/bash-close-hang-windows.test.ts`:

- L84 `executeBash resolves after the shell exits even if inherited stdio handles stay open` → **UNVERIFIED** —
- L109 `bash tool resolves after the shell exits even if inherited stdio handles stay open` → **UNVERIFIED** —

| `bash-execution-width.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/bash-execution-width.test.ts`:

- L35 `collapsed preview lines respect render-time width, not construction-time width` → **UNVERIFIED** —
- L59 `re-computes lines when width changes between renders` → **UNVERIFIED** —

| `block-images.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/block-images.test.ts`:

- L31 `should default blockImages to false` → **UNVERIFIED** —
- L36 `should return true when blockImages is set to true` → **UNVERIFIED** —
- L41 `should persist blockImages setting via setBlockImages` → **UNVERIFIED** —
- L52 `should handle blockImages alongside autoResize` → **UNVERIFIED** —
- L73 `should always read images (filtering happens at convertToLlm layer)` → **UNVERIFIED** —
- L87 `should read text files normally` → **UNVERIFIED** —
- L114 `should always process images (filtering happens at convertToLlm layer)` → **UNVERIFIED** —
- L125 `should process BMP images from disk as PNG attachments` → **UNVERIFIED** —
- L137 `should process text files normally` → **UNVERIFIED** —

| `branch-summarization.test.ts` | 4 | PARTIAL | 4/0/0/0/0 |

Cases in `packages/coding-agent/test/branch-summarization.test.ts`:

- L47 `does not override tool choice for branch summaries` → **REVIEWED** tests/reference/branch-summaries.py::request_cap (8192-token model, exactly 4096, no tool_choice)
- L68 `clamps the branch summary output cap to the model limit` → **REVIEWED** tests/reference/branch-summaries.py::request_cap (1024-token model, exactly 1024)
- L88 `rejects tool calls from branch summaries` → **REVIEWED** tests/reference/branch-summaries.py::rejected (tool)
- L112 `rejects length-limited branch summaries` → **REVIEWED** tests/reference/branch-summaries.py::rejected (length)

| `branch-summary-extensions.test.ts` | 1 | PARTIAL | 1/0/0/0/0 |

Cases in `packages/coding-agent/test/branch-summary-extensions.test.ts`:

- L15 `persists extension-provided summary usage in session totals` → **REVIEWED** tests/reference/branch-summaries.py::check_extension_summary (/tree and ctx.navigateTree over RPC)

| `bug-report.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/bug-report.test.ts`:

- L22 `preserves line breaks in pasted descriptions` → **UNVERIFIED** —
- L90 `removes URL credentials and secret query parameters` → **UNVERIFIED** —
- L98 `redacts nested secret values without hiding token counts` → **UNVERIFIED** —

| `builtin-tool-strict-mode.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/builtin-tool-strict-mode.test.ts`:

- L34 `preserves explicit opt-outs when wrapping definitions for execution` → **UNVERIFIED** —

| `cache-stats.test.ts` | 11 | UNRESOLVED | 11/0/0/0/0 |

Cases in `packages/coding-agent/test/cache-stats.test.ts`:

- L80 `accumulates missed tokens and cost across turns` → **REVIEWED** src/cache_stats/upstream_tests.rs::accumulates_missed_tokens_and_cost
- L89 `counts nothing for healthy sessions` → **REVIEWED** src/cache_stats/upstream_tests.rs::counts_nothing_for_healthy_sessions
- L95 `skips the turn after a compaction reset` → **REVIEWED** src/cache_stats/upstream_tests.rs::skips_turn_after_compaction
- L102 `counts misses caused by model switches` → **REVIEWED** src/cache_stats/upstream_tests.rs::counts_model_switches
- L109 `skips providers that report no cache activity` → **REVIEWED** src/cache_stats/upstream_tests.rs::ignores_providers_without_cache_activity
- L118 `maps counted misses to their assistant messages by reference` → **REVIEWED** src/cache_stats/upstream_tests.rs::associates_miss_with_its_message
- L127 `detects a miss on a just-completed message with idle time` → **REVIEWED** src/cache_stats/upstream_tests.rs::detects_completed_message_with_idle_time
- L138 `flags model switches on detected misses` → **REVIEWED** src/cache_stats/upstream_tests.rs::flags_switch_on_live_miss
- L150 `uses only cache-warm usage entries as cache refreshes` → **REVIEWED** src/cache_stats/upstream_tests.rs::only_cache_warm_usage_refreshes_cache
- L164 `returns undefined for healthy turns` → **REVIEWED** src/cache_stats/upstream_tests.rs::healthy_live_turn_has_no_miss
- L174 `returns undefined for the first turn of a session` → **REVIEWED** src/cache_stats/upstream_tests.rs::first_turn_has_no_miss

| `cache-warmer.test.ts` | 9 | UNRESOLVED | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/cache-warmer.test.ts`:

- L127 `derives eligibility and timing from retention and provider behavior` → **UNVERIFIED** —
- L147 `replays profitable requests and preserves options across repeated refreshes` → **UNVERIFIED** —
- L182 `does not issue refreshes after their safe deadline` → **UNVERIFIED** —
- L200 `rechecks the deadline after an extension decision` → **UNVERIFIED** —
- L220 `applies economic decisions and extension overrides` → **UNVERIFIED** —
- L255 `stops for unsupported requests, context changes, and mode changes` → **UNVERIFIED** —
- L285 `aborts replaced requests and does not record failed refreshes` → **UNVERIFIED** —
- L310 `formats status and usage entries` → **UNVERIFIED** —
- L339 `uses the last extension override` → **UNVERIFIED** —

| `changelog.test.ts` | 2 | UNRESOLVED | 2/0/0/0/0 |

Cases in `packages/coding-agent/test/changelog.test.ts`:

- L12 `rewrites package-relative changelog links to tag-pinned GitHub source links` → **REVIEWED** src/interactive/changelog.rs::rewrites_package_relative_links_to_tag_pinned_github_source_links
- L30 `canonicalizes old repository URLs without changing external links` → **REVIEWED** src/interactive/changelog.rs::canonicalizes_old_repository_urls_without_changing_external_links

| `chat-viewport.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/chat-viewport.test.ts`:

- L6 `defaults the transcript scrollbar to auto and accepts overrides` → **UNVERIFIED** —

| `clipboard-command.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/clipboard-command.test.ts`:

- L5 `preserves binary output and distinguishes empty success from failure` → **UNVERIFIED** —
- L13 `sends Unicode input to clipboard writers` → **UNVERIFIED** —
- L20 `times out without blocking the event loop` → **UNVERIFIED** —
- L32 `rejects output above the buffer limit` → **UNVERIFIED** —

| `clipboard-image-bmp-conversion.test.ts` | 0 | PARTIAL | 0/0/0/0/0 |

Cases in `packages/coding-agent/test/clipboard-image-bmp-conversion.test.ts`:


| `clipboard-image-native-errors.test.ts` | 1 | RUST | 1/0/0/0/0 |

Cases in `packages/coding-agent/test/clipboard-image-native-errors.test.ts`:

- L22 `native image errors abort paste without reading text or changing the editor` → **REVIEWED** src/clipboard_image/upstream_tests.rs::native_image_errors_abort_paste_without_reading_text_or_changing_the_editor

| `clipboard-image.test.ts` | 5 | PARTIAL | 5/0/0/0/0 |

Cases in `packages/coding-agent/test/clipboard-image.test.ts`:

- L47 `X11 does not probe image types when TARGETS fails` → **REVIEWED** src/clipboard_image/upstream_tests.rs::x11_does_not_probe_image_types_when_targets_fails
- L62 `X11 does not probe unadvertised image types` → **REVIEWED** src/clipboard_image/upstream_tests.rs::x11_does_not_probe_unadvertised_image_types
- L97 `WSL: tries PowerShell before a broken native X11 bridge` → **REVIEWED** src/clipboard_image/upstream_tests.rs::wsl_tries_powershell_before_a_broken_native_x11_bridge
- L134 `returns null without a native helper` → **REVIEWED** src/clipboard_image/upstream_tests.rs::returns_null_without_a_native_helper
- L156 `Termux does not read image clipboards` → **REVIEWED** src/clipboard_image/upstream_tests.rs::termux_does_not_read_image_clipboards

| `clipboard-paste-file-paths.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/clipboard-paste-file-paths.test.ts`:

- L22 `Finder file paths take precedence over their icon image` → **UNVERIFIED** —
- L46 `clipboard file paths containing terminal control characters are rejected` → **UNVERIFIED** —
- L68 `native file-path errors are shown without falling through to the icon image` → **UNVERIFIED** —
- L114 `bash mode shell-quotes file paths and inserts them as arguments` → **UNVERIFIED** —

| `clipboard.test.ts` | 19 | PARTIAL | 0/0/0/0/19 |
| `codemode-renderer.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/codemode-renderer.test.ts`:

- L46 `hides the script header and shows the output` → **UNVERIFIED** —
- L57 `shows the cost of model calls and their total` → **UNVERIFIED** —
- L79 `shows results without a header, such as rejected options` → **UNVERIFIED** —
- L90 `limits collapsed output to wrapped lines, not logical lines` → **UNVERIFIED** —

| `codemode-worker-config.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/codemode-worker-config.test.ts`:

- L6 `uses a relative source entrypoint in Bun binaries` → **UNVERIFIED** —
- L12 `uses the emitted worker beside the bundled Node module` → **UNVERIFIED** —
- L18 `uses the pi-codemode worker when unbundled` → **UNVERIFIED** —

| `collapsible-message-components.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/collapsible-message-components.test.ts`:

- L39 `toggles a compaction summary when clicked` → **UNVERIFIED** —
- L54 `toggles a branch summary when clicked` → **UNVERIFIED** —
- L69 `toggles a skill invocation when clicked` → **UNVERIFIED** —

| `compaction-extensions-example.test.ts` | 3 | PARTIAL | 0/0/3/0/0 |

Cases in `packages/coding-agent/test/compaction-extensions-example.test.ts`:

- L16 `custom compaction example should type-check correctly` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L57 `custom compaction example dispatches through modelRegistry.complete` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L136 `compact event should have correct fields` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `compaction-extensions.test.ts` | 8 | PARTIAL | 0/0/8/0/0 |

Cases in `packages/coding-agent/test/compaction-extensions.test.ts`:

- L124 `should emit before_compact and compact events` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L160 `should allow extensions to cancel compaction` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L173 `should allow extensions to provide custom compaction` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L210 `should include entries in compact event after compaction is saved` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L231 `should continue with default compaction if extension throws error` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L278 `should call multiple extensions in order` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L353 `should pass correct data in before_compact event` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L391 `should use extension compaction even with different values` → **DIFF** [tests/terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `compaction-nested-calls.test.ts` | 1 | RUST | 0/0/1/0/0 |

Cases in `packages/coding-agent/test/compaction-nested-calls.test.ts`:

- L6 `include files touched by nested calls recorded on tool results` → **DIFF** [tests/events.rs::codemode_reports_nested_calls_and_keeps_completed_file_writes_on_failure](../tests/events.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `compaction-serialization.test.ts` | 3 | PARTIAL | 0/0/3/0/0 |

Cases in `packages/coding-agent/test/compaction-serialization.test.ts`:

- L6 `should truncate long tool results` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L28 `should not truncate short tool results` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L47 `should not truncate assistant or user messages` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `compaction-summary-reasoning.test.ts` | 14 | RUST | 0/0/14/0/0 |
| `compaction.test.ts` | 28 | PARTIAL | 0/0/28/0/0 |
| `config-value-migration.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/config-value-migration.test.ts`:

- L41 `leaves uppercase auth.json API key values unchanged` → **UNVERIFIED** —
- L89 `leaves uppercase models.json API key and header values unchanged` → **UNVERIFIED** —

| `config.test.ts` | 16 | PARTIAL | 0/0/0/0/16 |
| `crash-log.test.ts` | 5 | UNRESOLVED | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/crash-log.test.ts`:

- L23 `matches stack frames beneath loaded package roots` → **UNVERIFIED** —
- L37 `normalizes Windows paths and deduplicates package extensions` → **UNVERIFIED** —
- L48 `does not attribute sibling single-file packages` → **UNVERIFIED** —
- L65 `ignores extension paths in the error message` → **UNVERIFIED** —
- L72 `decodes frame paths independently from malformed error text` → **UNVERIFIED** —

| `credential-print.test.ts` | 5 | DIFF | 0/0/5/0/0 |

Cases in `packages/coding-agent/test/credential-print.test.ts`:

- L20 `prints a resolved API key` → **DIFF** [tests/auth_command.rs::check_and_print_resolve_models_and_explicit_credential_types](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L27 `prints bearer tokens resolved from an Authorization header` → **DIFF** [tests/auth_command.rs::check_and_print_resolve_models_and_explicit_credential_types](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L43 `refreshes an expired OAuth token before printing it` → **DIFF** [tests/auth_command.rs::check_and_print_resolve_models_and_explicit_credential_types](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L69 `reports unknown auth options like package commands` → **DIFF** [tests/auth_command.rs::check_and_print_resolve_models_and_explicit_credential_types](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L87 `parses credential commands and rejects invalid arguments or credential types` → **DIFF** [tests/auth_command.rs::check_and_print_resolve_models_and_explicit_credential_types](../tests/auth_command.rs) + [tests/credential_lifecycle.rs](../tests/credential_lifecycle.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)

| `custom-editor-history-keybindings.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/custom-editor-history-keybindings.test.ts`:

- L13 `gives an explicit history binding precedence over model cycling` → **UNVERIFIED** —

| `custom-message.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/custom-message.test.ts`:

- L10 `provides output padding to custom renderers and updates it` → **UNVERIFIED** —

| `default-tools-setting.test.ts` | 8 | PARTIAL | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/default-tools-setting.test.ts`:

- L58 `uses the configured list as the initial built-in selection` → **UNVERIFIED** —
- L73 `can select powershell instead of bash` → **UNVERIFIED** —
- L82 `activates an inactive extension tool with +name` → **UNVERIFIED** —
- L100 `keeps extension and SDK custom tools enabled` → **UNVERIFIED** —
- L144 `preserves explicit tool option precedence` → **UNVERIFIED** —
- L197 `activates only tools newly added to defaultTools` → **UNVERIFIED** —
- L214 `keeps explicit tool options on reload` → **UNVERIFIED** —
- L237 `applies through service-based session creation` → **UNVERIFIED** —

| `documentation.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/documentation.test.ts`:

- L132 `has valid navigation and no orphaned Markdown pages` → **UNVERIFIED** —

| `edit-tool-legacy-input.test.ts` | 8 | RUST | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/edit-tool-legacy-input.test.ts`:

- L21 `keeps legacy fields out of the public schema` → **UNVERIFIED** —
- L27 `folds top-level oldText/newText into edits` → **UNVERIFIED** —
- L40 `appends legacy replacement to existing edits` → **UNVERIFIED** —
- L57 `passes through valid input unchanged` → **UNVERIFIED** —
- L67 `passes through non-object input unchanged` → **UNVERIFIED** —
- L74 `prepared args execute correctly` → **UNVERIFIED** —
- L93 `parses edits from a JSON string` → **UNVERIFIED** —
- L105 `leaves edits alone when the string is not valid JSON` → **UNVERIFIED** —

| `edit-tool-no-full-redraw.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/edit-tool-no-full-redraw.test.ts`:

- L79 `renders the large diff in the call preview and does not full-redraw when the result settles` → **UNVERIFIED** —
- L152 `reconstructs the boxed preview from a settled result without argsComplete` → **UNVERIFIED** —
- L201 `shows a preflight error without rendering a diff when the edits do not apply` → **UNVERIFIED** —

| `experimental-agent-controller.test.ts` | 3 | UNRESOLVED | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/experimental-agent-controller.test.ts`:

- L11 `prompts the root conversation through the service catalogue` → **UNVERIFIED** —
- L43 `rejects a prompt while busy and queues steering and follow-up input` → **UNVERIFIED** —
- L100 `starts a compaction task` → **UNVERIFIED** —

| `experimental-cli-command.test.ts` | 6 | UNRESOLVED | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/experimental-cli-command.test.ts`:

- L8 `parses server configuration` → **UNVERIFIED** —
- L37 `parses provider-qualified server models` → **UNVERIFIED** —
- L44 `parses client transport addresses` → **UNVERIFIED** —
- L73 `parses a Session selection followed by a one-shot prompt` → **UNVERIFIED** —
- L80 `parses client model and plugin configuration` → **UNVERIFIED** —
- L141 `rejects unsupported options without parsing them through the stable CLI` → **UNVERIFIED** —

| `experimental-cli-entry.test.ts` | 3 | RUST | 0/0/3/0/0 |

Cases in `packages/coding-agent/test/experimental-cli-entry.test.ts`:

- L49 `does not dispatch experimental commands from the stable entrypoint` → **DIFF** Stable-entry case: [tests/arguments.rs::stable_entrypoint_treats_server_as_a_message_so_version_wins_90](../tests/arguments.rs) + DIFF: [cli-argument-parity.py](../tests/reference/cli-argument-parity.py); the experimental server/client entrypoint itself is TS-only (B1)
- L55 `keeps experimental dispatch in the development entrypoint` → **DIFF** Stable-entry case: [tests/arguments.rs::stable_entrypoint_treats_server_as_a_message_so_version_wins_90](../tests/arguments.rs) + DIFF: [cli-argument-parity.py](../tests/reference/cli-argument-parity.py); the experimental server/client entrypoint itself is TS-only (B1)
- L62 `falls back to the stable CLI when experiments are disabled` → **DIFF** Stable-entry case: [tests/arguments.rs::stable_entrypoint_treats_server_as_a_message_so_version_wins_90](../tests/arguments.rs) + DIFF: [cli-argument-parity.py](../tests/reference/cli-argument-parity.py); the experimental server/client entrypoint itself is TS-only (B1)

| `experimental-cli-resolution.test.ts` | 2 | UNRESOLVED | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/experimental-cli-resolution.test.ts`:

- L5 `requires an experimental subcommand` → **UNVERIFIED** —
- L12 `passes server options to the command action` → **UNVERIFIED** —

| `experimental-client-tui.test.ts` | 0 | PARTIAL | 0/0/0/0/0 |

Cases in `packages/coding-agent/test/experimental-client-tui.test.ts`:


| `experimental-internal-process.test.ts` | 2 | UNRESOLVED | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/experimental-internal-process.test.ts`:

- L27 `starts the coordinator through the current runtime` → **UNVERIFIED** —
- L40 `waits for a failed activation child to terminate` → **UNVERIFIED** —

| `experimental-plugin-reload.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/experimental-plugin-reload.test.ts`:

- L9 `loads and cuts over a fresh Session facet generation` → **UNVERIFIED** —

| `experimental-presentation-facets.test.ts` | 4 | UNRESOLVED | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/experimental-presentation-facets.test.ts`:

- L32 `rejects local plugin paths for Radius servers` → **UNVERIFIED** —
- L42 `restores plugin package selections for later server generations` → **UNVERIFIED** —
- L53 `builds conventional plugin entries into the server-owned plugin cache` → **UNVERIFIED** —
- L158 `builds the example plugin package without a package-owned build script` → **UNVERIFIED** —

| `experimental-radius-relay.test.ts` | 7 | PARTIAL | 0/0/0/0/7 |

Cases in `packages/coding-agent/test/experimental-radius-relay.test.ts`:

- L104 `matches the Radius multiplexing envelope` → **UNVERIFIED** —
- L112 `bridges multiplexed host clients into independent server connections` → **UNVERIFIED** —
- L163 `reconnects the server host after the relay connection drops` → **UNVERIFIED** —
- L185 `uses a raw authenticated WebSocket as the client byte transport` → **UNVERIFIED** —
- L211 `reports established abnormal closures so the client can reconnect` → **UNVERIFIED** —
- L231 `reports a useful error when Undici omits WebSocket failure details` → **UNVERIFIED** —
- L244 `reconnects an established client and restores its selected Session` → **UNVERIFIED** —

| `experimental-remote-runtime.test.ts` | 26 | UNRESOLVED | 0/0/0/0/26 |
| `experimental-server-lifecycle.test.ts` | 3 | UNRESOLVED | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/experimental-server-lifecycle.test.ts`:

- L9 `holds a foreground server until explicit shutdown` → **UNVERIFIED** —
- L19 `retires an automatic server if no first client arrives` → **UNVERIFIED** —
- L31 `requires both client and worker demand to disappear` → **UNVERIFIED** —

| `experimental-server-profile.test.ts` | 5 | UNRESOLVED | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/experimental-server-profile.test.ts`:

- L23 `serializes launchers and preserves the server identity` → **UNVERIFIED** —
- L43 `does not serialize different server IDs in one directory` → **UNVERIFIED** —
- L58 `does not share the default identity across server directories` → **UNVERIFIED** —
- L70 `rejects a corrupt default identity` → **UNVERIFIED** —
- L77 `rejects an invalid explicit server ID` → **UNVERIFIED** —

| `experimental-session-directory.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/experimental-session-directory.test.ts`:

- L9 `uses the experimental directory under the configured agent directory by default` → **UNVERIFIED** —
- L15 `resolves an explicit relative directory from the current working directory` → **UNVERIFIED** —
- L21 `expands a tilde in an explicit directory` → **UNVERIFIED** —

| `experimental-session-worker-lifecycle.test.ts` | 12 | PARTIAL | 0/0/0/0/12 |

Cases in `packages/coding-agent/test/experimental-session-worker-lifecycle.test.ts`:

- L22 `retires only after client demand and Harness activity are both gone` → **UNVERIFIED** —
- L36 `retains the worker until every presentation attachment is released` → **UNVERIFIED** —
- L48 `does not retire on repeated activity updates while the Harness stays active` → **UNVERIFIED** —
- L61 `an idle Harness update does not retire while demand remains` → **UNVERIFIED** —
- L70 `does not retire while a demand acknowledgement holds reconciliation` → **UNVERIFIED** —
- L82 `holds retirement only for requests from the active attachment` → **UNVERIFIED** —
- L95 `rejects requests from stale generations and attachments` → **UNVERIFIED** —
- L104 `retains disconnected-generation demand for the orphan grace` → **UNVERIFIED** —
- L118 `allows a replacement generation to retain the worker` → **UNVERIFIED** —
- L134 `retires a launched worker that never receives initial demand` → **UNVERIFIED** —
- L143 `rejects demand after retirement has won the race` → **UNVERIFIED** —
- L151 `rejects demand from a stale server generation` → **UNVERIFIED** —

| `experimental-session-worker-manager.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/experimental-session-worker-manager.test.ts`:

- L99 `adopts a discovered worker with its existing Session plugin selection` → **UNVERIFIED** —
- L109 `rejects a different plugin selection for an active Session without stopping it` → **UNVERIFIED** —
- L118 `compensates a timed-out attachment before rejecting it` → **UNVERIFIED** —
- L160 `kills a worker when timed-out demand cannot be reconciled` → **UNVERIFIED** —
- L179 `bounds Harness-driven worker shutdown` → **UNVERIFIED** —
- L198 `correlates service results to the worker generation and attachment` → **UNVERIFIED** —
- L235 `rejects a correlated response with mismatched worker identity` → **UNVERIFIED** —
- L264 `rejects a null request scope` → **UNVERIFIED** —
- L293 `rejects pending service calls on replacement without stopping the worker` → **UNVERIFIED** —

| `experimental-slash-commands.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/experimental-slash-commands.test.ts`:

- L10 `registers and removes contributions` → **UNVERIFIED** —
- L24 `stages replacements until the previous registration retires` → **UNVERIFIED** —
- L41 `tracks plugin facet reload and unload` → **UNVERIFIED** —

| `experimental-transcript-provider.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/experimental-transcript-provider.test.ts`:

- L11 `replicates the conversation view as it changes` → **UNVERIFIED** —

| `experimental.test.ts` | 5 | UNRESOLVED | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/experimental.test.ts`:

- L15 `returns false when PI_EXPERIMENTAL is unset` → **UNVERIFIED** —
- L21 `returns false when PI_EXPERIMENTAL is empty` → **UNVERIFIED** —
- L27 `returns true when PI_EXPERIMENTAL is set to 1` → **UNVERIFIED** —
- L33 `returns false when PI_EXPERIMENTAL is set to 0` → **UNVERIFIED** —
- L39 `returns false when PI_EXPERIMENTAL is set to a non-1 value` → **UNVERIFIED** —

| `export-html-skill-block.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/export-html-skill-block.test.ts`:

- L7 `strips skill wrapper XML from user message rendering` → **UNVERIFIED** —
- L16 `renders skill invocation and user message as separate sibling blocks` → **UNVERIFIED** —
- L29 `renders skill content as markdown, not raw text` → **UNVERIFIED** —
- L35 `shows skill name and user message in the sidebar tree` → **UNVERIFIED** —

| `export-html-whitespace.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/export-html-whitespace.test.ts`:

- L10 `preserves whitespace for plain-text tool output lines without preserving template whitespace` → **UNVERIFIED** —
- L20 `does not insert source whitespace between ANSI-rendered lines` → **UNVERIFIED** —
- L24 `trims TUI spacing lines from custom tool result HTML` → **UNVERIFIED** —

| `export-html-xss.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/export-html-xss.test.ts`:

- L7 `overrides the marked link renderer to use scheme allow-list sanitization` → **UNVERIFIED** —
- L13 `overrides the marked image renderer to use scheme allow-list sanitization` → **UNVERIFIED** —
- L18 `strips C0 controls before checking and emitting markdown URLs` → **UNVERIFIED** —
- L23 `escapes href attributes in the custom link renderer` → **UNVERIFIED** —
- L28 `escapes image mimeType attributes` → **UNVERIFIED** —
- L34 `escapes image data attributes` → **UNVERIFIED** —
- L40 `escapes entry IDs before inserting them into attributes` → **UNVERIFIED** —
- L48 `escapes tree metadata rendered from session fields` → **UNVERIFIED** —
- L62 `escapes model names in the exported header` → **UNVERIFIED** —

| `export-jsonl-share.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/export-jsonl-share.test.ts`:

- L24 `adds presentation data without changing conversation IDs or links` → **UNVERIFIED** —

| `extensions-discovery.test.ts` | 31 | PARTIAL | 31/0/0/0/0 |

Cases in `packages/coding-agent/test/extensions-discovery.test.ts`:

- L43 `discovers direct .ts files in extensions/` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L54 `loads the coding-agent entrypoint without rewriting pi-ai provider subpaths` → **REVIEWED** src/extensions/host.cjs::registerHooks.resolve/load (virtual module map + TypeScript loader)
- L72 `does not infer package ownership from ancestor manifests` → **REVIEWED** src/extensions/host.cjs::registerHooks.resolve (physical next() before virtual fallback)
- L107 `keeps the type-only pi-ai OAuth compatibility barrel resolvable` → **REVIEWED** src/extensions/host.cjs::registerHooks.resolve/load (virtual module map + TypeScript loader)
- L125 `discovers direct .js files in extensions/` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L135 `discovers subdirectory with index.ts` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L148 `discovers subdirectory with index.js` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L160 `prefers index.ts over index.js` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L173 `discovers subdirectory with package.json pi field` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L197 `keeps package.json pi extension entries with leading tilde package-relative` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L222 `package.json can declare multiple extensions` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L243 `package.json with pi field takes precedence over index.ts` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L268 `ignores package.json without pi field, falls back to index.ts` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L287 `ignores subdirectory without index or package.json` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L299 `does not recurse beyond one level` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L313 `handles mixed direct files and subdirectories` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L334 `skips non-existent paths declared in package.json` → **REVIEWED** src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L354 `loads extensions and registers commands` → **REVIEWED** src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L364 `loads extensions and registers tools` → **REVIEWED** src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L374 `reports errors for invalid extension code` → **REVIEWED** src/extensions/host.cjs::initialize (rememberExtensionError); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L384 `handles explicitly configured paths` → **REVIEWED** src/resource_paths.rs::roots + src/extensions.rs::discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L396 `resolves dependencies from extension's own node_modules` → **REVIEWED** src/resource_paths.rs::roots + src/extensions.rs::discover; adapter tests/reference/extensions-discovery-loader-shim.mjs
- L409 `registers message and entry renderers` → **REVIEWED** src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L434 `reports error when extension throws during initialization` → **REVIEWED** src/extensions/host.cjs::initialize (rememberExtensionError); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L449 `reports error when extension has no default export` → **REVIEWED** src/extensions/host.cjs::initialize (rememberExtensionError); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L464 `allows multiple extensions to register different tools` → **REVIEWED** src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L483 `loads extension with event handlers` → **REVIEWED** src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L502 `loads extension with shortcuts` → **REVIEWED** src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L520 `loads extension with flags` → **REVIEWED** src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs
- L538 `loadExtensions only loads explicit paths without discovery` → **REVIEWED** src/resource_paths.rs::roots (no_extensions + explicit CLI roots) + src/extensions.rs::discover
- L556 `loadExtensions with no paths loads nothing` → **REVIEWED** src/resource_paths.rs::roots (no_extensions + explicit CLI roots) + src/extensions.rs::discover

| `extensions-input-event.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/extensions-input-event.test.ts`:

- L37 `returns continue when no handlers, undefined return, or explicit continue` → **UNVERIFIED** —
- L48 `transforms text and preserves images when omitted` → **UNVERIFIED** —
- L57 `transforms and replaces images when provided` → **UNVERIFIED** —
- L69 `chains transforms across multiple handlers` → **UNVERIFIED** —
- L78 `short-circuits on handled and skips subsequent handlers` → **UNVERIFIED** —
- L88 `passes source correctly for all source types` → **UNVERIFIED** —
- L98 `passes streamingBehavior correctly` → **UNVERIFIED** —
- L110 `catches handler errors and continues` → **UNVERIFIED** —
- L119 `hasHandlers returns correct value` → **UNVERIFIED** —

| `extensions-runner.test.ts` | 49 | PARTIAL | 49/0/0/0/0 |

Cases in `packages/coding-agent/test/extensions-runner.test.ts`:

- L115 `reflects the getScopedModels context action on ctx.scopedModels` → **REVIEWED** tests/reference/extensions-runner-host.mjs::scoped_models
- L131 `continues past undecided handlers and returns the first yes/no decision` → **REVIEWED** tests/reference/extensions-runner-host.mjs::project_trust
- L170 `warns when extension shortcut conflicts with built-in` → **REVIEWED** src/keybindings.rs::extension_shortcuts_cannot_override_reserved_defaults
- L193 `allows a shortcut when the reserved set no longer contains the default key` → **REVIEWED** src/keybindings.rs::extension_shortcuts_allow_freed_reserved_key
- L217 `warns but allows when extension uses non-reserved built-in shortcut` → **REVIEWED** src/keybindings.rs::extension_shortcuts_allow_non_reserved_builtin
- L245 `blocks shortcuts for reserved actions even when rebound` → **REVIEWED** src/keybindings.rs::extension_shortcuts_block_rebound_reserved_action
- L269 `blocks shortcuts when reserved key is also bound to non-reserved actions` → **REVIEWED** src/keybindings.rs::extension_shortcuts_block_shared_reserved_key
- L292 `blocks shortcuts when reserved action has multiple keys` → **REVIEWED** src/keybindings.rs::extension_shortcuts_block_multi_key_reserved_action
- L316 `warns but allows when non-reserved action has multiple keys` → **REVIEWED** src/keybindings.rs::extension_shortcuts_allow_multi_key_non_reserved_action
- L342 `warns when two extensions register same shortcut` → **REVIEWED** src/keybindings.rs::duplicate_extension_shortcuts_last_registration_wins
- L378 `collects tools from multiple extensions` → **REVIEWED** tests/reference/extensions-runner-host.mjs::tools_collected
- L403 `rejects extension tools without a parameter schema` → **REVIEWED** tests/reference/extensions-runner-host.mjs::tool_missing_parameters
- L428 `keeps first tool when two extensions register the same name` → **REVIEWED** tests/reference/extensions-runner-host.mjs::tool_first_wins
- L466 `collects commands from multiple extensions` → **REVIEWED** tests/reference/extensions-runner-host.mjs::commands_collected
- L487 `gets command by invocation name` → **REVIEWED** tests/reference/extensions-runner-host.mjs::command_by_invocation
- L511 `suffixes duplicate extension commands in insertion order` → **REVIEWED** tests/reference/extensions-runner-host.mjs::duplicate_commands
- L539 `exposes the current abort signal on ExtensionContext` → **REVIEWED** tests/reference/extensions-runner-host.mjs::abort_signal
- L557 `exposes print mode and hasUI false by default` → **REVIEWED** tests/reference/extensions-runner-host.mjs::context_print
- L567 `exposes project trust state on ExtensionContext` → **REVIEWED** tests/reference/extensions-runner-host.mjs::context_trust
- L579 `exposes rpc mode with hasUI true when an RPC UI context is provided` → **REVIEWED** tests/reference/extensions-runner-host.mjs::context_rpc
- L590 `exposes tui mode with hasUI true when a TUI UI context is provided` → **REVIEWED** tests/reference/extensions-runner-host.mjs::context_tui
- L603 `calls error listeners when handler throws` → **REVIEWED** tests/reference/extensions-runner-host.mjs::error_listener
- L630 `fails closed when a user_bash handler throws` → **REVIEWED** tests/reference/extensions-runner-host.mjs::user_bash_throw
- L683 `accepts valid user_bash operations and result overrides` → **REVIEWED** tests/reference/extensions-runner-host.mjs::user_bash_valid
- L709 `gets Markdown transformers in extension load order` → **REVIEWED** tests/reference/extensions-runner-host.mjs::markdown_transformers
- L724 `gets message renderer by type` → **REVIEWED** tests/reference/extensions-runner-host.mjs::message_renderer
- L742 `gets entry renderer by type` → **REVIEWED** tests/reference/extensions-runner-host.mjs::entry_renderer
- L759 `collects flags from extensions` → **REVIEWED** tests/reference/extensions-runner-host.mjs::flags_collected
- L777 `keeps first flag when two extensions register the same name` → **REVIEWED** tests/reference/extensions-runner-host.mjs::flag_first_wins
- L807 `rejects default values that do not match the flag type` → **REVIEWED** tests/reference/extensions-runner-host.mjs::flag_default_type
- L827 `can set flag values` → **REVIEWED** tests/reference/extensions-runner-host.mjs::flag_value_storage
- L850 `keeps ctx.getSystemPrompt() in sync with chained system prompt updates` → **REVIEWED** tests/reference/extensions-runner-host.mjs::before_agent_start
- L892 `chains shared draft proposals and preserves omitted result fields` → **REVIEWED** tests/reference/extensions-runner-suite.py::rpc_boundary::boundary_chain
- L956 `reports invalid boundary previews and lets later handlers repair the proposal` → **REVIEWED** tests/reference/extensions-runner-suite.py::rpc_boundary::boundary_invalid
- L1004 `keeps shared mutations made before a handler throws` → **REVIEWED** tests/reference/extensions-runner-suite.py::rpc_boundary::boundary_throw
- L1035 `chains content modifications across handlers` → **REVIEWED** tests/reference/extensions-runner-host.mjs::tool_result_chained
- L1082 `preserves previous modifications when later handlers return partial patches` → **REVIEWED** tests/reference/extensions-runner-host.mjs::tool_result_partial
- L1127 `bindCore ignores invalid queued registrations and reports extension error` → **REVIEWED** tests/reference/extensions-runner-host.mjs::provider_invalid_at_bind
- L1150 `pre-bind unregister removes all queued registrations for a provider` → **REVIEWED** tests/reference/extensions-runner-host.mjs::provider_unregister_pending
- L1174 `post-bind register and unregister take effect immediately` → **REVIEWED** tests/reference/extensions-runner-host.mjs::provider_post_bind
- L1199 `passes fork options through to the bound handler` → **REVIEWED** tests/reference/extensions-runner-suite.py::rpc_fork
- L1231 `allows self-removal without skipping neighboring handlers` → **REVIEWED** tests/reference/extensions-runner-host.mjs::event_self_removal
- L1250 `removes duplicate registrations independently and cleans up the last handler` → **REVIEWED** tests/reference/extensions-runner-host.mjs::event_duplicate_removal
- L1280 `keeps removed pending handlers in the current dispatch` → **REVIEWED** tests/reference/extensions-runner-host.mjs::event_removed_pending
- L1301 `defers registrations made during dispatch until the next dispatch` → **REVIEWED** tests/reference/extensions-runner-host.mjs::event_deferred_registration
- L1321 `uses a fresh handler list for nested dispatches` → **REVIEWED** tests/reference/extensions-runner-host.mjs::event_nested_dispatch
- L1344 `returns true when handlers exist for event type` → **REVIEWED** tests/reference/extensions-runner-host.mjs::has_handlers
- L1361 `lets a handler mutate headers in place and preserves existing headers` → **REVIEWED** tests/reference/extensions-runner-host.mjs::provider_headers_mutate
- L1381 `isolates a throwing handler and still applies the others` → **REVIEWED** tests/reference/extensions-runner-host.mjs::provider_headers_throw

| `external-editor.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/external-editor.test.ts`:

- L36 `edits a prompt inside a private temporary directory` → **UNVERIFIED** —
- L52 `keeps the original content when the editor exits unsuccessfully` → **UNVERIFIED** —
- L58 `returns empty content when the editor clears the prompt` → **UNVERIFIED** —

| `file-mutation-queue.test.ts` | 7 | UNRESOLVED | 7/0/0/0/0 |

Cases in `packages/coding-agent/test/file-mutation-queue.test.ts`:

- L38 `serializes operations for the same file` → **REVIEWED** src/file_mutation.rs::reservations_run_in_registration_order
- L56 `allows different files to proceed in parallel` → **REVIEWED** src/file_mutation.rs::different_files_do_not_wait
- L77 `uses the same queue for symlink aliases` → **REVIEWED** src/file_mutation.rs::symlink_aliases_share_one_queue
- L102 `preserves both parallel edits on the same file` → **REVIEWED** src/file_mutation.rs::parallel_edits_preserve_both_changes
- L131 `shares the queue between edit and write` → **REVIEWED** src/file_mutation.rs::edit_and_write_share_the_queue
- L176 `keeps write queue locked while an aborted write is still in flight` → **REVIEWED** src/file_mutation.rs::write_keeps_the_queue_until_an_aborted_write_settles
- L221 `keeps edit queue locked while an aborted edit write is still in flight` → **REVIEWED** src/file_mutation.rs::edit_keeps_the_queue_until_an_aborted_write_settles

| `first-time-setup-fork.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/first-time-setup-fork.test.ts`:

- L36 `returns false for a forked package` → **UNVERIFIED** —

| `first-time-setup.test.ts` | 8 | UNRESOLVED | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/first-time-setup.test.ts`:

- L36 `returns true when experimental, default agent dir, and no settings.json` → **UNVERIFIED** —
- L40 `returns false when experimental features are disabled` → **UNVERIFIED** —
- L46 `returns false when a custom agent dir is set` → **UNVERIFIED** —
- L52 `returns false when settings.json already exists` → **UNVERIFIED** —
- L60 `defaults to disabled with no tracking identifier` → **UNVERIFIED** —
- L67 `generates a tracking identifier on opt-in` → **UNVERIFIED** —
- L76 `does not generate a tracking identifier on opt-out` → **UNVERIFIED** —
- L85 `keeps the tracking identifier when toggling analytics` → **UNVERIFIED** —

| `footer-data-provider.test.ts` | 8 | RUST | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/footer-data-provider.test.ts`:

- L115 `uses HEAD directly in a regular repo from a nested directory` → **UNVERIFIED** —
- L130 `resolves the branch via git when HEAD is .invalid in a reftable repo` → **UNVERIFIED** —
- L151 `resolves the branch via git in a reftable-backed worktree` → **UNVERIFIED** —
- L163 `treats an unresolved .invalid reftable HEAD as detached` → **UNVERIFIED** —
- L177 `does not notify listeners when reftable updates keep the same branch` → **UNVERIFIED** —
- L202 `debounces rapid reftable updates into a single async refresh` → **UNVERIFIED** —
- L227 `updates the cached branch when the reftable directory changes` → **UNVERIFIED** —
- L250 `retries git watchers 5 seconds after an async fs.watch error` → **UNVERIFIED** —

| `footer-width.test.ts` | 11 | PARTIAL | 11/0/0/0/0 |

Cases in `packages/coding-agent/test/footer-width.test.ts`:

- L110 `does not abbreviate sibling paths that share the home prefix` → **REVIEWED** src/footer.rs::tests::abbreviates_only_descendants_of_home
- L114 `abbreviates the home directory and descendants` → **REVIEWED** src/footer.rs::tests::abbreviates_only_descendants_of_home
- L125 `keeps all lines within width for wide session names` → **REVIEWED** tests/reference/footer-component-suite.py
- L136 `keeps stats line within width for wide model and provider names` → **REVIEWED** tests/reference/footer-component-suite.py
- L160 `shows the physical model a virtual model routed to` → **REVIEWED** tests/reference/footer-component-suite.py
- L175 `includes summary and tool result usage in the total cost` → **REVIEWED** tests/reference/footer-component-suite.py
- L213 `updates cached usage totals after an entry is appended` → **REVIEWED** tests/reference/footer-component-suite.py
- L223 `shows the latest cache hit rate when cache usage is present` → **REVIEWED** tests/reference/footer-component-suite.py
- L240 `marks Kimi Coding costs as subscription estimates` → **REVIEWED** tests/reference/footer-component-suite.py
- L257 `marks explicitly identified subscription auth` → **REVIEWED** tests/reference/footer-component-suite.py
- L264 `does not mark generic OAuth sign-in as a subscription` → **REVIEWED** tests/reference/footer-component-suite.py

| `format-resume-command.test.ts` | 8 | UNRESOLVED | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/format-resume-command.test.ts`:

- L53 `returns a session resume command for default session dirs` → **UNVERIFIED** —
- L61 `includes unquoted safe session dirs for non-default session dirs` → **UNVERIFIED** —
- L76 `quotes session dirs containing spaces` → **UNVERIFIED** —
- L91 `quotes session dirs containing single quotes` → **UNVERIFIED** —
- L106 `returns undefined when stdout is not a TTY` → **UNVERIFIED** —
- L114 `returns undefined for in-memory sessions` → **UNVERIFIED** —
- L122 `returns undefined when the session file is missing` → **UNVERIFIED** —
- L129 `returns undefined when the session file is not set` → **UNVERIFIED** —

| `frontmatter.test.ts` | 8 | RUST | 8/0/0/0/0 |

Cases in `packages/coding-agent/test/frontmatter.test.ts`:

- L5 `parses keys, strips quotes, and returns body` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries
- L14 `normalizes newlines and handles CRLF` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries
- L20 `throws on invalid YAML frontmatter` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries
- L25 `parses | multiline yaml syntax` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries
- L32 `returns original content when frontmatter is missing or unterminated` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries
- L43 `returns empty object for empty or comment-only frontmatter` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries
- L51 `removes frontmatter and trims body` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries
- L56 `returns body when no frontmatter present` → **REVIEWED** src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries

| `git-merge-and-resolve-extension.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/git-merge-and-resolve-extension.test.ts`:

- L63 `skips when not a git repository` → **UNVERIFIED** —
- L75 `skips when no upstream is configured` → **UNVERIFIED** —
- L87 `re-sends conflicts when in an unfinished merge` → **UNVERIFIED** —
- L107 `skips when working tree is dirty and not in a merge` → **UNVERIFIED** —
- L121 `skips when fetch fails` → **UNVERIFIED** —
- L132 `skips when merge is clean` → **UNVERIFIED** —
- L143 `sends conflict report as a follow-up` → **UNVERIFIED** —
- L177 `handles empty ours or theirs sections` → **UNVERIFIED** —
- L195 `skips message when merge fails but no conflict markers found` → **UNVERIFIED** —

| `git-ssh-url.test.ts` | 10 | UNRESOLVED | 0/0/0/0/10 |

Cases in `packages/coding-agent/test/git-ssh-url.test.ts`:

- L6 `should parse HTTPS URL` → **UNVERIFIED** —
- L15 `should parse ssh:// URL` → **UNVERIFIED** —
- L24 `should parse protocol URL with ref` → **UNVERIFIED** —
- L36 `should parse git@host:path with git: prefix` → **UNVERIFIED** —
- L45 `should parse host/path shorthand with git: prefix` → **UNVERIFIED** —
- L54 `should parse shorthand with ref and git: prefix` → **UNVERIFIED** —
- L65 `should reject unsafe git install path inputs` → **UNVERIFIED** —
- L79 `should reject git@host:path without git: prefix` → **UNVERIFIED** —
- L83 `should reject host/path shorthand without git: prefix` → **UNVERIFIED** —
- L87 `should reject user/repo shorthand` → **UNVERIFIED** —

| `git-update.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/git-update.test.ts`:

- L125 `should skip reset, clean, and install when already up to date` → **UNVERIFIED** —
- L165 `should update to latest commit when remote has new commits` → **UNVERIFIED** —
- L182 `should handle complete history rewrite` → **UNVERIFIED** —
- L206 `should checkout the configured pinned git ref during full and targeted updates` → **UNVERIFIED** —
- L237 `should refresh cached temporary git sources when resolving` → **UNVERIFIED** —

| `http-dispatcher.test.ts` | 5 | UNRESOLVED | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/http-dispatcher.test.ts`:

- L35 `applies httpProxy to HTTP_PROXY and HTTPS_PROXY` → **UNVERIFIED** —
- L42 `does not override existing proxy env vars` → **UNVERIFIED** —
- L52 `ignores empty values` → **UNVERIFIED** —
- L93 `tunnels proxied HTTP origins` → **UNVERIFIED** —
- L150 `allows two seconds for HTTPS connection attempts without changing the Node default` → **UNVERIFIED** —

| `image-process.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/image-process.test.ts`:

- L34 `detects BMP files from magic bytes` → **UNVERIFIED** —
- L38 `converts BMP files to PNG attachments when auto-resize is disabled` → **UNVERIFIED** —
- L48 `converts BMP files before auto-resizing` → **UNVERIFIED** —

| `image-processing.test.ts` | 11 | PARTIAL | 0/0/0/0/11 |

Cases in `packages/coding-agent/test/image-processing.test.ts`:

- L54 `should return original data for PNG input` → **UNVERIFIED** —
- L61 `should convert JPEG to PNG` → **UNVERIFIED** —
- L75 `should apply EXIF orientation after an XMP APP1 segment` → **UNVERIFIED** —
- L86 `should keep caller input bytes intact` → **UNVERIFIED** —
- L102 `should return original image if within limits` → **UNVERIFIED** —
- L118 `should resize image exceeding dimension limits` → **UNVERIFIED** —
- L133 `should resize image exceeding byte limit` → **UNVERIFIED** —
- L151 `should return null when image cannot be resized below maxBytes` → **UNVERIFIED** —
- L161 `should handle JPEG input` → **UNVERIFIED** —
- L176 `should return undefined for non-resized images` → **UNVERIFIED** —
- L189 `should return formatted note for resized images` → **UNVERIFIED** —

| `image-resize-callers.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/image-resize-callers.test.ts`:

- L34 `read tool returns text-only output when auto-resize cannot produce a safe image` → **UNVERIFIED** —
- L46 `file processor omits image attachments when auto-resize cannot produce a safe image` → **UNVERIFIED** —
- L56 `passes the current model resize profile to the read tool` → **UNVERIFIED** —
- L86 `can defer resizing file attachments until prompt dispatch` → **UNVERIFIED** —

| `initial-message.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/initial-message.test.ts`:

- L15 `merges piped stdin with the first CLI message into one prompt` → **UNVERIFIED** —
- L26 `uses stdin as the initial prompt when no CLI message is present` → **UNVERIFIED** —
- L37 `combines stdin, file text, and first CLI message in one prompt` → **UNVERIFIED** —

| `input-transform-streaming-example.test.ts` | 6 | UNRESOLVED | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/input-transform-streaming-example.test.ts`:

- L42 `skips exec during steering` → **UNVERIFIED** —
- L49 `transforms when idle and text matches trigger` → **UNVERIFIED** —
- L59 `transforms when queued as follow-up` → **UNVERIFIED** —
- L66 `continues when text does not match trigger` → **UNVERIFIED** —
- L73 `continues when git diff is empty` → **UNVERIFIED** —
- L79 `continues when git fails` → **UNVERIFIED** —

| `interactive-mode-anthropic-warning.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/interactive-mode-anthropic-warning.test.ts`:

- L18 `warns once when Anthropic subscription auth is detected` → **UNVERIFIED** —
- L38 `warns when Anthropic OAuth is stored even if token refresh lookup would fail` → **UNVERIFIED** —
- L55 `does not warn for non-Anthropic models` → **UNVERIFIED** —
- L72 `does not warn when Anthropic extra usage warning is disabled` → **UNVERIFIED** —

| `interactive-mode-assistant-diagnostics.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/interactive-mode-assistant-diagnostics.test.ts`:

- L63 `shows Anthropic thinking drops when cache miss notices are enabled` → **UNVERIFIED** —
- L83 `does not repeat unchanged Anthropic thinking drops` → **UNVERIFIED** —

| `interactive-mode-bug-report-hint.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/interactive-mode-bug-report-hint.test.ts`:

- L19 `identifies extensions with frames in a crash stack` → **UNVERIFIED** —
- L26 `does not suggest reports for retryable provider failures` → **UNVERIFIED** —
- L44 `does not suggest reports for cancellations` → **UNVERIFIED** —
- L54 `suggests reports for unexpected errors` → **UNVERIFIED** —

| `interactive-mode-clone-command.test.ts` | 2 | UNRESOLVED | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/interactive-mode-clone-command.test.ts`:

- L23 `clones the current leaf into a new session` → **UNVERIFIED** —
- L51 `shows a status message when there is nothing to clone` → **UNVERIFIED** —

| `interactive-mode-compaction.test.ts` | 6 | PARTIAL | 0/0/6/0/0 |

Cases in `packages/coding-agent/test/interactive-mode-compaction.test.ts`:

- L10 `uses the cache miss notice setting for compaction and branch summary costs` → **DIFF** [tests/terminal.rs::interactive_conversation_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L51 `renders each compaction cost after its summary` → **DIFF** [tests/terminal.rs::interactive_conversation_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L109 `renders retained entries and appends the latest summary cost at the bottom` → **DIFF** [tests/terminal.rs::interactive_conversation_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L200 `updates the working state when the same agent run resumes after compaction` → **DIFF** [tests/terminal.rs::interactive_conversation_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L232 `routes interactive response aborts through AgentSession` → **DIFF** [tests/terminal.rs::interactive_conversation_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L249 `preserves steering behavior when flushing into an active agent run` → **DIFF** [tests/terminal.rs::interactive_conversation_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `interactive-mode-import-command.test.ts` | 6 | UNRESOLVED | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/interactive-mode-import-command.test.ts`:

- L28 `strips quotes from /import path arguments` → **UNVERIFIED** —
- L37 `preserves apostrophes in unquoted /import path arguments` → **UNVERIFIED** —
- L43 `enforces command token boundaries` → **UNVERIFIED** —
- L53 `passes unquoted path to runtimeHost.importFromJsonl` → **UNVERIFIED** —
- L85 `passes unquoted apostrophe path to runtimeHost.importFromJsonl unchanged` → **UNVERIFIED** —
- L113 `shows a non-fatal error when /import path does not exist` → **UNVERIFIED** —

| `interactive-mode-startup-input.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/interactive-mode-startup-input.test.ts`:

- L58 `restores a prompt submitted while managed-tool setup is running` → **UNVERIFIED** —
- L70 `queues a normal prompt submitted before the input callback is installed` → **UNVERIFIED** —
- L81 `returns queued startup input before installing a new input callback` → **UNVERIFIED** —

| `interactive-mode-status.test.ts` | 35 | UNRESOLVED | 0/0/0/0/35 |
| `interactive-mode-suspend.test.ts` | 3 | UNRESOLVED | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/interactive-mode-suspend.test.ts`:

- L31 `shows a status message and skips suspend on Windows` → **UNVERIFIED** —
- L65 `keeps the process alive while suspended and restores the TUI on SIGCONT` → **UNVERIFIED** —
- L115 `cleans up the temporary handlers if suspension fails` → **UNVERIFIED** —

| `interactive-mode-tree-navigation.test.ts` | 3 | UNRESOLVED | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/interactive-mode-tree-navigation.test.ts`:

- L93 `allows navigation when compaction finishes while the dialog is open` → **UNVERIFIED** —
- L110 `still aborts an active response before navigating` → **UNVERIFIED** —
- L126 `rechecks availability after the response abort settles` → **UNVERIFIED** —

| `interactive-tui.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/interactive-tui.test.ts`:

- L52 `selects the alternate-screen renderer only when requested` → **UNVERIFIED** —
- L82 `shows the configured jump-to-bottom shortcut while scrolled up` → **UNVERIFIED** —
- L111 `replaces the renderer and restores the previous screen for resume-hint exits` → **UNVERIFIED** —
- L185 `feeds clipboard text to the focused component as a bracketed paste` → **UNVERIFIED** —
- L226 `copies an active fullscreen selection when copy-on-select is disabled` → **UNVERIFIED** —
- L269 `copies the last assistant message with an active fullscreen selection when copy-on-select is enabled` → **UNVERIFIED** —
- L311 `flashes Copied! for the copy shortcut in fullscreen mode` → **UNVERIFIED** —
- L343 `keeps the status-line confirmation for the copy shortcut in regular mode` → **UNVERIFIED** —
- L457 `uses the standalone row for a custom editor that has not opted in` → **UNVERIFIED** —

| `jev-router-example.test.ts` | 2 | UNRESOLVED | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/jev-router-example.test.ts`:

- L110 `lets Sol make the first edit and switches to Luna for the rest` → **UNVERIFIED** —
- L124 `plans on Terra and ignores failed edits` → **UNVERIFIED** —

| `keybindings-migration.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/keybindings-migration.test.ts`:

- L25 `rewrites old key names to namespaced ids` → **UNVERIFIED** —
- L49 `keeps the namespaced value when old and new names both exist` → **UNVERIFIED** —
- L72 `loads old key names in memory before the file is rewritten` → **UNVERIFIED** —

| `keybindings.test.ts` | 5 | PARTIAL | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/keybindings.test.ts`:

- L5 `uses Windows keybindings on native Windows` → **UNVERIFIED** —
- L9 `uses Windows keybindings in WSL without relying on Windows Terminal detection` → **UNVERIFIED** —
- L14 `does not use Windows keybindings from WT_SESSION alone` → **UNVERIFIED** —
- L18 `keeps non-Windows defaults on other platforms` → **UNVERIFIED** —
- L23 `applies the detected defaults consistently` → **UNVERIFIED** —

| `llama-extension.test.ts` | 13 | PARTIAL | 0/0/0/0/13 |
| `management-http.test.ts` | 5 | UNRESOLVED | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/management-http.test.ts`:

- L7 `retries a transient transport failure once` → **UNVERIFIED** —
- L19 `shares the timeout budget across attempts` → **UNVERIFIED** —
- L33 `retries an attempt timeout` → **UNVERIFIED** —
- L54 `retries transient HTTP responses and returns the successful response` → **UNVERIFIED** —
- L65 `does not retry caller cancellation` → **UNVERIFIED** —

| `max-thinking.test.ts` | 2 | UNRESOLVED | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/max-thinking.test.ts`:

- L19 `is accepted by CLI and settings` → **UNVERIFIED** —
- L28 `falls back to thinkingXhigh for legacy themes` → **UNVERIFIED** —

| `mcp-command.test.ts` | 8 | RUST | 0/0/8/0/0 |

Cases in `packages/coding-agent/test/mcp-command.test.ts`:

- L39 `lists servers with their state, tools, and errors, and fails while anything is wrong` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L55 `prints JSON for scripts` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L65 `rejects unknown servers and servers without OAuth for login and logout` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L77 `adds stdio servers and passes options after the command through` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L98 `adds HTTP servers and keeps other content of the file` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L151 `rejects invalid add invocations without writing` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L169 `adds and removes project servers` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L185 `removes global servers` → **DIFF** [tests/rpc.rs::custom_mcp_command_replaces_builtin_before_servers_connect](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)

| `mcp-extension.test.ts` | 23 | RUST | 23/0/0/0/0 |

Cases in `packages/coding-agent/test/mcp-extension.test.ts`:

- L49 `merges global and trusted project servers and validates entries` → **REVIEWED** src/mcp/registry/extension_suite.rs::config_merges_global_and_trusted_project_servers
- L84 `rejects server names that differ only in - and _` → **REVIEWED** src/mcp/registry/extension_suite.rs::config_rejects_server_names_differing_only_in_dash_and_underscore
- L91 `validates exposure and reads autoEnableCodemode with project precedence` → **REVIEWED** src/mcp/registry/extension_suite.rs::config_validates_exposure_and_auto_enable_codemode
- L128 `validates the OAuth callback URL, scope, and client name` → **REVIEWED** src/mcp/registry/extension_suite.rs::config_validates_oauth_callback_url_scope_and_client_name
- L163 `resolves per-tool exposure from exact names, then patterns in order` → **REVIEWED** src/mcp/registry/extension_suite.rs::config_resolves_per_tool_exposure_from_exact_names_then_patterns
- L191 `validates provider auth and accepts it only in the global mcp.json` → **REVIEWED** src/mcp/registry/extension_suite.rs::config_validates_provider_auth_global_only
- L220 `creates provider-safe tool names` → **REVIEWED** src/mcp/registry/extension_suite.rs::tool_names_are_provider_safe
- L233 `converts results, passing the CallToolResult to scripts and flagging errors` → **REVIEWED** src/mcp/registry/extension_suite.rs::tool_result_conversion_preserves_structured_content
- L271 `points resource links to read_mcp_resource and saves binary resources` → **REVIEWED** src/mcp/registry/extension_suite.rs::resource_links_and_binary_resources
- L311 `cuts the middle of model-facing text over 20KB and keeps the full result for scripts` → **REVIEWED** src/mcp/registry/extension_suite.rs::truncation_saves_full_output_and_keeps_images
- L343 `cuts multi-byte text only at character boundaries` → **REVIEWED** src/mcp/registry/extension_suite.rs::multibyte_truncation_uses_character_boundaries
- L415 `starts a new session and retries once when the session expired` → **REVIEWED** src/mcp/registry/extension_suite.rs::session_expiry_recovers_concurrent_calls
- L473 `connects to servers without the tools capability without listing tools` → **REVIEWED** src/mcp/registry/extension_suite.rs::connects_without_tools_capability_without_listing
- L485 `marks a dropped connection and reconnects on the next call` → **REVIEWED** src/mcp/registry/extension_suite.rs::dropped_connection_reconnects_on_next_call
- L501 `retries HTTP connections that fail with a transient error` → **REVIEWED** src/mcp/registry/extension_suite.rs::transient_http_connections_retry_but_permanent_failures_do_not
- L537 `retries resource reads, but not tool calls, after a transient HTTP error` → **REVIEWED** src/mcp/registry/extension_suite.rs::resource_reads_retry_after_transient_http_errors_but_tool_calls_do_not
- L558 `asks OAuth servers that keep rejecting requests for a new sign-in` → **REVIEWED** src/mcp/registry/extension_suite.rs::oauth_rejection_asks_for_sign_in
- L573 `sends the provider token and asks for the provider login when the server rejects it` → **REVIEWED** src/mcp/registry/extension_suite.rs::provider_auth_asks_for_the_provider_login
- L607 `appends server log messages to the log file` → **REVIEWED** src/mcp/registry/extension_suite.rs::server_log_messages_are_appended
- L637 `resolves the OAuth client secret lazily` → **REVIEWED** src/mcp/registry/extension_suite.rs::oauth_client_secret_is_resolved_lazily
- L661 `lists servers with how their tools are reached and the first line of their description` → **REVIEWED** src/mcp/registry/extension_suite.rs::servers_section_lists_reachable_servers
- L676 `shortens descriptions to fit the size limit` → **REVIEWED** src/mcp/registry/extension_suite.rs::servers_section_shortens_descriptions_to_fit
- L684 `leaves out the last servers when their names alone do not fit` → **REVIEWED** src/mcp/registry/extension_suite.rs::servers_section_omits_servers_that_do_not_fit

| `mcp-oauth-refresh.test.ts` | 5 | RUST | 0/0/5/0/0 |

Cases in `packages/coding-agent/test/mcp-oauth-refresh.test.ts`:

- L52 `refreshes once when several processes find the same token rejected` → **DIFF** [tests/terminal.rs::xai_oauth_device_flow_refresh_and_inference](../tests/terminal.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L75 `waits for a running refresh to save the new tokens` → **DIFF** [tests/terminal.rs::xai_oauth_device_flow_refresh_and_inference](../tests/terminal.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L111 `rejects an authorization response from another issuer` → **DIFF** [tests/terminal.rs::xai_oauth_device_flow_refresh_and_inference](../tests/terminal.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L115 `keeps the granted scope when the server asks for more` → **DIFF** [tests/terminal.rs::xai_oauth_device_flow_refresh_and_inference](../tests/terminal.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L155 `uses the configured authorization server metadata URL` → **DIFF** [tests/terminal.rs::xai_oauth_device_flow_refresh_and_inference](../tests/terminal.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)

| `mcp-oauth-store.test.ts` | 3 | RUST | 0/0/3/0/0 |

Cases in `packages/coding-agent/test/mcp-oauth-store.test.ts`:

- L17 `keeps separate credentials for servers sharing a SERVER_URL` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L30 `moves credentials stored by SERVER_URL to the first server that loads them` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L46 `signs out of credentials stored by SERVER_URL` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)

| `mermaid.test.ts` | 8 | UNRESOLVED | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/mermaid.test.ts`:

- L28 `replaces Mermaid code blocks with Unicode diagrams` → **UNVERIFIED** —
- L40 `leaves unsupported and oversized diagrams unchanged` → **UNVERIFIED** —
- L48 `maps semantic spans through the Pi theme` → **UNVERIFIED** —
- L59 `renders incomplete Mermaid blocks during streaming` → **UNVERIFIED** —
- L65 `renders diagrams with class assignments` → **UNVERIFIED** —
- L74 `falls back to the code block with a warning after streaming` → **UNVERIFIED** —
- L90 `summarizes additional partial-render warnings` → **UNVERIFIED** —
- L100 `respects rendering modes and skips thinking blocks` → **UNVERIFIED** —

| `model-catalog-protocol.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/model-catalog-protocol.test.ts`:

- L110 `negotiates the catalog for its version and reaches the OpenRouter API` → **UNVERIFIED** —

| `model-catalog-refresh.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/model-catalog-refresh.test.ts`:

- L23 `shares one runtime refresh between concurrent callers` → **UNVERIFIED** —
- L38 `keeps the shared refresh alive when one caller stops waiting` → **UNVERIFIED** —
- L60 `aborts an abandoned refresh and allows a later refresh to start` → **UNVERIFIED** —

| `model-registry.test.ts` | 87 | RUST | 87/0/0/0/0 |

Cases in `packages/coding-agent/test/model-registry.test.ts`:

- L95 `overriding baseUrl keeps all built-in models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L108 `overriding baseUrl changes URL on all built-in models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L122 `overriding headers resolves at request time` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L141 `headers-only override resolves at request time` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L163 `unconfigured compatibility auth includes static model headers` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L177 `baseUrl-only override does not affect other providers` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L190 `can mix baseUrl override and models merge` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L215 `refresh() picks up baseUrl override changes` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L234 `built-in provider custom models inherit api and baseUrl without explicit fields` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L259 `non-built-in provider custom models still require baseUrl` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L278 `reports every provider composition error` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L291 `custom provider with same name as built-in merges with built-in models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L304 `custom model with same id replaces built-in model by id` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L321 `custom provider with same name as built-in does not affect other built-in providers` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L332 `provider-level baseUrl applies to both built-in and custom models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L345 `provider-level compat applies to custom models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L375 `model-level compat overrides provider-level compat for custom models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L409 `provider-level compat applies to built-in models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L430 `model schema accepts thinkingLevelMap and compat schema accepts supportsStrictMode and cacheControlFormat` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L467 `compat schema accepts chat template thinking configuration` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L523 `compat schema accepts Anthropic eager tool input streaming flag` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L552 `compat schema accepts long cache retention flag` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L581 `model-level baseUrl overrides provider-level baseUrl for custom models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L618 `modelOverrides still apply when provider also defines models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L652 `refresh() reloads merged custom models from disk` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L671 `removing custom models from models.json keeps built-in provider models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L689 `model override applies to a single built-in model` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L711 `Anthropic model override replaces allowed fallback metadata` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L741 `empty allowed fallback model override disables server-side fallback` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L757 `custom model and model override carry sampling params` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L790 `custom model and model override carry prompt cache lifetimes` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L819 `model override deep-merges image resize limits` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L866 `model override with compat.openRouterRouting` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L887 `supportsFinishReason can be configured at provider and model levels` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L907 `model override deep merges compat settings` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L929 `multiple model overrides on same provider` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L955 `model override combined with baseUrl override` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L981 `model override for non-existent model ID is ignored` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1001 `model override can change cost fields partially` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1022 `model override can add headers at request time` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1045 `refresh() picks up model override changes` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1078 `removing model override restores built-in values` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1107 `getProviderDisplayName resolves registered, OAuth, built-in, and fallback names` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1158 `modelOverrides apply to dynamically registered provider models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1215 `stored API key env propagates to request auth and resolves headers` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1253 `registerProvider treats uppercase apiKey and headers as literals` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1306 `failed registerProvider does not persist invalid streamSimple config` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1320 `failed registerProvider does not remove existing provider models` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1365 `unregisterProvider removes the runtime OAuth overlay without mutating global state` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1388 `streamSimple overlays do not mutate the global compat API registry` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1419 `baseUrl-only override keeps built-in provider models after refresh` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1430 `models-only override replaces built-in provider models after refresh` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1443 `models plus baseUrl override replaces built-in provider models after refresh` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1457 `models-only custom provider registration survives refresh` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1472 `baseUrl-only override keeps custom provider models after refresh` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1493 `headers-only override keeps custom provider models after refresh` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1535 `apiKey with ! prefix executes command and uses stdout` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1546 `apiKey with ! prefix trims whitespace from command output` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1557 `apiKey with ! prefix handles multiline output (uses trimmed result)` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1568 `apiKey with ! prefix returns undefined on command failure` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1579 `apiKey with ! prefix returns undefined on nonexistent command` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1590 `apiKey with ! prefix returns undefined on empty output` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1601 `apiKey with $ prefix resolves to env value` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1623 `apiKey with braced env syntax resolves to env value` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1646 `apiKey interpolates braced env references inside literals` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1678 `apiKey with $$ prefix escapes a leading dollar` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1689 `apiKey with $! escapes a literal bang and still interpolates later env refs` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1711 `plain apiKey is used directly even when it matches an env var` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1733 `apiKey as literal value is used directly when not an env var` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1747 `apiKey command can use shell features like pipes` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1759 `command is executed on every provider lookup` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1778 `commands are re-executed across registry instances` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1798 `different commands resolve independently` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1813 `failed commands are retried` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1834 `provider auth status reports apiKey environment variables from models.json` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1861 `provider auth status reports interpolated apiKey environment variables` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1896 `provider auth status reports non-env apiKey values from models.json as a config key` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1909 `missing explicit env apiKey keeps provider unavailable` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1932 `provider auth status reports command apiKey values from models.json without executing them` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1950 `environment variables are not cached (changes are picked up)` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1979 `getAvailable does not execute command-backed apiKey resolution` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L1997 `getAvailable filters GitHub Copilot OAuth models to account picker availability` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L2019 `getApiKeyAndHeaders resolves authHeader on every request` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L2052 `getApiKeyAndHeaders resolves configured auth exactly once` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L2076 `stored credentials bypass lower-priority configured auth commands` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L2092 `getApiKeyAndHeaders preserves the legacy missing-key authHeader error` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case
- L2108 `getApiKeyAndHeaders returns an error for failed authHeader resolution` → **REVIEWED** tests/reference/model-registry-public-suite.py::run_case

| `model-resolver.test.ts` | 51 | PARTIAL | 47/0/0/0/4 |

Cases in `packages/coding-agent/test/model-resolver.test.ts`:

- L84 `exact match returns model with undefined thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L91 `partial match returns best model with undefined thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L98 `no match returns undefined model and thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L107 `sonnet:high returns sonnet with high thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L114 `gpt-4o:medium returns gpt-4o with medium thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L121 `all valid thinking levels work` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L132 `sonnet:random returns sonnet with undefined thinking level and warning` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L140 `gpt-4o:invalid returns gpt-4o with undefined thinking level and warning` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L149 `qwen3-coder:exacto matches the model with undefined thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L156 `openrouter/qwen/qwen3-coder:exacto matches with provider prefix` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L164 `qwen3-coder:exacto:high matches model with high thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L171 `openrouter/qwen/qwen3-coder:exacto:high matches with provider and thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L179 `gpt-4o:extended matches the extended model with undefined thinking level` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L188 `qwen3-coder:exacto:random returns model with undefined thinking level and warning` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L196 `qwen3-coder:exacto:high:random returns model with undefined thinking level and warning` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L206 `empty pattern matches via partial matching` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L213 `pattern ending with colon treats empty suffix as invalid` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L224 `returns scoped models and structured diagnostics without writing console warnings` → **UNVERIFIED** —
- L256 `resolveModelScope preserves CLI warning output` → **REVIEWED** tests/reference/model-resolver-parity.py::compare_executables
- L273 `resolves bracketed model ids as exact references before glob matching` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L296 `resolves bracketed model ids with thinking levels as exact references before glob matching` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L322 `resolves --model provider/id without --provider` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L337 `resolves fuzzy patterns within an explicit provider` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L353 `supports --model <pattern>:<thinking> (without explicit --thinking)` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L368 `prefers exact model id match over provider inference (OpenRouter-style ids)` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L383 `does not strip invalid :suffix as thinking level in --model (treat as raw id)` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L399 `allows custom model ids for explicit providers without double prefixing` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L415 `returns a clear error when there are no models` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L430 `prefers the sole authenticated provider for an ambiguous bare exact model id` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L458 `requires an explicit provider for an ambiguous bare exact model id without a unique authenticated provider` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L488 `prefers provider/model split over gateway model with matching id` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L530 `prefers an authenticated exact raw model id over an unauthenticated inferred provider` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L570 `resolves provider-prefixed fuzzy patterns (openrouter/qwen -> openrouter model)` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L603 `strips :thinking suffix from custom model id in fallback path` → **REVIEWED** tests/reference/model-resolver-parity.py::compare_executables
- L621 `custom model without thinking suffix works normally in fallback path` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L637 `all valid thinking levels work in fallback path` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L654 `invalid thinking suffix on custom model is treated as part of model id` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L671 `explicit --provider with custom model:thinking strips suffix correctly` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L688 `with explicit --thinking, :suffix is kept as part of model id` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L709 `openai defaults track current models` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L714 `zai, minimax, cerebras, and ant-ling defaults track current models` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L723 `built-in chat providers have defaults in their generated catalogs` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L738 `ai-gateway default tracks current model` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L742 `xai default tracks current model` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L746 `qwen token plan individual default tracks current model` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L750 `findInitialModel accepts explicit provider custom model ids` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L767 `findInitialModel selects ai-gateway default when available` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L795 `findInitialModel ignores an unauthenticated saved default` → **REVIEWED** src/model_resolver_cases.rs::model_resolver_cases_match_pi_1_0_0
- L878 `adds a persisted default to an existing scoped model list` → **UNVERIFIED** —
- L898 `does not create a scoped model list when all models are available` → **UNVERIFIED** —
- L907 `keeps session-only model changes out of scope` → **UNVERIFIED** —

| `model-runtime-auth-options.test.ts` | 11 | RUST | 0/0/0/0/11 |

Cases in `packages/coding-agent/test/model-runtime-auth-options.test.ts`:

- L36 `accepts a pi-ai CredentialStore` → **UNVERIFIED** —
- L44 `scopes provider availability reads and records refresh failures` → **UNVERIFIED** —
- L73 `projects provider-owned methods, names, and status` → **UNVERIFIED** —
- L108 `attaches the provider's active auth status to every method option` → **UNVERIFIED** —
- L126 `distinguishes subscription OAuth from generic OAuth sign-in` → **UNVERIFIED** —
- L159 `constructs an API key method for an extension API-key provider` → **UNVERIFIED** —
- L179 `resolves configured auth from request-scoped environment overrides` → **UNVERIFIED** —
- L196 `lets an explicit Authorization header override authHeader case-insensitively` → **UNVERIFIED** —
- L218 `transforms fully assembled headers once without forwarding the transform` → **UNVERIFIED** —
- L266 `forwards cancellation to extension OAuth refresh` → **UNVERIFIED** —
- L302 `does not fabricate an API key method for an extension OAuth-only provider` → **UNVERIFIED** —

| `model-runtime-classifiers.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/model-runtime-classifiers.test.ts`:

- L18 `lists Jev separately and classifies with runtime-resolved auth` → **UNVERIFIED** —

| `model-runtime-cloudflare-compat.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/model-runtime-cloudflare-compat.test.ts`:

- L50 `materializes the Cloudflare endpoint through ModelRuntime streaming` → **UNVERIFIED** —
- L65 `materializes the Cloudflare endpoint after extension-style auth resolution` → **UNVERIFIED** —

| `model-runtime-credential-sync.test.ts` | 10 | RUST | 0/0/0/0/10 |

Cases in `packages/coding-agent/test/model-runtime-credential-sync.test.ts`:

- L63 `publishes locally consistent availability before login and logout resolve` → **UNVERIFIED** —
- L78 `orders same-provider credential operations through local synchronization` → **UNVERIFIED** —
- L111 `allows different providers to run credential flows concurrently` → **UNVERIFIED** —
- L152 `does not wait for unrelated provider availability during local synchronization` → **UNVERIFIED** —
- L174 `reports cancellation that occurs during provider-scoped availability` → **UNVERIFIED** —
- L205 `does not run network refresh inside the credential operation chain` → **UNVERIFIED** —
- L220 `keeps provider-scoped refreshes from superseding unrelated providers` → **UNVERIFIED** —
- L255 `waits for a committed credential mutation to settle before reporting cancellation` → **UNVERIFIED** —
- L312 `reports a typed error when cancellation interrupts post-commit synchronization` → **UNVERIFIED** —
- L352 `reports committed credentials when local synchronization fails` → **UNVERIFIED** —

| `model-runtime-images.test.ts` | 7 | PARTIAL | 0/0/0/0/7 |

Cases in `packages/coding-agent/test/model-runtime-images.test.ts`:

- L93 `lists built-in OpenRouter image models separately from chat models` → **UNVERIFIED** —
- L107 `extension model lists replace undeclared models of every operation` → **UNVERIFIED** —
- L143 `registers extension image and classifier models with their implementations` → **UNVERIFIED** —
- L187 `generates images through a native provider with runtime-resolved auth` → **UNVERIFIED** —
- L238 `rejects image models at every chat entry point before provider dispatch` → **UNVERIFIED** —
- L286 `keeps image generation on a built-in provider composed with models.json overrides` → **UNVERIFIED** —
- L314 `does not add image generation or classification to composed chat-only providers` → **UNVERIFIED** —

| `model-runtime-modify-models-compat.test.ts` | 6 | RUST | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/model-runtime-modify-models-compat.test.ts`:

- L33 `registers native pi-ai providers with their auth implementation` → **UNVERIFIED** —
- L95 `marks a native provider with a stored credential as configured when it registers` → **UNVERIFIED** —
- L138 `preserves native deferred methods through provider overlays` → **UNVERIFIED** —
- L262 `applies models.json overrides above native providers` → **UNVERIFIED** —
- L313 `publishes refreshModels results without forcing ModelsStore persistence` → **UNVERIFIED** —
- L339 `applies legacy OAuth modifyModels after async credential initialization` → **UNVERIFIED** —

| `model-selector.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/model-selector.test.ts`:

- L29 `keeps the current model marked while browsing` → **UNVERIFIED** —
- L59 `uses the configured save binding` → **UNVERIFIED** —
- L82 `lists every catalog that failed to refresh` → **UNVERIFIED** —

| `models-store.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/models-store.test.ts`:

- L40 `persists provider catalogs without replacing unrelated providers` → **UNVERIFIED** —
- L67 `coalesces file reloads across concurrent readers and interleaved storage instances` → **UNVERIFIED** —
- L105 `keeps a coalesced reload alive while another reader is still waiting` → **UNVERIFIED** —
- L130 `cancels a catalog write waiting for a held file lock without writing later` → **UNVERIFIED** —

| `nested-tool-calls.test.ts` | 6 | RUST | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/nested-tool-calls.test.ts`:

- L54 `assigns ids below the caller, emits events with the parent id, and records the calls` → **UNVERIFIED** —
- L100 `records calls of nested tools on the model-issued call` → **UNVERIFIED** —
- L128 `sums the usage of nested results at every depth` → **UNVERIFIED** —
- L164 `serializes concurrent calls to sequential tools` → **UNVERIFIED** —
- L198 `omits oversized arguments and drops calls beyond the limit` → **UNVERIFIED** —
- L222 `caps the total argument size and marks unfinished calls incomplete` → **UNVERIFIED** —

| `oauth-selector.test.ts` | 6 | PARTIAL | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/oauth-selector.test.ts`:

- L18 `projects provider-owned auth options without provider-specific filtering` → **UNVERIFIED** —
- L74 `renders an option without compiled auth status as not configured` → **UNVERIFIED** —
- L87 `shows OAuth auth distinctly in the API key selector` → **UNVERIFIED** —
- L99 `shows environment API key auth as configured` → **UNVERIFIED** —
- L112 `shows models.json API key auth as configured` → **UNVERIFIED** —
- L130 `shows models.json command auth as configured` → **UNVERIFIED** —

| `package-command-paths.test.ts` | 33 | RUST | 19/0/0/0/14 |

Cases in `packages/coding-agent/test/package-command-paths.test.ts`:

- L191 `should persist global relative local package paths relative to settings.json` → **REVIEWED** tests/reference/package-command-paths.py::main
- L205 `should remove local packages using a path with a trailing slash` → **REVIEWED** tests/reference/package-command-paths.py::main
- L218 `skips untrusted project package settings` → **REVIEWED** tests/reference/package-command-paths.py::main
- L234 `uses remembered project trust for list` → **REVIEWED** tests/reference/package-command-paths.py::main
- L253 `overrides remembered trust for list with --no-approve` → **REVIEWED** tests/reference/package-command-paths.py::main
- L271 `approves project trust for list with --approve` → **REVIEWED** tests/reference/package-command-paths.py::main
- L289 `uses default project trust for list` → **REVIEWED** tests/reference/package-command-paths.py::main
- L308 `uses project_trust extensions for package commands` → **UNVERIFIED** —
- L334 `does not prompt or ask extensions for project trust during update` → **REVIEWED** tests/reference/package-command-paths.py::main
- L372 `uses saved project trust during update` → **REVIEWED** tests/reference/package-command-paths.py::main
- L397 `lets trust.json override default project trust` → **REVIEWED** tests/reference/package-command-paths.py::main
- L416 `blocks local package changes when project is untrusted` → **REVIEWED** tests/reference/package-command-paths.py::main
- L432 `allows local package install to initialize fresh project settings` → **REVIEWED** tests/reference/package-command-paths.py::main
- L443 `shows install subcommand help` → **REVIEWED** tests/reference/package-command-paths.py::main
- L461 `refreshes only model catalogs with update --models` → **REVIEWED** tests/fixtures/update_models.py::update --models
- L485 `rejects update --models combined with another update target` → **REVIEWED** tests/reference/package-command-paths.py::main
- L498 `cycles project package overrides in config local mode` → **REVIEWED** tests/reference/package-command-paths-config.py::cycles project package overrides in config local mode
- L529 `toggles built-in extensions in config global mode` → **UNVERIFIED** —
- L559 `cycles project built-in extension overrides in config local mode` → **UNVERIFIED** —
- L590 `shows a friendly error for unknown install options` → **REVIEWED** tests/reference/package-command-paths.py::main
- L605 `shows a friendly error for missing install source` → **REVIEWED** tests/reference/package-command-paths.py::main
- L621 `allows explicit self-update checks when automatic version checks are disabled` → **UNVERIFIED** —
- L647 `retries a transient self-update version check` → **UNVERIFIED** —
- L671 `updates installer-managed Pi through a staged immutable release` → **UNVERIFIED** —
- L700 `rejects a concurrent managed update` → **UNVERIFIED** —
- L723 `rejects forced managed reinstalls` → **UNVERIFIED** —
- L740 `keeps the managed release active when its update fails` → **UNVERIFIED** —
- L757 `keeps npm self-updates non-managed when the managed environment is inherited` → **UNVERIFIED** —
- L817 `uses the current package name when the update check omits packageName` → **UNVERIFIED** —
- L863 `installs the active package name from the update check during self-update` → **UNVERIFIED** —
- L914 `prints a pnpm metadata hint when self-update fails` → **UNVERIFIED** —
- L958 `fails self-update when renamed npm package installation fails` → **UNVERIFIED** —
- L1014 `suggests the configured source when update input omits the npm prefix` → **REVIEWED** tests/reference/package-command-paths.py::main

| `package-distribution.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/package-distribution.test.ts`:

- L20 `uses the bundle for executables and modular output for libraries` → **UNVERIFIED** —
- L28 `keeps experimental exports source-only` → **UNVERIFIED** —

| `package-manager-ssh.test.ts` | 8 | PARTIAL | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/package-manager-ssh.test.ts`:

- L33 `should parse https:// URL` → **UNVERIFIED** —
- L40 `should parse ssh:// URL` → **UNVERIFIED** —
- L50 `should parse git@host:path format` → **UNVERIFIED** —
- L59 `should parse host/path shorthand` → **UNVERIFIED** —
- L66 `should parse shorthand with ref` → **UNVERIFIED** —
- L75 `should treat git@host:path as local without git: prefix` → **UNVERIFIED** —
- L80 `should treat host/path shorthand as local without git: prefix` → **UNVERIFIED** —
- L87 `should normalize protocol and shorthand-prefixed URLs to same identity` → **UNVERIFIED** —

| `package-manager.test.ts` | 127 | PARTIAL | 127/0/0/0/0 |

Cases in `packages/coding-agent/test/package-manager.test.ts`:

- L106 `should return no package-sourced paths when no sources configured` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L116 `should resolve local extension paths from settings` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L127 `should resolve built-in extensions with user exclusions and project overrides` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L156 `should resolve skill paths from settings` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L176 `should auto-discover root markdown skills from .pi skill dirs` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L192 `should resolve project paths relative to .pi` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L204 `should auto-discover user prompts with overrides` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L216 `should resolve symlinked user and project resources once` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L284 `should auto-discover project prompts with overrides` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L296 `should resolve directory with package.json pi.extensions in extensions setting` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L332 `should use the agent dir as baseDir for user .pi/agent skills` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L345 `should use the project .pi dir as baseDir for project .pi skills` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L359 `should use ~/.agents as baseDir for user .agents skills` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L384 `should use each project .agents dir as baseDir for project .agents skills` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L420 `should scan .agents/skills from cwd up to git repo root` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L450 `should scan .agents/skills up to filesystem root when not in a git repo` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L474 `should ignore root markdown files in .agents/skills but discover nested markdown skills` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L502 `should keep ~/.agents/skills user-scoped when cwd is under home in a non-git directory` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L538 `should dedupe user skill entries when ~/.pi/agent/skills is a symlink to ~/.agents/skills` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L569 `should respect .gitignore in skill directories` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L589 `should not apply parent .gitignore to .pi auto-discovery` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L603 `should resolve local paths` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L611 `should handle directories with pi manifest` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L640 `should keep pi manifest entries with leading tilde package-relative` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L674 `should handle directories with auto-discovery layout` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L686 `should stop recursing when a package skill directory contains SKILL.md` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L701 `should emit progress events` → **REVIEWED** tests/reference/package-manager-sdk.py::progressLocal
- L717 `should preserve argv entries containing spaces` → **REVIEWED** tests/reference/package-manager-cli.py::space_install/space_calls ... install through an executable and managed root containing spaces preserves each argv entry and completes the install
- L733 `should use npmCommand argv for npm installs` → **REVIEWED** tests/reference/package-manager-cli.py::npm_install/argv_calls ... npm install reaches the wrapped command as mise exec node@20 -- npm install @scope/pkg --prefix <agent>/npm --legacy-peer-deps
- L764 `should pass legacy peer deps when uninstalling npm packages` → **REVIEWED** tests/reference/package-manager-cli.py::npm_remove/argv_calls ... npm uninstall receives --legacy-peer-deps and both CLIs persist identical settings
- L777 `should use bun --cwd for npm package installs` → **REVIEWED** tests/reference/package-manager-cli.py::bun_install/argv_calls ... bun install receives --cwd <agent>/npm --omit=peer through the configured npmCommand
- L798 `should install git package dependencies without auto-installing peers` → **REVIEWED** tests/reference/package-manager-cli.py::git_dep_failure ... a real clone is created, npm install --omit=dev --legacy-peer-deps is attempted in the checkout, and a failed install exits 1 with the checkout pruned
- L818 `should remove a newly created checkout when git clone fails` → **REVIEWED** tests/reference/package-manager-cli.py::git_clone_failure ... a failed clone exits 1 and removes the checkout, host directory and empty parents; only git/.gitignore remains
- L834 `should remove a newly cloned checkout when dependency installation fails` → **REVIEWED** tests/reference/package-manager-cli.py::git_dep_failure ... a failed dependency install removes the cloned checkout and prunes the empty host directory
- L854 `should reconcile an existing git checkout to a pinned ref during install` → **REVIEWED** tests/reference/package-manager-cli.py::git_reconcile ... pinned installs v1 then v2 reconcile the same checkout; settings and checkout contents match after both commands
- L884 `should reconcile an existing git checkout to its update target when installing without a ref` → **REVIEWED** tests/reference/package-manager-cli.py::git_reconcile/git_unpinned_fetch ... install without a ref fetches origin/main, resets the checkout, removes untracked files and package-lock.json, and persists the unpinned source
- L916 `should prefer the package manager after a separator over the outer executable` → **REVIEWED** src/upstream_test_adapter.rs::gitDependencyArgs -> src/packages/transport.rs::upstream_git_dependency_args -> dependency_args + Npm::new; src/upstream_test_adapter.rs::packageManagerName -> src/packages/transport.rs::upstream_package_manager -> Npm::new
- L938 `should detect pnpm through a corepack wrapper without a separator` → **REVIEWED** tests/reference/package-manager-cli.py::corepack_install/argv_calls ... corepack pnpm install is invoked with the managed prefix and the pnpm peer-build config flags
- L977 `should disable peer installation for git package dependencies with bun` → **REVIEWED** tests/reference/package-manager-cli.py::git_dep_bun ... a git dependency install runs bun install --omit=dev --omit=peer in the checkout
- L1006 `should update git package dependencies without auto-installing peers` → **REVIEWED** tests/reference/package-manager-cli.py::repair_update ... update repairs missing git dependencies with npm install --omit=dev --legacy-peer-deps and preserves untracked files
- L1035 `should repair missing git package dependencies when the checkout is already current` → **REVIEWED** tests/reference/package-manager-cli.py::repair_update ... a current checkout with missing node_modules is repaired by npm install without a clean, preserving untracked files
- L1063 `should repair deleted git package dependencies when cleaning fails` → **REVIEWED** tests/reference/package-manager-cli.py::cleanfail_update ... git clean fails inside the checkout, the command reports the failure, and the dependency repair still runs
- L1096 `should disable peer installation through wrapped pnpm when updating git dependencies` → **REVIEWED** tests/reference/package-manager-cli.py::update_git_dep_pnpm ... a wrapped mise/pnpm update runs pnpm install --prod with all three peer/build safety flags from the checkout
- L1146 `should use npmCommand argv for npm root lookup and invalidate cached root when npmCommand changes` → **REVIEWED** tests/reference/package-manager-sdk.py::npmRootCache
- L1185 `should install user npm packages into the pi-managed npm root` → **REVIEWED** tests/reference/package-manager-cli.py::npm_lifecycle/npm_lifecycle_settings ... install npm:example creates <agent>/npm/node_modules/example and list reports that managed path; subsequent lifecycle outputs and settings match
- L1232 `should load legacy pnpm global package paths from pnpm list output` → **REVIEWED** tests/reference/package-manager-cli.py::legacy_list/legacy_rpc ... pnpm list -g --depth 0 --json supplies the legacy global path, list reports it, and RPC loads the legacy extension
- L1275 `should resolve wrapped pnpm global package paths from pnpm list output` → **REVIEWED** tests/reference/package-manager-cli.py::legacy_wrapped ... the wrapped mise/pnpm command resolves the same legacy global path from pnpm list output
- L1301 `should ignore malformed legacy pnpm global package lists` → **REVIEWED** tests/reference/package-manager-cli.py::legacy_malformed/legacy_malformed_calls ... a malformed pnpm list yields a package without a path and no fallback pnpm root -g call
- L1318 `should emit progress events on install attempt` → **REVIEWED** tests/reference/package-manager-sdk.py::installProgress
- L1333 `should recognize github URLs without git: prefix` → **REVIEWED** tests/reference/package-manager-cli.py::github_no_prefix ... https://github.com/example/repo@v1 (rewritten to a local bare repository) is parsed as Git, cloned, and persisted
- L1347 `should parse package source types from docs examples` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1370 `should never parse dot-relative paths as git` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1382 `should reject paths outside git install roots` → **REVIEWED** src/upstream_test_adapter.rs::gitPath -> src/packages/source.rs::upstream_git_path -> Source::git_root + segment validation
- L1401 `should place temporary npm packages under the agent temp extension folder` → **REVIEWED** src/upstream_test_adapter.rs::npmPath -> src/packages/source.rs::upstream_npm_path -> Source::npm_root; src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1421 `should store global local packages relative to agent settings base` → **REVIEWED** src/upstream_test_adapter.rs::editSourceSettings -> src/packages.rs::upstream_edit_source_settings -> Source::parse/identity + settings merge
- L1435 `should store project local packages relative to .pi settings base` → **REVIEWED** src/upstream_test_adapter.rs::editSourceSettings -> src/packages.rs::upstream_edit_source_settings -> Source::parse/identity + settings merge
- L1449 `should remove local package entries using equivalent path forms` → **REVIEWED** src/upstream_test_adapter.rs::editSourceSettings -> src/packages.rs::upstream_edit_source_settings -> Source::parse/identity + settings merge
- L1460 `should return false when adding the same git source with the same ref` → **REVIEWED** src/upstream_test_adapter.rs::editSourceSettings -> src/packages.rs::upstream_edit_source_settings -> Source::parse/identity + settings merge
- L1469 `should update the ref when adding the same git source with a different ref` → **REVIEWED** src/upstream_test_adapter.rs::editSourceSettings -> src/packages.rs::upstream_edit_source_settings -> Source::parse/identity + settings merge
- L1477 `should preserve package filters when replacing a package source ref` → **REVIEWED** src/upstream_test_adapter.rs::editSourceSettings -> src/packages.rs::upstream_edit_source_settings -> Source::parse/identity + settings merge
- L1503 `should parse HTTPS GitHub URLs correctly` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1511 `should parse HTTPS URLs with git: prefix` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1518 `should parse HTTPS URLs with ref` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1527 `should parse host/path shorthand only with git: prefix` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1534 `should treat host/path shorthand as local without git: prefix` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1539 `should parse HTTPS URLs with .git suffix` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1546 `should parse GitLab HTTPS URLs` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1553 `should parse Bitbucket HTTPS URLs` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1560 `should parse Codeberg HTTPS URLs` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1567 `should generate correct package identity for protocol and git:-prefixed URLs` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity
- L1580 `should deduplicate git URLs with different supported formats` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity
- L1603 `should handle HTTPS URLs with refs in resolve` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse
- L1615 `should exclude extensions with ! pattern` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1628 `should filter themes with glob patterns` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1643 `should filter prompts with exclusion pattern` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1656 `should filter skills with exclusion pattern` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1676 `should work without patterns (backward compatible)` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1690 `should support glob patterns in manifest extensions` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L1713 `should support glob patterns in manifest skills` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L1740 `should expand positive glob manifest entries before collecting skills` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L1767 `should sort manifest glob matches and use exact entries for dot paths and symlink traversal` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L1823 `should apply user filters on top of manifest filters (not replace)` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1861 `should exclude extensions from package with ! pattern` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1884 `should filter themes from package` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1905 `should combine include and exclude patterns` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1928 `should work with direct paths (no patterns)` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1949 `should resolve autoload-disabled project package entries as deltas over global packages` → **REVIEWED** src/upstream_test_adapter.rs::npmRoot -> src/packages/source.rs::upstream_npm_root -> Source::npm_root; src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity; src/upstream_test_adapter.rs::packageManagerName -> src/packages/transport.rs::upstream_package_manager -> Npm::new; src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1975 `should resolve autoload-disabled package entries as positive-only without a global package` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity; src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L1995 `should force-include extensions with + pattern after exclusion` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2011 `should force-include overrides exclude in package filters` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2034 `should force-include multiple resources` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2059 `should force-include after specific exclusion` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2073 `should handle force-include in manifest patterns` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L2095 `should force-include themes` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2110 `should force-include prompts` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2127 `should force-exclude top-level resources` → **REVIEWED** src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2140 `should force-exclude in package filters` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2163 `should dedupe same local package in global and project (project wins)` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2185 `should keep both if different packages` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolve -> src/resources.rs::Resources::upstream_new + src/package_resources.rs::list + src/resource_paths.rs::top_level_roots
- L2201 `should dedupe SSH and HTTPS URLs for same repo` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity
- L2215 `should dedupe SSH and HTTPS with refs` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity
- L2228 `should dedupe SSH URL with ssh:// protocol and git@ format` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity
- L2241 `should dedupe all supported URL formats for same repo` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity
- L2260 `should keep different repos separate (HTTPS vs SSH)` → **REVIEWED** src/upstream_test_adapter.rs::packageIdentity -> src/packages/source.rs::Source::identity
- L2275 `should only load index.ts from subdirectories, not helper modules` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L2305 `should respect package.json pi.extensions manifest in subdirectories` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L2330 `should handle mixed top-level files and subdirectories` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L2359 `should skip subdirectories without index.ts or manifest` → **REVIEWED** src/upstream_test_adapter.rs::parseSource -> src/packages/source.rs::Source::parse; src/upstream_test_adapter.rs::resolveExtensionSources -> src/package_resources.rs::upstream_sources -> discover
- L2379 `should update npm range packages using the configured spec` → **REVIEWED** tests/reference/package-manager-cli.py::npm_updates ... a configured npm range is looked up through npm view and the same spec upgrades the installed package from 1.0.0 to the registry latest
- L2404 `should skip project npm update when installed version matches latest` → **REVIEWED** tests/reference/package-manager-cli.py::project_skip_update ... a project npm:example@^1.0.0 install at 1.3.1 invokes npm view but makes no install call when the registry version matches
- L2425 `should skip npm updates when the installed version is newer than the registry version` → **REVIEWED** tests/reference/package-manager-cli.py::skip_update/skip_calls ... an installed 2.0.0 package newer than the registry 1.0.0 is not installed again; npm view is still called through the configured argv
- L2444 `should migrate legacy user npm installs into the managed npm root during update` → **REVIEWED** tests/reference/package-manager-cli.py::legacy_migrate ... update resolves the legacy pnpm install, runs pnpm install legacy-pkg@latest --prefix <agent>/npm, and leaves the managed package at 2.0.0
- L2482 `should batch npm updates per scope and run git updates in parallel while skipping pinned npm and current packages` → **REVIEWED** tests/reference/package-manager-sdk.py::batchUpdate
- L2603 `should suggest npm source prefixes for update lookups` → **REVIEWED** tests/reference/package-manager-cli.py::suggest_npm ... update example exits 1 with the official No matching package + Did you mean npm:example? message
- L2611 `should suggest git source prefixes for update lookups` → **REVIEWED** tests/reference/package-manager-cli.py::suggest_git ... update github.com/example/repo exits 1 with the official Did you mean git:github.com/example/repo? message
- L2619 `should skip installing missing package sources when offline` → **REVIEWED** tests/reference/package-manager-cli.py::offline_resolve/offline_calls ... PI_OFFLINE=1 with missing npm and Git sources starts normally, loads no package resources, and makes no npm/pnpm calls
- L2631 `should skip refreshing temporary git sources when offline` → **REVIEWED** tests/reference/package-manager-cli.py::temp_git_offline ... a pre-populated temporary checkout is loaded under PI_OFFLINE with no git invocation
- L2648 `should load a new checkout when a pinned temporary git source changes ref` → **REVIEWED** tests/reference/package-manager-cli.py::temp_git_ref_change ... an old v1 temporary checkout is left in place; @v2 creates a different per-ref checkout and loads its temp-new command
- L2676 `should not run npm view during resolve for installed unpinned packages` → **REVIEWED** tests/reference/package-manager-cli.py::resolve_no_view ... RPC resolution of an installed unpinned npm package loads its extension without any npm view call
- L2691 `should reinstall pinned npm packages when installed version does not match` → **REVIEWED** tests/reference/package-manager-cli.py::pinned_install_reinstall ... a stale 0.9.0 npm install with source npm:ex@1.0.0 is reinstalled by an explicit install and list reloads 1.0.0
- L2705 `should not check package updates when offline` → **REVIEWED** tests/reference/package-manager-cli.py::offline_update/offline_calls ... PI_OFFLINE=1 update --extensions succeeds with Updated packages and makes no npm view or install calls
- L2714 `should report updates for installed unpinned npm packages` → **REVIEWED** tests/reference/package-manager-sdk.py::availableUpdates
- L2733 `should not report npm updates when the installed version is newer than the registry version` → **REVIEWED** tests/reference/package-manager-sdk.py::newerOnly
- L2745 `should skip pinned packages when checking for updates` → **REVIEWED** tests/reference/package-manager-sdk.py::pinnedOnly
- L2764 `should use npm view to fetch latest version` → **REVIEWED** tests/reference/package-manager-cli.py::skip_update/skip_calls ... update obtains the registry version through npm view <name> version --json before deciding the installed package is current
- L2777 `should use npmCommand argv for npm update checks` → **REVIEWED** tests/reference/package-manager-cli.py::skip_calls ... update checks use the configured npmCommand argv verbatim, including the wrapper executable path and npm view arguments
- L2798 `should wait for close before resolving captured stdout` → **REVIEWED** tests/reference/package-manager-sdk.py::outputClosure

| `path-utils.test.ts` | 13 | PARTIAL | 13/0/0/0/0 |

Cases in `packages/coding-agent/test/path-utils.test.ts`:

- L9 `should expand ~ to home directory` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L14 `should expand ~/path to home directory` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L19 `should keep tilde-prefixed filenames literal` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L24 `should normalize Unicode spaces` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L33 `should resolve absolute paths as-is` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L39 `should resolve relative paths against cwd` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L44 `should resolve tilde-prefixed filenames against cwd` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L71 `should resolve existing file path` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L79 `should handle NFC vs NFD Unicode normalization (macOS filenames with accents)` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L107 `should handle curly quotes vs straight quotes (macOS filenames)` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L127 `should handle combined NFC + curly quote (French macOS screenshots)` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L144 `should handle macOS screenshot AM/PM variant with narrow no-break space` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories
- L159 `should handle macOS screenshot lowercase am/pm variant (en_AU locale)` → **REVIEWED** tests/reference/tool-path-suite.py::native_calls and public tool factories

| `paths.test.ts` | 21 | PARTIAL | 0/0/0/0/21 |
| `pi-user-agent.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/pi-user-agent.test.ts`:

- L5 `formats the user agent expected by pi.dev` → **UNVERIFIED** —

| `plan-mode-extension.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/plan-mode-extension.test.ts`:

- L106 `preserves custom active tools while toggling plan mode` → **UNVERIFIED** —
- L130 `does not prompt when the assistant response contains no plan` → **UNVERIFIED** —
- L140 `queues plan refinement as a follow-up user message` → **UNVERIFIED** —
- L152 `queues plan execution as a follow-up custom message` → **UNVERIFIED** —

| `plan-mode-utils.test.ts` | 33 | UNRESOLVED | 33/0/0/0/0 |

Cases in `packages/coding-agent/test/plan-mode-utils.test.ts`:

- L13 `allows basic read commands` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L22 `allows git read commands` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L29 `allows npm/yarn read commands` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L35 `allows other safe commands` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L45 `blocks file modification commands` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L54 `blocks git write commands` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L62 `blocks package manager installs` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L69 `blocks redirects` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L75 `blocks dangerous commands` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L81 `blocks editors` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L89 `requires command to be in safe list (not just non-destructive)` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L94 `handles commands with leading whitespace` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L102 `removes markdown bold/italic` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L107 `removes markdown code` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L112 `removes leading action words` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L118 `capitalizes first letter` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L122 `truncates long text` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L129 `normalizes whitespace` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L135 `extracts numbered items after Plan: header` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L150 `handles bold Plan header` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L158 `handles parenthesis-style numbering` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L167 `returns empty array without Plan header` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L176 `filters out short items` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L186 `filters out code-like items` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L197 `extracts single DONE marker` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L202 `extracts multiple DONE markers` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L207 `handles case insensitivity` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L212 `returns empty array with no markers` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L217 `ignores malformed markers` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L224 `marks matching items as completed` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L239 `returns count of completed items` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L246 `ignores markers for non-existent steps` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe
- L255 `doesn't double-complete already completed items` → **REVIEWED** [js-sdk-only] tests/reference/plan-mode-suite.py::run_helper_probe

| `powershell-tool.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/powershell-tool.test.ts`:

- L13 `uses process-local execution policy bypass` → **UNVERIFIED** —

| `print-mode.test.ts` | 3 | UNRESOLVED | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/print-mode.test.ts`:

- L94 `emits session_shutdown in text mode` → **UNVERIFIED** —
- L111 `emits session_shutdown in json mode` → **UNVERIFIED** —
- L126 `emits session_shutdown and returns non-zero on assistant error` → **UNVERIFIED** —

| `prompt-templates.test.ts` | 93 | RUST | 93/0/0/0/0 |

Cases in `packages/coding-agent/test/prompt-templates.test.ts`:

- L28 `should replace $ARGUMENTS with all args joined` → **REVIEWED** src/templates.rs::upstream_template_examples
- L32 `should replace $@ with all args joined` → **REVIEWED** src/templates.rs::upstream_template_examples
- L36 `should replace $@ and $ARGUMENTS identically` → **REVIEWED** src/templates.rs::upstream_template_examples
- L42 `should NOT recursively substitute patterns in argument values` → **REVIEWED** src/templates.rs::upstream_template_examples
- L48 `should support mixed $1, $2, and $ARGUMENTS` → **REVIEWED** src/templates.rs::upstream_template_examples
- L52 `should support mixed $1, $2, and $@` → **REVIEWED** src/templates.rs::upstream_template_examples
- L56 `should handle empty arguments array with $ARGUMENTS` → **REVIEWED** src/templates.rs::upstream_template_examples
- L60 `should handle empty arguments array with $@` → **REVIEWED** src/templates.rs::upstream_template_examples
- L64 `should handle empty arguments array with $1` → **REVIEWED** src/templates.rs::upstream_template_examples
- L68 `should handle multiple occurrences of $ARGUMENTS` → **REVIEWED** src/templates.rs::upstream_template_examples
- L72 `should handle multiple occurrences of $@` → **REVIEWED** src/templates.rs::upstream_template_examples
- L76 `should handle mixed occurrences of $@ and $ARGUMENTS` → **REVIEWED** src/templates.rs::upstream_template_examples
- L80 `should handle special characters in arguments` → **REVIEWED** src/templates.rs::upstream_template_examples
- L85 `should handle out-of-range numbered placeholders` → **REVIEWED** src/templates.rs::upstream_template_examples
- L90 `should handle unicode characters` → **REVIEWED** src/templates.rs::upstream_template_examples
- L94 `should preserve newlines and tabs in argument values` → **REVIEWED** src/templates.rs::upstream_template_examples
- L98 `should handle consecutive dollar patterns` → **REVIEWED** src/templates.rs::upstream_template_examples
- L102 `should handle quoted arguments with spaces` → **REVIEWED** src/templates.rs::upstream_template_examples
- L106 `should handle single argument with $ARGUMENTS` → **REVIEWED** src/templates.rs::upstream_template_examples
- L110 `should handle single argument with $@` → **REVIEWED** src/templates.rs::upstream_template_examples
- L114 `should handle $0 (zero index)` → **REVIEWED** src/templates.rs::upstream_template_examples
- L118 `should handle decimal number in pattern (only integer part matches)` → **REVIEWED** src/templates.rs::upstream_template_examples
- L122 `should handle $ARGUMENTS as part of word` → **REVIEWED** src/templates.rs::upstream_template_examples
- L126 `should handle $@ as part of word` → **REVIEWED** src/templates.rs::upstream_template_examples
- L130 `should handle empty arguments in middle of list` → **REVIEWED** src/templates.rs::upstream_template_examples
- L134 `should handle trailing and leading spaces in arguments` → **REVIEWED** src/templates.rs::upstream_template_examples
- L138 `should handle argument containing pattern partially` → **REVIEWED** src/templates.rs::upstream_template_examples
- L142 `should handle non-matching patterns` → **REVIEWED** src/templates.rs::upstream_template_examples
- L146 `should handle case variations (case-sensitive)` → **REVIEWED** src/templates.rs::upstream_template_examples
- L150 `should handle both syntaxes in same command with same result` → **REVIEWED** src/templates.rs::upstream_template_examples
- L158 `should handle very long argument lists` → **REVIEWED** src/templates.rs::upstream_template_examples
- L164 `should handle numbered placeholders with single digit` → **REVIEWED** src/templates.rs::upstream_template_examples
- L168 `should handle numbered placeholders with multiple digits` → **REVIEWED** src/templates.rs::upstream_template_examples
- L173 `should handle escaped dollar signs (literal backslash preserved)` → **REVIEWED** src/templates.rs::upstream_template_examples
- L178 `should handle mixed numbered and wildcard placeholders` → **REVIEWED** src/templates.rs::upstream_template_examples
- L184 `should handle command with no placeholders` → **REVIEWED** src/templates.rs::upstream_template_examples
- L188 `should handle command with only placeholders` → **REVIEWED** src/templates.rs::upstream_template_examples
- L198 `should use default when positional arg is missing` → **REVIEWED** src/templates.rs::upstream_template_examples
- L202 `should support defaults for all arguments` → **REVIEWED** src/templates.rs::upstream_template_examples
- L211 `should use positional arg when present` → **REVIEWED** src/templates.rs::upstream_template_examples
- L215 `should use default when positional arg is empty` → **REVIEWED** src/templates.rs::upstream_template_examples
- L219 `should support multiple positional defaults` → **REVIEWED** src/templates.rs::upstream_template_examples
- L225 `should not recursively substitute patterns in arg values` → **REVIEWED** src/templates.rs::upstream_template_examples
- L230 `should not recursively substitute patterns in default values` → **REVIEWED** src/templates.rs::upstream_template_examples
- L235 `should support defaults with spaces` → **REVIEWED** src/templates.rs::upstream_template_examples
- L239 `should support out-of-range positional defaults` → **REVIEWED** src/templates.rs::upstream_template_examples
- L243 `should mix positional defaults with existing placeholders` → **REVIEWED** src/templates.rs::upstream_template_examples
- L253 `should slice from index (\${@:N})` → **REVIEWED** src/templates.rs::upstream_template_examples
- L259 `should slice with length (\${@:N:L})` → **REVIEWED** src/templates.rs::upstream_template_examples
- L266 `should handle out of range slices` → **REVIEWED** src/templates.rs::upstream_template_examples
- L272 `should handle zero-length slices` → **REVIEWED** src/templates.rs::upstream_template_examples
- L277 `should handle length exceeding array` → **REVIEWED** src/templates.rs::upstream_template_examples
- L282 `should process slice before simple $@` → **REVIEWED** src/templates.rs::upstream_template_examples
- L287 `should not recursively substitute slice patterns in args` → **REVIEWED** src/templates.rs::upstream_template_examples
- L292 `should handle mixed usage with positional args` → **REVIEWED** src/templates.rs::upstream_template_examples
- L297 `should treat \${@:0} as all args` → **REVIEWED** src/templates.rs::upstream_template_examples
- L301 `should handle empty args array` → **REVIEWED** src/templates.rs::upstream_template_examples
- L306 `should handle single arg array` → **REVIEWED** src/templates.rs::upstream_template_examples
- L311 `should handle slice in middle of text` → **REVIEWED** src/templates.rs::upstream_template_examples
- L317 `should handle multiple slices in one template` → **REVIEWED** src/templates.rs::upstream_template_examples
- L322 `should handle quoted arguments in slices` → **REVIEWED** src/templates.rs::upstream_template_examples
- L326 `should handle special characters in sliced args` → **REVIEWED** src/templates.rs::upstream_template_examples
- L330 `should handle unicode in sliced args` → **REVIEWED** src/templates.rs::upstream_template_examples
- L334 `should combine positional, slice, and wildcard placeholders` → **REVIEWED** src/templates.rs::upstream_template_examples
- L342 `should handle slice with no spacing` → **REVIEWED** src/templates.rs::upstream_template_examples
- L346 `should handle large slice lengths gracefully` → **REVIEWED** src/templates.rs::upstream_template_examples
- L357 `should parse simple space-separated arguments` → **REVIEWED** src/templates.rs::upstream_template_examples
- L361 `should parse quoted arguments with spaces` → **REVIEWED** src/templates.rs::upstream_template_examples
- L365 `should parse single-quoted arguments` → **REVIEWED** src/templates.rs::upstream_template_examples
- L369 `should parse mixed quote styles` → **REVIEWED** src/templates.rs::upstream_template_examples
- L373 `should handle empty string` → **REVIEWED** src/templates.rs::upstream_template_examples
- L377 `should handle extra spaces` → **REVIEWED** src/templates.rs::upstream_template_examples
- L381 `should handle tabs as separators` → **REVIEWED** src/templates.rs::upstream_template_examples
- L385 `should handle quoted empty string` → **REVIEWED** src/templates.rs::upstream_template_examples
- L390 `should handle arguments with special characters` → **REVIEWED** src/templates.rs::upstream_template_examples
- L394 `should handle unicode characters` → **REVIEWED** src/templates.rs::upstream_template_examples
- L398 `should handle newlines in quoted arguments` → **REVIEWED** src/templates.rs::upstream_template_examples
- L402 `should treat unquoted newlines as separators` → **REVIEWED** src/templates.rs::upstream_template_examples
- L413 `should collapse mixed unquoted whitespace` → **REVIEWED** src/templates.rs::upstream_template_examples
- L417 `should handle escaped quotes inside quoted strings` → **REVIEWED** src/templates.rs::upstream_template_examples
- L422 `should handle trailing spaces` → **REVIEWED** src/templates.rs::upstream_template_examples
- L426 `should handle leading spaces` → **REVIEWED** src/templates.rs::upstream_template_examples
- L436 `should split template arguments on unquoted newlines` → **REVIEWED** src/templates.rs::upstream_template_examples
- L450 `should support template command separated from args by newline` → **REVIEWED** src/templates.rs::upstream_template_examples
- L470 `should parse and substitute together correctly` → **REVIEWED** src/templates.rs::upstream_template_examples
- L478 `should handle the example from README` → **REVIEWED** src/templates.rs::upstream_template_examples
- L488 `should produce same result with $@ and $ARGUMENTS` → **REVIEWED** src/templates.rs::upstream_template_examples
- L508 `should parse required argument-hint from frontmatter` → **REVIEWED** tests/reference/prompt-template-hints.py::check
- L531 `should parse optional argument-hint from frontmatter` → **REVIEWED** tests/reference/prompt-template-hints.py::check
- L554 `should leave argumentHint undefined when not specified` → **REVIEWED** tests/reference/prompt-template-hints.py::check
- L575 `should ignore empty argument-hint` → **REVIEWED** tests/reference/prompt-template-hints.py::check
- L597 `should preserve argument-hint with special characters` → **REVIEWED** tests/reference/prompt-template-hints.py::check
- L628 `reports invalid YAML frontmatter and keeps valid siblings` → **REVIEWED** tests/reference/prompt-template-hints.py::check

| `radius.test.ts` | 6 | PARTIAL | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/radius.test.ts`:

- L52 `restores the legacy credential catalog without network access` → **UNVERIFIED** —
- L68 `fetches and stores the catalog for configured Radius auth` → **UNVERIFIED** —
- L100 `does not refresh catalogs over the network by default` → **UNVERIFIED** —
- L114 `does not fetch or make Radius models available without configured auth` → **UNVERIFIED** —
- L127 `supports custom Radius gateways from models.json` → **UNVERIFIED** —
- L159 `requires baseUrl for custom Radius gateways` → **UNVERIFIED** —

| `remote-catalog-provider.test.ts` | 8 | RUST | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/remote-catalog-provider.test.ts`:

- L75 `parses keyed catalogs, sends version headers, observes the refresh TTL, and supports forced refreshes` → **UNVERIFIED** —
- L100 `overlays image and classifier models and drops unknown model types` → **UNVERIFIED** —
- L147 `prefers the newer of the generated and remote catalogs` → **UNVERIFIED** —
- L170 `revalidates a stored catalog with its etag and keeps the overlay on 304` → **UNVERIFIED** —
- L196 `drops a stale etag when the overlay becomes unavailable` → **UNVERIFIED** —
- L213 `keeps the etag and overlay after a transient failure` → **UNVERIFIED** —
- L239 `lets a newer catalog request bypass a stalled older request without stale publication` → **UNVERIFIED** —
- L282 `treats unimplemented pi.dev catalog routes as an unavailable overlay` → **UNVERIFIED** —

| `resolve-config-value.test.ts` | 7 | PARTIAL | 0/0/0/0/7 |

Cases in `packages/coding-agent/test/resolve-config-value.test.ts`:

- L27 `resolves literals, environment templates, and escapes` → **UNVERIFIED** —
- L42 `uses credential-scoped environment before process.env` → **UNVERIFIED** —
- L51 `executes shell commands and trims their output` → **UNVERIFIED** —
- L64 `caches successful and failed commands until explicitly cleared` → **UNVERIFIED** —
- L84 `does not cache environment values` → **UNVERIFIED** —
- L95 `uncached resolution executes a command on every call` → **UNVERIFIED** —
- L105 `uses stdin when the configured Windows shell requires it` → **UNVERIFIED** —

| `resource-loader-theme.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/resource-loader-theme.test.ts`:

- L76 `returns to automatic detection after an explicit setting is removed` → **UNVERIFIED** —

| `resource-loader.test.ts` | 50 | PARTIAL | 50/0/0/0/0 |

Cases in `packages/coding-agent/test/resource-loader.test.ts`:

- L34 `should initialize with empty results before reload` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > reload > should initialize with empty results before reload
- L43 `should not treat a project manifest as the owner of a project extension` → **REVIEWED** src/resource_loader_cases.rs::project_manifest_is_not_the_extension_package_owner
- L59 `should warn about host dependencies in an extension package manifest` → **REVIEWED** src/resource_loader_cases.rs::warn_about_host_dependencies_in_extension_package_manifest
- L87 `should fail when an extension package manifest cannot be parsed` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > reload > should fail when an extension package manifest cannot be parsed
- L103 `should discover skills from agentDir` → **REVIEWED** src/resource_loader_cases.rs::discover_skills_from_agent_dir
- L122 `should ignore extra markdown files in auto-discovered skill dirs` → **REVIEWED** src/resource_loader_cases.rs::ignore_extra_markdown_files_in_auto_discovered_skill_dirs
- L143 `should discover prompts from agentDir` → **REVIEWED** src/resource_loader_cases.rs::discover_prompts_from_agent_dir
- L162 `should report invalid prompt frontmatter while loading valid siblings` → **REVIEWED** src/resource_loader_cases.rs::report_invalid_prompt_frontmatter_while_loading_valid_siblings
- L183 `should prefer project resources over user on name collisions` → **REVIEWED** src/resource_loader_cases.rs::prefer_project_resources_over_user_on_name_collisions
- L243 `should load symlinked user and project extensions once` → **REVIEWED** src/resource_loader_cases.rs::load_symlinked_user_and_project_extensions_once
- L273 `should load user extensions before trust and reuse them after trust resolves` → **REVIEWED** src/resource_loader_cases.rs::load_user_extensions_before_trust_and_reuse_them_after_trust_resolves
- L320 `should keep both extensions loaded when command names collide` → **REVIEWED** src/resource_loader_cases.rs::keep_both_extensions_loaded_when_command_names_collide
- L386 `should honor overrides for auto-discovered resources` → **REVIEWED** src/resource_loader_cases.rs::honor_overrides_for_auto_discovered_resources
- L430 `should discover AGENTS.md context files` → **REVIEWED** src/resource_loader_cases.rs::discover_agents_md_context_files
- L440 `should prefer AGENTS.override.md within each directory while preserving ancestor layering` → **REVIEWED** src/resource_loader_cases.rs::prefer_agents_override_md_within_each_directory
- L459 `should ignore context file candidates that are directories` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > reload > should ignore context file candidates that are directories
- L477 `should skip context file discovery when noContextFiles is true` → **REVIEWED** src/resource_loader_cases.rs::skip_context_file_discovery_when_no_context_files_is_true
- L489 `should discover SYSTEM.md from cwd/.pi` → **REVIEWED** src/resource_loader_cases.rs::discover_system_md_from_cwd_pi
- L500 `should skip project resources that require trust when project is not trusted` → **REVIEWED** src/resource_loader_cases.rs::skip_project_resources_that_require_trust_when_not_trusted
- L546 `should discover APPEND_SYSTEM.md` → **REVIEWED** src/resource_loader_cases.rs::discover_append_system_md
- L559 `exposes discovered project SYSTEM.md as the system prompt source` → **REVIEWED** src/resource_loader_cases.rs::exposes_discovered_project_system_md_as_source
- L572 `exposes discovered global SYSTEM.md as the system prompt source` → **REVIEWED** src/resource_loader_cases.rs::exposes_discovered_global_system_md_as_source
- L583 `does not expose literal system prompt text as a source` → **REVIEWED** src/resource_loader_cases.rs::does_not_expose_literal_system_prompt_as_source
- L591 `exposes file-backed system prompt options as a source` → **REVIEWED** src/resource_loader_cases.rs::exposes_file_backed_system_prompt_options_as_source
- L602 `exposes discovered APPEND_SYSTEM.md as an append system prompt source` → **REVIEWED** src/resource_loader_cases.rs::exposes_discovered_append_system_md_as_source
- L615 `does not expose literal append system prompt text as a source` → **REVIEWED** src/resource_loader_cases.rs::does_not_expose_literal_append_system_prompt_as_source
- L623 `only exposes file-backed append system prompt options as sources` → **REVIEWED** src/resource_loader_cases.rs::only_exposes_file_backed_append_system_prompt_options_as_sources
- L640 `should load skills and prompts with extension metadata` → **REVIEWED** src/resource_loader_cases.rs::load_skills_and_prompts_with_extension_metadata
- L705 `should load extension resources returned as file URLs` → **REVIEWED** src/resource_loader_cases.rs::load_extension_resources_returned_as_file_urls
- L745 `should keep package metadata for skills, prompts, and themes` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > extendResources > should keep package metadata for skills, prompts, and themes
- L846 `should skip skill discovery when noSkills is true` → **REVIEWED** src/resource_loader_cases.rs::skip_skill_discovery_when_no_skills_is_true
- L865 `should still load additional skill paths when noSkills is true` → **REVIEWED** src/resource_loader_cases.rs::still_load_additional_skill_paths_when_no_skills_is_true
- L891 `should apply skillsOverride` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > override functions > should apply skillsOverride
- L915 `should apply systemPromptOverride` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > override functions > should apply systemPromptOverride
- L928 `should detect tool conflicts between extensions` → **REVIEWED** src/resource_loader_cases.rs::detect_tool_conflicts_between_extensions
- L972 `should prefer explicit CLI extensions over discovered extensions when commands and tools conflict` → **REVIEWED** src/resource_loader_cases.rs::prefer_explicit_cli_extensions_over_discovered_extensions
- L1041 `should leave out replaceable extensions whose names another extension registers` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > extension conflict detection > should leave out replaceable extensions whose names another extension registers
- L1091 `should skip built-in extensions disabled in settings` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > extension conflict detection > should skip built-in extensions disabled in settings
- L1113 `should load built-in extensions after file extensions with and without trust resolution` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > extension conflict detection > should load built-in extensions after file extensions with and without trust resolution
- L1133 `should disable built-in extensions with noExtensions unless loaded with -e builtin:<name>` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > extension conflict detection > should disable built-in extensions with noExtensions unless loaded with -e builtin:<name>
- L1154 `should apply project built-in extension overrides after trust resolves` → **REVIEWED** tests/reference/resource-loader-sdk.py::DefaultResourceLoader > extension conflict detection > should apply project built-in extension overrides after trust resolves
- L1215 `should skip the main repo's duplicate when the worktree root has its own context` → **REVIEWED** src/resource_loader_cases.rs::skip_main_repo_duplicate_when_worktree_root_has_own_context
- L1225 `should still inherit the main repo's context when the worktree root has none` → **REVIEWED** src/resource_loader_cases.rs::still_inherit_main_repo_context_when_worktree_root_has_none
- L1234 `should only skip the same filename, not a differently named context file` → **REVIEWED** src/resource_loader_cases.rs::only_skip_same_filename_not_differently_named_context_file
- L1247 `should NOT skip the container's context in a bare layout (proj/.bare + proj/main)` → **REVIEWED** src/resource_loader_cases.rs::not_skip_container_context_in_bare_layout
- L1270 `should keep loading ancestors above the main repo` → **REVIEWED** src/resource_loader_cases.rs::keep_loading_ancestors_above_main_repo
- L1282 `should NOT skip anything for a sibling worktree (main repo is not an ancestor)` → **REVIEWED** src/resource_loader_cases.rs::not_skip_anything_for_sibling_worktree
- L1300 `should NOT skip the superproject's context from inside a submodule` → **REVIEWED** src/resource_loader_cases.rs::not_skip_superproject_context_from_inside_submodule
- L1319 `should keep climbing past an ordinary repo root` → **REVIEWED** src/resource_loader_cases.rs::keep_climbing_past_ordinary_repo_root
- L1335 `should climb normally when the gitdir: target does not exist` → **REVIEWED** src/resource_loader_cases.rs::climb_normally_when_gitdir_target_missing

| `restore-sandbox-env.test.ts` | 3 | UNRESOLVED | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/restore-sandbox-env.test.ts`:

- L12 `does nothing when not running under bun` → **UNVERIFIED** —
- L28 `does nothing when process.env already has entries` → **UNVERIFIED** —
- L46 `restores environment from /proc/self/environ when bun env is empty` → **UNVERIFIED** —

| `rpc-client-clear-queue.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/rpc-client-clear-queue.test.ts`:

- L10 `sends the clear_queue RPC command` → **UNVERIFIED** —

| `rpc-client-clone.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/rpc-client-clone.test.ts`:

- L10 `sends the clone RPC command` → **UNVERIFIED** —

| `rpc-client-process-exit.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/rpc-client-process-exit.test.ts`:

- L24 `rejects an in-flight request when the child process exits` → **UNVERIFIED** —

| `rpc-jsonl.test.ts` | 4 | PARTIAL | 4/0/0/0/0 |

Cases in `packages/coding-agent/test/rpc-jsonl.test.ts`:

- L6 `serializes strict JSONL records without escaping Unicode separators` → **REVIEWED** tests/rpc.rs::rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line
- L14 `splits on LF only and preserves U+2028/U+2029 inside payloads` → **REVIEWED** tests/rpc.rs::rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line
- L32 `handles CRLF-delimited input` → **REVIEWED** tests/rpc.rs::rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line
- L49 `emits a final line without trailing LF` → **REVIEWED** tests/rpc.rs::rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line

| `rpc-prompt-response-semantics.test.ts` | 5 | RUST | 2/0/0/0/3 |

Cases in `packages/coding-agent/test/rpc-prompt-response-semantics.test.ts`:

- L197 `emits one failure response when prompt preflight rejects` → **REVIEWED** tests/rpc.rs::preflight_failure_returns_a_prompt_error_without_starting_generation
- L237 `emits one started response when prompt preflight succeeds` → **UNVERIFIED** —
- L259 `reports extension commands and intercepted input as handled without starting a run` → **UNVERIFIED** —
- L291 `emits one success response when prompt is queued during streaming` → **REVIEWED** tests/rpc.rs::rpc_prompt_queued_during_streaming_gets_one_success_response
- L411 `returns and clears queued steering and follow-up messages` → **UNVERIFIED** —

| `rpc.test.ts` | 18 | PARTIAL | 0/0/0/0/18 |
| `runtime-credentials.test.ts` | 5 | PARTIAL | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/runtime-credentials.test.ts`:

- L7 `runtime overrides mask stored credentials without persisting` → **UNVERIFIED** —
- L19 `enumeration merges overrides without exposing keys` → **UNVERIFIED** —
- L33 `forwards operation signals to the persistent store` → **UNVERIFIED** —
- L63 `keeps a runtime override when persistent deletion is cancelled` → **UNVERIFIED** —
- L76 `delete clears both the override and persisted credential` → **UNVERIFIED** —

| `scoped-models-selector.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/scoped-models-selector.test.ts`:

- L61 `marks every model after enabling all` → **UNVERIFIED** —
- L76 `disables only the selected model after enabling all` → **UNVERIFIED** —
- L91 `enables only the selected model after clearing all` → **UNVERIFIED** —
- L108 `restores the all-enabled state after re-enabling the last disabled model` → **UNVERIFIED** —

| `scrollbar-theme.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/scrollbar-theme.test.ts`:

- L46 `uses explicitly configured scrollbar colors` → **UNVERIFIED** —
- L57 `falls back to existing selection and text colors for search highlights` → **UNVERIFIED** —
- L68 `uses explicitly configured search highlight colors` → **UNVERIFIED** —

| `sdk-openrouter-attribution.test.ts` | 13 | PARTIAL | 0/0/0/0/13 |
| `sdk-session-manager.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/sdk-session-manager.test.ts`:

- L28 `uses agentDir for the default persisted session path` → **UNVERIFIED** —
- L49 `keeps an explicit sessionManager override` → **UNVERIFIED** —
- L67 `derives cwd from an explicit sessionManager when cwd is omitted` → **UNVERIFIED** —
- L96 `exposes current session state to the built-in bash tool` → **UNVERIFIED** —

| `sdk-skills.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/sdk-skills.test.ts`:

- L41 `should discover skills by default and expose them on session.skills` → **UNVERIFIED** —
- L53 `should have empty skills when resource loader returns none (--no-skills)` → **UNVERIFIED** —
- L79 `should use provided skills when resource loader supplies them` → **UNVERIFIED** —

| `sdk-stream-options.test.ts` | 10 | UNRESOLVED | 0/0/0/0/10 |

Cases in `packages/coding-agent/test/sdk-stream-options.test.ts`:

- L187 `schedules cache warming after a completed session request` → **UNVERIFIED** —
- L204 `waits for the next request instead of restoring cache warming` → **UNVERIFIED** —
- L224 `forwards httpIdleTimeoutMs as timeoutMs for OpenAI Codex` → **UNVERIFIED** —
- L230 `defaults timeoutMs from httpIdleTimeoutMs for all providers` → **UNVERIFIED** —
- L236 `lets request timeoutMs override httpIdleTimeoutMs for OpenAI Codex` → **UNVERIFIED** —
- L246 `forwards websocketConnectTimeoutMs from settings` → **UNVERIFIED** —
- L252 `lets request websocketConnectTimeoutMs override settings` → **UNVERIFIED** —
- L262 `forwards provider retry settings` → **UNVERIFIED** —
- L272 `forwards provider stream events to extensions` → **UNVERIFIED** —
- L300 `runs before_provider_headers on assembled headers without forwarding the transform` → **UNVERIFIED** —

| `session-context-edit.test.ts` | 18 | RUST | 0/0/0/0/18 |
| `session-cwd.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/session-cwd.test.ts`:

- L37 `detects missing session cwd from persisted sessions` → **UNVERIFIED** —
- L54 `supports overriding the effective cwd when opening a session` → **UNVERIFIED** —
- L67 `throws a controlled error before runtime creation when the stored cwd is missing` → **UNVERIFIED** —

| `session-file-invalid.test.ts` | 1 | RUST | 1/0/0/0/0 |

Cases in `packages/coding-agent/test/session-file-invalid.test.ts`:

- L49 `prints a friendly error and preserves non-session file content` → **REVIEWED** tests/reference/run-cli-vitest.py::replay

| `session-id-readonly.test.ts` | 6 | RUST | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/session-id-readonly.test.ts`:

- L117 `does not persist a custom ID for metadata commands` → **UNVERIFIED** —
- L124 `creates missing IDs and reopens existing IDs in process` → **UNVERIFIED** —
- L162 `looks up exact IDs without building full session listings` → **UNVERIFIED** —
- L183 `reopens an exact ID from a renamed session file` → **UNVERIFIED** —
- L203 `filters exact IDs by cwd in a custom session directory` → **UNVERIFIED** —
- L217 `rejects an existing fork target in process` → **UNVERIFIED** —

| `session-info-modified-timestamp.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/session-info-modified-timestamp.test.ts`:

- L49 `uses last user/assistant message timestamp instead of file mtime` → **UNVERIFIED** —

| `session-manager/build-context.test.ts` | 16 | RUST | 16/0/0/0/0 |

Cases in `packages/coding-agent/test/session-manager/build-context.test.ts`:

- L71 `empty entries returns empty context` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L78 `single user message` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L85 `simple conversation` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L97 `tracks thinking level changes` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L108 `tracks model from assistant message` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L114 `tracks model from model change entry` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L127 `includes summary before kept messages` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L148 `handles compaction keeping from first message` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L162 `multiple compactions uses latest` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L179 `buildContextEntries returns compaction-aware entries including custom entries` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L196 `keeps settings from the full path after compaction` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L212 `follows path to specified leaf` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L232 `includes branch summary in path` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L247 `complex tree with multiple branches and compaction` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L289 `uses last entry when leafId not found` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter
- L295 `handles orphaned entries gracefully` → **REVIEWED** src/session_message.rs::tests::upstream_context_adapter

| `session-manager/custom-session-id.test.ts` | 12 | RUST | 0/0/0/0/12 |

Cases in `packages/coding-agent/test/session-manager/custom-session-id.test.ts`:

- L10 `uses the provided id instead of generating one` → **UNVERIFIED** —
- L16 `uses the provided id when creating an in-memory session` → **UNVERIFIED** —
- L23 `allows alphanumeric session ids with interior punctuation` → **UNVERIFIED** —
- L29 `rejects invalid custom session ids` → **UNVERIFIED** —
- L40 `generates a UUIDv7 id when no id is provided` → **UNVERIFIED** —
- L49 `generates a UUIDv7 id when options is provided without id` → **UNVERIFIED** —
- L58 `includes the custom id in the session header` → **UNVERIFIED** —
- L67 `generates a UUIDv7 id when constructed without an explicit id` → **UNVERIFIED** —
- L73 `uses the provided id when creating a persisted session` → **UNVERIFIED** —
- L85 `generates a UUIDv7 id when creating a branched session` → **UNVERIFIED** —
- L99 `generates a UUIDv7 id when forking from another session file` → **UNVERIFIED** —
- L146 `uses the provided id when forking from another session file` → **UNVERIFIED** —

| `session-manager/file-operations.test.ts` | 30 | RUST | 20/0/0/0/10 |

Cases in `packages/coding-agent/test/session-manager/file-operations.test.ts`:

- L47 `returns empty array for non-existent file` → **UNVERIFIED** —
- L52 `returns empty array for empty file` → **UNVERIFIED** —
- L58 `returns empty array for file without valid session header` → **UNVERIFIED** —
- L64 `returns empty array for malformed JSON` → **UNVERIFIED** —
- L70 `loads valid session file` → **UNVERIFIED** —
- L83 `skips malformed lines but keeps valid ones` → **UNVERIFIED** —
- L95 `adds a newline after an unterminated valid record` → **UNVERIFIED** —
- L106 `adds a newline after an unterminated malformed final fragment` → **UNVERIFIED** —
- L116 `does not modify an unterminated non-session file` → **UNVERIFIED** —
- L139 `opens compatible sessions beyond the discovery scan limit` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::opens compatible sessions beyond the discovery scan limit
- L162 `opens session files larger than Node's max string length` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::opens session files larger than Node's max string length
- L204 `returns null for empty directory` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L208 `returns null for non-existent directory` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L212 `ignores non-jsonl files` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L218 `ignores jsonl files without valid session header` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L223 `returns single valid session file` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L229 `returns most recently modified session` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L241 `skips invalid files and returns valid one` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L252 `skips oversized corrupt files and returns a valid session` → **UNVERIFIED** —
- L261 `filters most recent session by cwd` → **REVIEWED** src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates
- L326 `scopes current-folder APIs by cwd while listing all flat sessions` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::scopes current-folder APIs by cwd while listing all flat sessions
- L341 `rejects a cancelled session listing` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::rejects a cancelled session listing
- L370 `truncates and rewrites empty file with valid header` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::truncates and rewrites empty file with valid header
- L390 `throws and preserves non-empty file without valid header` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::throws and preserves non-empty file without valid header
- L402 `throws and preserves non-session JSONL files` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::throws and preserves non-session JSONL files
- L413 `preserves explicit session file path when recovering from corrupted file` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::preserves explicit session file path when recovering from corrupted file
- L423 `subsequent loads of initialized empty file work correctly` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::subsequent loads of initialized empty file work correctly
- L447 `does not create a file for a session with only setup entries` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::does not create a file for a session with only setup entries
- L456 `creates the file when the first user message is appended` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::creates the file when the first user message is appended
- L466 `appends later entries to the file without rewriting earlier ones` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::appends later entries to the file without rewriting earlier ones

| `session-manager/labels.test.ts` | 9 | PARTIAL | 9/0/0/0/0 |

Cases in `packages/coding-agent/test/session-manager/labels.test.ts`:

- L5 `sets and gets labels` → **REVIEWED** tests/reference/session-labels.py::main
- L26 `clears labels with undefined` → **REVIEWED** tests/reference/session-labels.py::main
- L39 `last label wins` → **REVIEWED** tests/reference/session-labels.py::main
- L57 `labels are included in tree nodes` → **REVIEWED** tests/reference/session-labels.py::main
- L98 `labels are preserved in createBranchedSession` → **REVIEWED** tests/reference/session-labels.py::main
- L145 `rewires children of removed labels when forking` → **REVIEWED** tests/reference/session-labels.py::main
- L158 `labels not on path are not preserved in createBranchedSession` → **REVIEWED** tests/reference/session-labels.py::main
- L195 `labels are not included in buildSessionContext` → **REVIEWED** tests/reference/session-labels.py::main
- L206 `throws when labeling non-existent entry` → **REVIEWED** tests/reference/session-labels.py::main

| `session-manager/load-entries.test.ts` | 13 | RUST | 0/0/0/0/13 |
| `session-manager/migration.test.ts` | 2 | PARTIAL | 2/0/0/0/0 |

Cases in `packages/coding-agent/test/session-manager/migration.test.ts`:

- L5 `should add id/parentId to v1 entries` → **REVIEWED** tests/reference/session-storage.py (v1 and v2 session replay)
- L43 `should be idempotent (skip already migrated)` → **REVIEWED** tests/reference/session-storage.py (v1 and v2 session replay)

| `session-manager/save-entry.test.ts` | 1 | RUST | 1/0/0/0/0 |

Cases in `packages/coding-agent/test/session-manager/save-entry.test.ts`:

- L5 `saves custom entries and includes them in tree traversal` → **REVIEWED** src/session.rs::custom_entry_between_messages_retains_identity_and_stays_out_of_model_context

| `session-manager/tree-traversal.test.ts` | 31 | RUST | 31/0/0/0/0 |

Cases in `packages/coding-agent/test/session-manager/tree-traversal.test.ts`:

- L10 `appendMessage creates entry with correct parentId chain` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::appendMessage creates entry with correct parentId chain
- L31 `appendThinkingLevelChange integrates into tree` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::appendThinkingLevelChange integrates into tree
- L49 `appendModelChange integrates into tree` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::appendModelChange integrates into tree
- L69 `appendCompaction integrates into tree` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::appendCompaction integrates into tree
- L100 `appendCustomEntry integrates into tree` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::appendCustomEntry integrates into tree
- L118 `leaf pointer advances after each append` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::leaf pointer advances after each append
- L135 `returns empty array for empty session` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::SessionManager append and tree traversal getPath returns empty array for empty session
- L140 `returns single entry path` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns single entry path
- L149 `returns full path from root to leaf` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns full path from root to leaf
- L162 `returns path from specified entry to root` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns path from specified entry to root
- L177 `returns empty array for empty session` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::SessionManager append and tree traversal getTree returns empty array for empty session
- L182 `returns single root for linear session` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns single root for linear session
- L201 `returns tree with branches after branch` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns tree with branches after branch
- L228 `handles multiple branches at same point` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::handles multiple branches at same point
- L255 `handles deep branching` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::handles deep branching
- L288 `moves leaf pointer to specified entry` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::moves leaf pointer to specified entry
- L301 `throws for non-existent entry` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::SessionManager append and tree traversal branch throws for non-existent entry
- L308 `new appends become children of branch point` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::new appends become children of branch point
- L324 `inserts branch summary with the source and destination and advances leaf` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::inserts branch summary with the source and destination and advances leaf
- L354 `throws for non-existent entry` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::SessionManager append and tree traversal branchWithSummary throws for non-existent entry
- L363 `returns undefined for empty session` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns undefined for empty session
- L368 `returns current leaf entry` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns current leaf entry
- L381 `returns undefined for non-existent id` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns undefined for non-existent id
- L386 `returns entry by id` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns entry by id
- L408 `returns messages from current branch only` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::returns messages from current branch only
- L431 `throws for non-existent entry` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::createBranchedSession throws for non-existent entry
- L438 `creates new session with path to specified leaf (in-memory)` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::creates new session with path to specified leaf (in-memory)
- L462 `extracts correct path from branched tree` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::extracts correct path from branched tree
- L483 `does not duplicate entries when forking from before the first user message` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::does not duplicate entries when forking from before the first user message
- L515 `preserves tool and summary usage across a file-backed reload` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::preserves tool and summary usage across a file-backed reload
- L561 `writes file immediately when forking at a user message` → **REVIEWED** [js-sdk-only] tests/reference/session-manager-sdk.py::writes file immediately when forking at a user message

| `session-selector-path-delete.test.ts` | 8 | RUST | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/session-selector-path-delete.test.ts`:

- L108 `does not treat Ctrl+Backspace as delete when search query is non-empty` → **UNVERIFIED** —
- L132 `enters confirmation mode on Ctrl+D even with a non-empty search query` → **UNVERIFIED** —
- L156 `enters confirmation mode on Ctrl+Backspace when search query is empty` → **UNVERIFIED** —
- L187 `does not switch scope back to All when All load resolves after toggling back to Current` → **UNVERIFIED** —
- L219 `does not start redundant All loads when toggling scopes while All is already loading` → **UNVERIFIED** —
- L253 `threads sessions when parent and child paths use different symlink aliases` → **UNVERIFIED** —
- L289 `sorts threaded sessions by latest activity in their subtree` → **UNVERIFIED** —
- L328 `treats the current session as active across symlink aliases` → **UNVERIFIED** —

| `session-selector-rename.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/session-selector-rename.test.ts`:

- L41 `shows rename hint in interactive /resume picker configuration` → **UNVERIFIED** —
- L60 `does not show rename hint in --resume picker configuration` → **UNVERIFIED** —
- L79 `enters rename mode on Ctrl+R and submits with Enter` → **UNVERIFIED** —

| `session-selector-search.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/session-selector-search.test.ts`:

- L22 `filters by quoted phrase with whitespace normalization` → **UNVERIFIED** —
- L40 `filters by regex (re:) and is case-insensitive` → **UNVERIFIED** —
- L58 `recent sort preserves input order` → **UNVERIFIED** —
- L81 `relevance sort orders by score and tie-breaks by modified desc` → **UNVERIFIED** —
- L115 `returns empty list for invalid regex` → **UNVERIFIED** —
- L154 `returns all sessions when nameFilter is 'all'` → **UNVERIFIED** —
- L159 `returns only named sessions when nameFilter is 'named'` → **UNVERIFIED** —
- L164 `applies name filter before search query` → **UNVERIFIED** —
- L169 `excludes whitespace-only names from named filter` → **UNVERIFIED** —

| `session-share.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/session-share.test.ts`:

- L27 `keeps concurrent session exports isolated` → **UNVERIFIED** —

| `settings-diagnostics.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/settings-diagnostics.test.ts`:

- L9 `includes the settings file path for file-backed storage` → **UNVERIFIED** —
- L27 `falls back to the settings scope for storage without file paths` → **UNVERIFIED** —
- L39 `deduplicates diagnostics by type and message` → **UNVERIFIED** —

| `settings-manager-bug.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/settings-manager-bug.test.ts`:

- L37 `should preserve file changes to packages array when changing unrelated setting` → **UNVERIFIED** —
- L74 `should preserve file changes to extensions array when changing unrelated setting` → **UNVERIFIED** —
- L102 `should preserve external project settings changes when updating unrelated project field` → **UNVERIFIED** —
- L126 `should let in-memory project changes override external changes for the same project field` → **UNVERIFIED** —

| `settings-manager-compaction.test.ts` | 7 | PARTIAL | 0/0/7/0/0 |

Cases in `packages/coding-agent/test/settings-manager-compaction.test.ts`:

- L10 `uses defaults without compaction settings` → **DIFF** [tests/terminal.rs::mcp_manager_enables_servers_and_saves_tool_exposure](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L16 `resolves each field independently and keeps individual getters consistent` → **DIFF** [tests/terminal.rs::mcp_manager_enables_servers_and_saves_tool_exposure](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L38 `falls back to built-in defaults for missing fields` → **DIFF** [tests/terminal.rs::mcp_manager_enables_servers_and_saves_tool_exposure](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L45 `matches exact provider/model IDs, including IDs containing slashes` → **DIFF** [tests/terminal.rs::mcp_manager_enables_servers_and_saves_tool_exposure](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L65 `merges project model overrides per field before resolving fallbacks` → **DIFF** [tests/terminal.rs::mcp_manager_enables_servers_and_saves_tool_exposure](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L100 `keeps enabled global and preserves overrides when saving the toggle` → **DIFF** [tests/terminal.rs::mcp_manager_enables_servers_and_saves_tool_exposure](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L178 `accepts zero in ordinary settings and model overrides` → **DIFF** [tests/terminal.rs::mcp_manager_enables_servers_and_saves_tool_exposure](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `settings-manager.test.ts` | 51 | PARTIAL | 50/0/0/0/1 |

Cases in `packages/coding-agent/test/settings-manager.test.ts`:

- L29 `should preserve enabledModels when changing thinking level` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager preserves externally added settings should preserve enabledModels when changing thinking level
- L60 `should preserve custom settings when changing theme` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager preserves externally added settings should preserve custom settings when changing theme
- L88 `should let in-memory changes override file changes for same key` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager preserves externally added settings should let in-memory changes override file changes for same key
- L115 `creates one global device ID and reuses it in later processes` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager deviceId creates one global device ID and reuses it in later processes
- L132 `should keep local-only extensions in extensions array` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager packages migration should keep local-only extensions in extensions array
- L147 `should handle packages with filtering objects` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager packages migration should handle packages with filtering objects
- L177 `should reload global settings from disk` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager reload should reload global settings from disk
- L205 `should keep previous settings and report the file path when the file is invalid` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager reload should keep previous settings and report the file path when the file is invalid
- L220 `stores slash-separated automatic theme settings separately from fixed theme names` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager theme setting stores slash-separated automatic theme settings separately from fixed theme names
- L238 `should collect and clear load errors via drainErrors` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager error tracking should collect and clear load errors via drainErrors
- L257 `should skip project settings when project is not trusted` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager project trust should skip project settings when project is not trusted
- L268 `should reload project settings after trust changes to true` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager project trust should reload project settings after trust changes to true
- L279 `should fail project settings writes when project is not trusted` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager project trust should fail project settings writes when project is not trusted
- L293 `should read default project trust from global settings only` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager project trust should read default project trust from global settings only
- L302 `should default invalid project trust settings to ask` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager project trust should default invalid project trust settings to ask
- L312 `should not create .pi folder when only reading project settings` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager project settings directory creation should not create .pi folder when only reading project settings
- L330 `should create .pi folder when writing project settings` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager project settings directory creation should create .pi folder when writing project settings
- L356 `maps explicit values and omits auto values` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager terminal capability overrides maps explicit values and omits auto values
- L375 `defaults and overrides agent retry delay cap` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager retry settings defaults and overrides agent retry delay cap
- L391 `should default to 5 minutes` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager httpIdleTimeoutMs should default to 5 minutes
- L396 `should use merged global and project settings` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager httpIdleTimeoutMs should use merged global and project settings
- L405 `should reject invalid timeout values` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager httpIdleTimeoutMs should reject invalid timeout values
- L414 `defaults to streaming and ignores project settings` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager cacheWarming defaults to streaming and ignores project settings
- L427 `persists the mode globally` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager cacheWarming persists the mode globally
- L456 `should resolve editor commands by precedence` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager externalEditor should resolve editor commands by precedence
- L467 `should fall back to platform defaults` → **UNVERIFIED** —
- L481 `defaults to fullscreen and persists regular mode` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager TUI mode defaults to fullscreen and persists regular mode
- L494 `falls back to fullscreen for unsupported values` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager TUI mode falls back to fullscreen for unsupported values
- L502 `does not recognize the old uiMode setting` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager TUI mode does not recognize the old uiMode setting
- L511 `validates and persists fullscreen settings` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager validates and persists fullscreen settings
- L537 `persists fullscreen wheel scroll lines` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager persists fullscreen wheel scroll lines
- L558 `should default to 1 and persist binary values` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager outputPad should default to 1 and persist binary values
- L571 `should treat unsupported outputPad values as default padding` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager outputPad should treat unsupported outputPad values as default padding
- L581 `defaults to streaming and persists rendering modes` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager markdown.mermaid defaults to streaming and persists rendering modes
- L594 `falls back to streaming for unsupported values` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager markdown.mermaid falls back to streaming for unsupported values
- L602 `should load shellCommandPrefix from settings` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager shellCommandPrefix should load shellCommandPrefix from settings
- L611 `should return undefined when shellCommandPrefix is not set` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager shellCommandPrefix should return undefined when shellCommandPrefix is not set
- L620 `should preserve shellCommandPrefix when saving unrelated settings` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager shellCommandPrefix should preserve shellCommandPrefix when saving unrelated settings
- L635 `loads global defaults and lets project settings replace them` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager defaultTools loads global defaults and lets project settings replace them
- L645 `preserves an empty tool list` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager defaultTools preserves an empty tool list
- L650 `applies +name and -name to the default selection` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager defaultTools applies +name and -name to the default selection
- L663 `layers project modifiers on top of the global selection` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager defaultTools layers project modifiers on top of the global selection
- L680 `applies project modifiers to the built-in defaults without a global setting` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager defaultTools applies project modifiers to the built-in defaults without a global setting
- L694 `should return undefined when not set` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getSessionDir should return undefined when not set
- L700 `should return global sessionDir` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getSessionDir should return global sessionDir
- L706 `should return project sessionDir, overriding global` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getSessionDir should return project sessionDir, overriding global
- L713 `should expand ~ in sessionDir` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getSessionDir should expand ~ in sessionDir
- L721 `should return undefined when not set` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getShellPath should return undefined when not set
- L727 `should return an absolute shellPath unchanged` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getShellPath should return an absolute shellPath unchanged
- L733 `should expand ~ in shellPath` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getShellPath should expand ~ in shellPath
- L742 `should expand a bare ~ in shellPath` → **REVIEWED** [js-sdk-only] tests/reference/upstream-suites/df71-settings-manager.mjs::SettingsManager getShellPath should expand a bare ~ in shellPath

| `settings-selector.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/settings-selector.test.ts`:

- L25 `cycles through fullscreen settings` → **UNVERIFIED** —
- L66 `keeps the configured fixed theme marked while browsing` → **UNVERIFIED** —
- L93 `keeps a configured automatic theme marked while browsing` → **UNVERIFIED** —
- L118 `keeps the configured per-model thinking level marked while browsing` → **UNVERIFIED** —

| `skills.test.ts` | 28 | PARTIAL | 28/0/0/0/0 |

Cases in `packages/coding-agent/test/skills.test.ts`:

- L31 `should load a valid skill` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L44 `should allow names that don't match parent directory` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L57 `should warn when name contains invalid characters` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L67 `should warn when name exceeds 64 characters` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L77 `should warn and skip skill when description is missing` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L87 `should ignore unknown frontmatter fields` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L97 `should load nested skills recursively` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L108 `should prefer a directory's root SKILL.md over nested SKILL.md files` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L120 `should skip files without frontmatter` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L131 `should warn and skip skill when YAML frontmatter is invalid` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L141 `should preserve multiline descriptions from YAML` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L153 `should warn when name contains consecutive hyphens` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L163 `should load all skills from fixture directory` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L175 `should return empty for non-existent directory` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L185 `should use parent directory name when name not in frontmatter` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L198 `should parse disable-model-invocation frontmatter field` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L213 `should default disableModelInvocation to false when not specified` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L225 `should return empty string for no skills` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L230 `should format skills as XML` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L250 `should include intro text before XML` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L268 `should escape XML special characters` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L285 `should format multiple skills` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L308 `should exclude skills with disableModelInvocation from prompt` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L332 `should return empty string when all skills have disableModelInvocation` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L352 `should load from explicit skillPaths` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L364 `should warn when skill path does not exist` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L375 `should expand ~ in skillPaths` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter
- L394 `should detect name collisions and keep first skill` → **REVIEWED** src/skills.rs::tests::upstream_suite_adapter

| `startup-session-name.test.ts` | 1 | RUST | 1/0/0/0/0 |

Cases in `packages/coding-agent/test/startup-session-name.test.ts`:

- L113 `sets --name on the selected session before runtime model validation` → **REVIEWED** tests/reference/run-cli-vitest.py::replay

| `status-indicator.test.ts` | 5 | PARTIAL | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/status-indicator.test.ts`:

- L20 `keeps idle status at the same height as standalone status indicators` → **UNVERIFIED** —
- L28 `keeps the top border unchanged unless the editor opts in` → **UNVERIFIED** —
- L45 `embeds the working indicator when the editor opts in` → **UNVERIFIED** —
- L66 `embeds compaction, summary, and retry labels within the border width` → **UNVERIFIED** —
- L98 `disposes retry countdown updates` → **UNVERIFIED** —

| `stdout-cleanliness.test.ts` | 2 | DIFF | 0/0/2/0/0 |

Cases in `packages/coding-agent/test/stdout-cleanliness.test.ts`:

- L90 `prints plain --help to stdout when stdout is redirected` → **DIFF** DIFF: [cli-argument-parity.py](../tests/reference/cli-argument-parity.py) (compiled reference binary keeps --help on stdout in every mode; the Node-source test's stderr routing does not reproduce in the Bun binary) + [tests/packages.rs::mode_help_preserves_release_stdout_and_routes_package_progress_to_stderr](../tests/packages.rs)
- L100 `keeps stdout empty for --mode json --help while routing trusted startup chatter to stderr` → **DIFF** DIFF: [cli-argument-parity.py](../tests/reference/cli-argument-parity.py) (compiled reference binary keeps --help on stdout in every mode; the Node-source test's stderr routing does not reproduce in the Bun binary) + [tests/packages.rs::mode_help_preserves_release_stdout_and_routes_package_progress_to_stderr](../tests/packages.rs)

| `suite/agent-session-bash-persistence.test.ts` | 11 | RUST | 0/0/0/0/11 |

Cases in `packages/coding-agent/test/suite/agent-session-bash-persistence.test.ts`:

- L40 `records bash results immediately while idle` → **UNVERIFIED** —
- L56 `defers bash results while streaming and flushes them before the next prompt` → **UNVERIFIED** —
- L116 `executes bash commands and records the result` → **UNVERIFIED** —
- L126 `cancels running bash commands with abortBash` → **UNVERIFIED** —
- L153 `keeps newer bash execution tracked when an older execution finishes` → **UNVERIFIED** —
- L178 `aborts all active bash executions` → **UNVERIFIED** —
- L199 `persists user, assistant, toolResult, and custom messages in order` → **UNVERIFIED** —
- L245 `does not emit message_end for bash execution messages` → **UNVERIFIED** —
- L265 `persists aborted assistant messages` → **UNVERIFIED** —
- L294 `records bash output through custom operations` → **UNVERIFIED** —
- L310 `streams bash output to the callback and session events` → **UNVERIFIED** —

| `suite/agent-session-boundaries.test.ts` | 26 | PARTIAL | 24/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/agent-session-boundaries.test.ts`:

- L22 `commits a retain-none turn_end compaction and explicitly continues once` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_1
- L128 `keeps a boundary replacement verbatim through threshold compaction` → **REVIEWED** tests/reference/agent-session-boundaries.py::make_case_3_check
- L182 `keeps boundary input verbatim through threshold compaction when metadata follows it` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_4
- L233 `refreshes canonical context before publishing boundary entry notifications` → **UNVERIFIED** —
- L269 `continues from an agent_before_settle custom message before final settlement` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_6
- L312 `persists custom context queued by agent_end before pre-settlement continuation` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_7
- L354 `keeps a pre-settlement follow-up deferred until the explicit continuation would stop` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_8
- L400 `defers runs started by agent_settled handlers until every settled handler completes` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_9
- L439 `does not let an invalid explicit continuation suppress natural tool continuation` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_10
- L479 `dispatches actionable turn_end for synthetic run failures` → **UNVERIFIED** —
- L506 `does not compact from usage belonging to a boundary-omitted assistant` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_12
- L541 `does not trigger successful-response overflow from usage captured before a boundary edit` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_13
- L578 `does not trigger threshold compaction from post-edit usage captured before a later compaction` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_14
- L617 `does not treat retained pre-compaction assistant usage as post-compaction usage` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_15
- L629 `persists custom context sent during pre-settlement before continuing` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_16
- L665 `does not consume queued input when pre-settlement drafts leave system-only context` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_17
- L705 `commits pre-settlement drafts but suppresses continuation when aborted during the hook` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_18
- L746 `keeps truncated tool attempts in context for the natural next turn` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_19
- L779 `resets length recovery after a successful intermediate assistant turn` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_20
- L828 `gives a distinct queued follow-up its own length-recovery budget` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_21
- L876 `finishes retry bookkeeping when a retry receives a nonretryable error` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_22
- L894 `omits a recoverable projected replacement by its source entry ID` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_23
- L928 `recovers an explicit overflow error after a retained boundary replacement` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_24
- L974 `keeps follow-up work behind an automatic error retry` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_25
- L1014 `marks the exhausted retry run as final` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_26
- L1032 `keeps omissions and does not retry when recovery compaction fails` → **REVIEWED** tests/reference/agent-session-boundaries.py::check_case_27

| `suite/agent-session-codemode.test.ts` | 21 | RUST | 0/0/0/0/21 |
| `suite/agent-session-compaction-model-overrides.test.ts` | 2 | RUST | 0/0/2/0/0 |

Cases in `packages/coding-agent/test/suite/agent-session-compaction-model-overrides.test.ts`:

- L136 `uses the newly selected model without changing ordinary settings` → **DIFF** [tests/sessions.rs::startup_ignores_saved_model_metadata_until_a_session_has_messages](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L177 `captures model identity before awaiting summarization auth` → **DIFF** [tests/sessions.rs::startup_ignores_saved_model_metadata_until_a_session_has_messages](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/agent-session-compaction.test.ts` | 27 | RUST | 0/1/26/0/0 |

Cases in `packages/coding-agent/test/suite/agent-session-compaction.test.ts`:

- L136 `manually compacts using an extension-provided summary` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L189 `checkpoints the replayed system state and folds summarized and retained system patches into it` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L238 `allows a queued prompt to start when manual compaction ends` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L274 `throws when compacting without a model` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L282 `throws when compacting without configured auth` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L291 `manually compacts with a custom streamFn when registry auth is absent` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L303 `manually compacts with provider-resolved bearer auth` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L337 `uses the standalone compaction request context` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L366 `persists usage from pi-generated manual compaction` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L382 `auto-compacts with a custom streamFn when registry auth is absent` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L398 `notifies extensions when auto-compaction fails` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L442 `compacts and resumes after a length stop below the desired output limit` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L552 `includes steering queued during compaction in the resumed assistant request` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L617 `does not compact after a terminating tool result` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L662 `does not compact when a length stop reaches the desired output limit` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L675 `stops after one compact-and-retry when a second response is also truncated` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L707 `keeps overflow wording when a repeated length stop fills the context window` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L735 `cancels in-progress manual compaction when abortCompaction is called` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L748 `aborts an in-progress manual compaction and waits until the session is idle` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L770 `resumes after threshold compaction when only agent-level queued messages exist` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L805 `does not retry overflow recovery more than once` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L831 `compacts successful overflow responses without retrying` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L862 `ignores stale pre-compaction assistant usage on pre-prompt checks` → **RUST** tests/rpc.rs::ignores_stale_pre_compaction_assistant_usage_on_pre_prompt_checks
- L900 `triggers threshold compaction for error messages using the last successful usage` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L928 `does not trigger threshold compaction for error messages when no prior usage exists` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L949 `does not trigger threshold compaction when only kept pre-compaction usage exists` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L994 `does not trigger threshold compaction below the threshold or when disabled` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/agent-session-mcp-oauth.test.ts` | 6 | RUST | 0/0/6/0/0 |

Cases in `packages/coding-agent/test/suite/agent-session-mcp-oauth.test.ts`:

- L86 `signs in through the browser, refreshes expired tokens, and signs out` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L122 `accepts a pasted redirect URL when the browser cannot reach the callback` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L140 `uses the configured callback URL and scope` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L152 `registers with the configured client name` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L163 `adds the listening port to a callback URL without one` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)
- L175 `uses credentials from pi mcp login on the next turn` → **DIFF** [tests/rpc.rs::running_session_connects_mcp_tools_after_external_oauth_sign_in](../tests/rpc.rs) + DIFF: [mcp-dynamic-batch.py](../tests/reference/mcp-dynamic-batch.py)

| `suite/agent-session-mcp.test.ts` | 36 | PARTIAL | 27/0/0/0/9 |

Cases in `packages/coding-agent/test/suite/agent-session-mcp.test.ts`:

- L214 `exposes codemode-only MCP tools through codemode and hides them from the model` → **REVIEWED** tests/fixtures/mcp_session_fixture.py::search/fail/shot -> Rust codemode result and call log equal the upstream assertions; direct declarations stay [codemode]
- L269 `keeps codemode-only MCP tools callable across tree navigation` → **UNVERIFIED** —
- L307 `rejects direct model calls to codemode-only MCP tools` → **REVIEWED** src/mcp/registry.rs::active_names/definitions; Rust result 'Tool mcp__docs__search not found'
- L324 `declares directly exposed MCP tools to the model` → **REVIEWED** src/mcp/registry.rs::declaration -> declared search/fail/shot, fail annotations {destructiveHint:true,readOnlyHint:false}
- L372 `lists and reads resources with Codex's resource tools` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::resources compares active names, resource metadata, unknown server error, calls and annotations
- L414 `makes the resource tools callable from codemode for codemode servers` → **UNVERIFIED** —
- L440 `applies per-tool exposure overrides` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::override checks exposure in the wire request, tool description and script
- L453 `describes the server with its configured description and returns its instructions to scripts` → **REVIEWED** src/mcp/registry.rs::script_tools order/declaration -> configured description, instructions, server order
- L494 `lists servers by the first line of their instructions without a configured description` → **UNVERIFIED** —
- L505 `does not activate codemode when autoEnableCodemode is false` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::auto_false checks the RPC warning and empty active tools; a model-only tool lists and calls the nested MCP search.
- L517 `treats codemode MCP tools as reachable through an active tool_search` → **REVIEWED** src/mcp/registry.rs::activate/search -> tool_search load then direct call succeeds
- L536 `reaches deferred MCP tools through codemode when tool_search is not available` → **REVIEWED** src/mcp/registry.rs::script_tools -> deferred tools callable through codemode without tool_search
- L549 `warns when deferred MCP tools have neither tool_search nor codemode` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::warn_neither checks the RPC warning count, severity, text and empty final active tool list.
- L560 `does not activate another extension's tool named codemode` → **REVIEWED** src/extensions/host.cjs::mcpReplacement -> another extension's defaultActive:false codemode is not activated
- L617 `does not hold the first prompt for codemode servers that are still connecting` → **REVIEWED** src/mcp/registry.rs::load starts background handshakes; the first request is emitted while initialize is held, and a failing handshake does not block it
- L629 `keeps the codemode description unchanged when the server connects` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::slow_description captures the declared description while initialize is held and after a successful nested call
- L638 `lists a server before it connects and appends its summary with the next prompt` → **REVIEWED** src/mcp/registry.rs::load lists the connecting server without a summary, then appends the server instructions on the prompt after its handshake completes
- L660 `waits for servers with direct tools before listing the servers` → **REVIEWED** src/mcp/registry.rs::load waits for direct server before append_servers_section
- L672 `leaves servers with only direct tools out of the servers section` → **REVIEWED** src/mcp/registry.rs::append_servers_section omits servers with only direct tools
- L681 `waits for the servers a codemode script names` → **REVIEWED** src/mcp/registry.rs::load connects before codemode script execution
- L703 `waits for servers whose script identifiers differ from their names` → **REVIEWED** src/mcp/registry.rs::script_tools alias -> mcp__slow_docs; script call succeeds
- L724 `does not wait for servers a codemode script does not name` → **REVIEWED** src/mcp/registry.rs::wait_for_script does not wait when the script names no server; the second request arrives while initialize is still held
- L736 `waits for servers before tool_search searches` → **REVIEWED** src/mcp/registry.rs::search -> waited server is loaded and callable
- L751 `holds the first prompt for servers with direct tools` → **REVIEWED** src/mcp/registry.rs::load holds first prompt for direct servers
- L760 `holds the first prompt for servers with direct tools only up to startupWaitMs` → **REVIEWED** src/mcp/registry.rs::refresh waits only DEFAULT_STARTUP_WAIT_MS (10s) for direct servers; the first request then goes out with no direct tools while initialize is still held
- L771 `does not let codemode call itself or inactive direct tools` → **REVIEWED** src/mcp/registry.rs::script_tools(declared) excludes codemode and inactive direct tools
- L780 `finds tools from scripts with searchTools() and describeTool()` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::search_tools compares the result and exact server call in both CLIs
- L822 `activates tool_search for deferred MCP tools and keeps loaded tools declared on the branch` → **UNVERIFIED** —
- L866 `finds nothing to load when every matching tool is already declared` → **REVIEWED** src/mcp/registry.rs::search ignores already-declared direct tools
- L909 `connects servers registered while extensions load` → **UNVERIFIED** —
- L920 `connects and disconnects servers registered during the session` → **UNVERIFIED** —
- L956 `rejects names another extension registered` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::reject_names compares both exceptions and the owner path
- L982 `reports registered servers when no extension connects them` → **REVIEWED** tests/reference/agent-session-mcp-suite.py::orphan compares the complete registration error once in each CLI
- L1053 `declares tools tool_search loaded again on resume once their server connects` → **UNVERIFIED** —
- L1095 `does not activate restored tools that register after the next prompt starts` → **UNVERIFIED** —
- L1110 `declares tools tool_search loaded again after /reload` → **UNVERIFIED** —

| `suite/agent-session-model-extension.test.ts` | 18 | RUST | 0/0/0/0/18 |
| `suite/agent-session-prompt.test.ts` | 17 | RUST | 0/0/0/0/17 |
| `suite/agent-session-queue.test.ts` | 15 | RUST | 0/0/0/0/15 |
| `suite/agent-session-retry-events.test.ts` | 15 | RUST | 0/0/0/0/15 |
| `suite/agent-session-runtime.test.ts` | 12 | RUST | 0/0/0/0/12 |

Cases in `packages/coding-agent/test/suite/agent-session-runtime.test.ts`:

- L125 `persists message_end assistant replacements to the session manager` → **UNVERIFIED** —
- L166 `settles the active response before session replacement` → **UNVERIFIED** —
- L216 `preserves an existing session when importing a file with the same name` → **UNVERIFIED** —
- L249 `emits session_before_switch and session_start for new and resume flows` → **UNVERIFIED** —
- L294 `honors session_before_switch cancellation for new and resume` → **UNVERIFIED** —
- L329 `emits session_before_fork and session_start and honors cancellation` → **UNVERIFIED** —
- L378 `reports why an unflushed session cannot be forked` → **UNVERIFIED** —
- L391 `duplicates the current active branch when forking at the current position` → **UNVERIFIED** —
- L431 `duplicates the current active branch in-memory when forking at the current position` → **UNVERIFIED** —
- L543 `throws when forking with an invalid entry id` → **UNVERIFIED** —
- L548 `updates the runtime session cwd on cross-cwd session replacement` → **UNVERIFIED** —
- L620 `restores model and thinking state from the destination session` → **UNVERIFIED** —

| `suite/agent-session-tool-orchestration.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/agent-session-tool-orchestration.test.ts`:

- L62 `supports tools that call other tools under any name through the extension API` → **UNVERIFIED** —
- L115 `registers codemode and tool_search inactive until they are named` → **UNVERIFIED** —
- L133 `leaves results without nested calls unchanged` → **UNVERIFIED** —

| `suite/agent-session-tool-result-images.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/agent-session-tool-result-images.test.ts`:

- L37 `passes image settings and the current model profile to tool result normalization` → **UNVERIFIED** —

| `suite/lax-message-content.test.ts` | 6 | UNRESOLVED | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/suite/lax-message-content.test.ts`:

- L29 `normalizes tool results from untyped tools that omit content` → **UNVERIFIED** —
- L62 `normalizes null content in message_end extension replacements` → **UNVERIFIED** —
- L86 `normalizes null content in custom messages from extensions` → **UNVERIFIED** —
- L105 `normalizes null or missing content when loading session message entries` → **UNVERIFIED** —
- L140 `normalizes null content when loading custom message entries` → **UNVERIFIED** —
- L156 `keeps valid message content untouched when loading session entries` → **UNVERIFIED** —

| `suite/regressions/1717-2113-agent-session-event-settlement.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/1717-2113-agent-session-event-settlement.test.ts`:

- L29 `keeps persisted assistant/toolResult message order when extension message_end handlers yield` → **UNVERIFIED** —
- L68 `runs tool_call handlers after the assistant tool-use message is settled in the session` → **UNVERIFIED** —

| `suite/regressions/2023-queued-slash-command-followup.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/2023-queued-slash-command-followup.test.ts`:

- L17 `treats extension-origin queued slash-command follow-ups as raw user text instead of dispatching the command` → **UNVERIFIED** —

| `suite/regressions/2753-reload-stale-resource-settings.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/2753-reload-stale-resource-settings.test.ts`:

- L25 `applies updated top-level prompt settings on reload after startup` → **UNVERIFIED** —

| `suite/regressions/2781-skill-collision-precedence.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/suite/regressions/2781-skill-collision-precedence.test.ts`:

- L61 `user auto-discovered skill should override package skill with same name` → **UNVERIFIED** —
- L76 `project auto-discovered skill should override package skill with same name` → **UNVERIFIED** —
- L91 `project skill should override user skill which should override package skill` → **UNVERIFIED** —
- L107 `collision diagnostics should report package skill as loser when user skill wins` → **UNVERIFIED** —

| `suite/regressions/2791-fswatch-error-crash.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/2791-fswatch-error-crash.test.ts`:

- L41 `process should survive an error event on the theme FSWatcher` → **UNVERIFIED** —

| `suite/regressions/2835-tools-allowlist-filters-extension-tools.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/2835-tools-allowlist-filters-extension-tools.test.ts`:

- L68 `allows only explicitly listed built-in and extension tools` → **UNVERIFIED** —
- L85 `disables all tools when the allowlist is empty` → **UNVERIFIED** —

| `suite/regressions/2860-replaced-session-context.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/2860-replaced-session-context.test.ts`:

- L147 `rebinds before withSession, targets the replacement session, and invalidates stale pi/ctx` → **UNVERIFIED** —
- L211 `supports withSession for fork` → **UNVERIFIED** —
- L243 `supports withSession for switchSession` → **UNVERIFIED** —

| `suite/regressions/3217-scoped-model-order.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/3217-scoped-model-order.test.ts`:

- L34 `propagates reordered scoped models back to the session state` → **UNVERIFIED** —
- L65 `preserves scoped model order in the /model scoped tab` → **UNVERIFIED** —

| `suite/regressions/3302-find-path-glob.test.ts` | 4 | DIFF | 4/0/0/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/3302-find-path-glob.test.ts`:

- L50 `basename pattern still matches (regression-safe)` → **REVIEWED** tests/reference/filesystem-tools.py::find-3302-basename
- L55 `directory-prefixed pattern with ** tail matches subtree` → **REVIEWED** tests/reference/filesystem-tools.py::find-3302-subtree
- L62 `leading ** wildcard with path segments matches` → **REVIEWED** tests/reference/filesystem-tools.py::find-3302-leading
- L68 `src/**/*.spec.ts matches nested spec file` → **REVIEWED** tests/reference/filesystem-tools.py::find-3302-spec

| `suite/regressions/3303-find-nested-gitignore.test.ts` | 2 | DIFF | 2/0/0/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/3303-find-nested-gitignore.test.ts`:

- L52 `applies a/.gitignore only inside a/ and leaves b/ untouched` → **REVIEWED** tests/reference/filesystem-tools.py::find-3303-flat
- L75 `scopes each .gitignore to its own subtree` → **REVIEWED** tests/reference/filesystem-tools.py::find-3303-deep

| `suite/regressions/3317-network-connection-lost-retry.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/3317-network-connection-lost-retry.test.ts`:

- L14 `retries transient "Network connection lost." failures` → **UNVERIFIED** —

| `suite/regressions/3592-no-builtin-tools-keeps-extension-tools.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/3592-no-builtin-tools-keeps-extension-tools.test.ts`:

- L73 `keeps extension tools active when built-in defaults are disabled` → **UNVERIFIED** —
- L89 `still disables all tools when noTools is all` → **UNVERIFIED** —
- L98 `propagates noTools through service-based session creation` → **UNVERIFIED** —

| `suite/regressions/3616-settings-inmemory-reload.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/3616-settings-inmemory-reload.test.ts`:

- L24 `preserves initial settings after direct reload` → **UNVERIFIED** —
- L43 `preserves initial settings when DefaultResourceLoader reloads` → **UNVERIFIED** —
- L67 `preserves initial settings after an unrelated setter, flush, and reload` → **UNVERIFIED** —

| `suite/regressions/3686-session-name-event.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/3686-session-name-event.test.ts`:

- L14 `emits session_info_changed when AgentSession.setSessionName is called` → **UNVERIFIED** —
- L24 `emits session_info_changed when an extension calls pi.setSessionName` → **UNVERIFIED** —
- L41 `emits session_info_changed to extensions` → **UNVERIFIED** —

| `suite/regressions/3688-tree-cancel-compacting.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/3688-tree-cancel-compacting.test.ts`:

- L14 `clears branch summary state when session_before_tree cancels navigation` → **UNVERIFIED** —

| `suite/regressions/3982-message-end-cost-override.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/3982-message-end-cost-override.test.ts`:

- L14 `allows extensions to replace finalized assistant usage cost` → **UNVERIFIED** —

| `suite/regressions/4167-thinking-toggle-pending-tool-render.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/4167-thinking-toggle-pending-tool-render.test.ts`:

- L147 `keeps unresolved rendered tool calls registered for live completion events` → **UNVERIFIED** —
- L170 `does not keep completed historical tool calls registered as pending` → **UNVERIFIED** —

| `suite/regressions/5080-signal-shutdown-extension-cleanup.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/suite/regressions/5080-signal-shutdown-extension-cleanup.test.ts`:

- L110 `signal-triggered shutdown emits session_shutdown before terminal writes` → **UNVERIFIED** —
- L123 `interactive quit stops the TUI before emitting session_shutdown` → **UNVERIFIED** —
- L135 `interactive quit prints a resume hint for persisted sessions` → **UNVERIFIED** —
- L154 `signal-triggered shutdown does not print a resume hint` → **UNVERIFIED** —
- L172 `re-entrant shutdown is a no-op` → **UNVERIFIED** —

| `suite/regressions/5109-exclude-tools.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/5109-exclude-tools.test.ts`:

- L40 `filters built-in and extension tools from available and active tools` → **UNVERIFIED** —
- L62 `lets excluded tools override the allowlist` → **UNVERIFIED** —

| `suite/regressions/5208-late-bash-output.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/5208-late-bash-output.test.ts`:

- L14 `ignores output callbacks after bash operations resolve` → **UNVERIFIED** —

| `suite/regressions/5217-compaction-reason.test.ts` | 3 | PARTIAL | 0/0/3/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/5217-compaction-reason.test.ts`:

- L55 `reports manual reason for compact()` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L68 `reports threshold reason for auto-compaction` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L82 `reports overflow reason and willRetry for overflow recovery` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/5303-bash-output-truncation.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/5303-bash-output-truncation.test.ts`:

- L39 `captures output emitted after exit while a descendant holds stdout open` → **UNVERIFIED** —
- L66 `resolves after the grace when a descendant holds stdout open but stays quiet` → **UNVERIFIED** —

| `suite/regressions/5433-extension-oauth-prompt-input.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/suite/regressions/5433-extension-oauth-prompt-input.test.ts`:

- L40 `keeps previous prompt input stable when a later prompt is active` → **UNVERIFIED** —
- L61 `preserves auth instructions when showing a prompt` → **UNVERIFIED** —
- L73 `preserves neutral information and links when showing a prompt` → **UNVERIFIED** —
- L87 `preserves setup details when showing a prompt` → **UNVERIFIED** —
- L99 `keeps previous manual input stable when a later prompt is active` → **UNVERIFIED** —

| `suite/regressions/5596-missing-theme-export.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/5596-missing-theme-export.test.ts`:

- L26 `exports with the active fallback theme when the configured theme is missing` → **UNVERIFIED** —

| `suite/regressions/5661-uppercase-header-values.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/5661-uppercase-header-values.test.ts`:

- L33 `keeps uppercase header strings as literals during startup migrations` → **UNVERIFIED** —

| `suite/regressions/5724-sigterm-signal-exit.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/5724-sigterm-signal-exit.test.ts`:

- L52 `keeps signal handlers registered while signal-triggered cleanup is pending` → **UNVERIFIED** —

| `suite/regressions/5868-rpc-unknown-command-id.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/5868-rpc-unknown-command-id.test.ts`:

- L89 `preserves the request id on unknown command errors` → **UNVERIFIED** —

| `suite/regressions/5943-session-start-notify.test.ts` | 7 | PARTIAL | 0/0/0/0/7 |

Cases in `packages/coding-agent/test/suite/regressions/5943-session-start-notify.test.ts`:

- L220 `renders loaded resources before restored messages without stale entries` → **UNVERIFIED** —
- L240 `renders replacement session state before session_start handlers can notify` → **UNVERIFIED** —
- L277 `subscribes before replacement session_start handlers send messages` → **UNVERIFIED** —
- L332 `subscribes before replacement session_start handlers send user messages` → **UNVERIFIED** —
- L382 `runs the reload render hook before reload session_start handlers can notify` → **UNVERIFIED** —
- L415 `refreshes hideThinkingBlock before rebuilding chat during reload` → **UNVERIFIED** —
- L439 `keeps the reload blocker focused until async reload completes` → **UNVERIFIED** —

| `suite/regressions/5996-session-name-newlines.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/5996-session-name-newlines.test.ts`:

- L14 `filters newlines when AgentSession.setSessionName is called` → **UNVERIFIED** —
- L24 `filters newlines when an extension calls pi.setSessionName` → **UNVERIFIED** —

| `suite/regressions/5998-blocked-tool-terminate.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/5998-blocked-tool-terminate.test.ts`:

- L16 `lets a tool_call handler terminate the run after blocking execution` → **UNVERIFIED** —

| `suite/regressions/6019-explicit-provider-retry-message.test.ts` | 0 | RUST | 0/0/0/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/6019-explicit-provider-retry-message.test.ts`:


| `suite/regressions/6104-find-root-relativization.test.ts` | 11 | UNRESOLVED | 0/0/0/0/11 |

Cases in `packages/coding-agent/test/suite/regressions/6104-find-root-relativization.test.ts`:

- L18 `preserves the first segment and emits one trailing slash for fd directory output` → **UNVERIFIED** —
- L24 `handles fd output that uses forward slashes under a drive root` → **UNVERIFIED** —
- L30 `keeps deeper search paths unchanged` → **UNVERIFIED** —
- L34 `does not relativize a sibling directory that shares a name prefix` → **UNVERIFIED** —
- L40 `normalizes relative custom-glob results without corrupting them` → **UNVERIFIED** —
- L48 `preserves the first segment for files under /` → **UNVERIFIED** —
- L52 `preserves the first segment and one trailing slash for directories under /` → **UNVERIFIED** —
- L56 `preserves backslashes in POSIX filenames` → **UNVERIFIED** —
- L62 `falls back to path.relative when the absolute paths do not share a prefix` → **UNVERIFIED** —
- L68 `keeps a trailing slash on directories resolved through path.relative` → **UNVERIFIED** —
- L76 `relativizes custom glob results against a root search path` → **UNVERIFIED** —

| `suite/regressions/6162-extension-active-tools-next-turn.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/6162-extension-active-tools-next-turn.test.ts`:

- L44 `applies pi.setActiveTools before the next provider request in the same run` → **UNVERIFIED** —
- L73 `reports the refreshed system prompt during the run` → **UNVERIFIED** —
- L102 `preserves before_agent_start system prompt overrides when tools change mid-run` → **UNVERIFIED** —

| `suite/regressions/6260-inline-extension-naming.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/suite/regressions/6260-inline-extension-naming.test.ts`:

- L36 `displays bare factories as <inline:N>` → **UNVERIFIED** —
- L56 `displays named wrappers as <inline:name>` → **UNVERIFIED** —
- L79 `preserves hidden state for named factories` → **UNVERIFIED** —
- L99 `supports mixed bare and named factories` → **UNVERIFIED** —

| `suite/regressions/6324-branch-summary-ambient-auth.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/6324-branch-summary-ambient-auth.test.ts`:

- L15 `summarizes tree branches when request auth has no API key` → **UNVERIFIED** —

| `suite/regressions/6363-agent-settled-event.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/6363-agent-settled-event.test.ts`:

- L29 `emits one agent_settled event after automatic retry finishes` → **UNVERIFIED** —
- L64 `settles only after follow-ups queued by agent_end handlers run` → **UNVERIFIED** —
- L92 `extension command waitForIdle waits for session-level settlement` → **UNVERIFIED** —

| `suite/regressions/6596-taskkill-enoent.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/6596-taskkill-enoent.test.ts`:

- L30 `uses System32 taskkill and consumes its asynchronous spawn error` → **UNVERIFIED** —

| `suite/regressions/6647-compaction-retries-transient-stream-drop.test.ts` | 5 | RUST | 0/0/5/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/6647-compaction-retries-transient-stream-drop.test.ts`:

- L82 `retries a transient `terminated` summarization error and compacts successfully` → **DIFF** [tests/rpc.rs::truncated_output_retries_after_compaction_and_returns_the_completed_reply](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L114 `does not retry a non-retryable error (insufficient_quota)` → **DIFF** [tests/rpc.rs::truncated_output_retries_after_compaction_and_returns_the_completed_reply](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L131 `does not retry when retry is disabled` → **DIFF** [tests/rpc.rs::truncated_output_retries_after_compaction_and_returns_the_completed_reply](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L148 `stops retrying after maxRetries and reports failure` → **DIFF** [tests/rpc.rs::truncated_output_retries_after_compaction_and_returns_the_completed_reply](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L169 `aborts an in-flight retry backoff via abortCompaction` → **DIFF** [tests/rpc.rs::truncated_output_retries_after_compaction_and_returns_the_completed_reply](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/6768-copilot-compaction-base-url.test.ts` | 1 | PARTIAL | 0/0/1/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/6768-copilot-compaction-base-url.test.ts`:

- L49 `uses the auth-resolved base URL through the SDK-style stream wrapper` → **DIFF** [tests/terminal.rs::copilot_device_authorization_discovers_models_and_refreshes_account_tokens](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/6904-dns-transport-retry.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/6904-dns-transport-retry.test.ts`:

- L9 `retries a transient DNS lookup failure` → **UNVERIFIED** —

| `suite/regressions/6949-unavailable-scoped-model.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/suite/regressions/6949-unavailable-scoped-model.test.ts`:

- L62 `shows and removes an enabled model without a catalog entry` → **UNVERIFIED** —
- L94 `passes unmatched settings patterns to the selector with one combined resolution` → **UNVERIFIED** —
- L114 `opens when only a session-scoped model is unavailable` → **UNVERIFIED** —
- L132 `does not clear a partial scope when an enabled model is unavailable` → **UNVERIFIED** —

| `suite/regressions/6999-models-json-hot-reload.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/6999-models-json-hot-reload.test.ts`:

- L59 `reloads models.json when opening /model` → **UNVERIFIED** —

| `suite/regressions/7027-credential-refresh-hang.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/suite/regressions/7027-credential-refresh-hang.test.ts`:

- L40 `does not hold login behind an older stalled network catalog refresh` → **UNVERIFIED** —
- L89 `completes interactive login before its bounded background refresh` → **UNVERIFIED** —
- L197 `reports an empty catalog only after refresh` → **UNVERIFIED** —
- L204 `preserves a model selected during refresh` → **UNVERIFIED** —
- L212 `bounds refresh to 15 seconds` → **UNVERIFIED** —

| `suite/regressions/7048-compaction-truncated-summary.test.ts` | 1 | RUST | 0/0/1/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/7048-compaction-truncated-summary.test.ts`:

- L40 `does not persist a length-limited summary` → **DIFF** [tests/sessions.rs::compaction_uses_summary_kept_messages_and_latest_context_edits](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/7150-rpc-prompt-during-compaction.test.ts` | 1 | RUST | 0/0/1/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/7150-rpc-prompt-during-compaction.test.ts`:

- L15 `rejects an RPC prompt while manual compaction is in progress` → **DIFF** [tests/rpc.rs::rpc_bash_completed_during_prompt_preflight_is_in_the_first_request](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/7153-scoped-models-refresh.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/7153-scoped-models-refresh.test.ts`:

- L76 `renders cached models immediately and updates after background refresh` → **UNVERIFIED** —
- L98 `cancels the background refresh when the selector closes` → **UNVERIFIED** —

| `suite/regressions/7187-malformed-package-manifest.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7187-malformed-package-manifest.test.ts`:

- L10 `ignores invalid resource fields without dropping valid fields` → **UNVERIFIED** —

| `suite/regressions/7193-event-bus-lifecycle.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7193-event-bus-lifecycle.test.ts`:

- L16 `removes extension-owned event-bus listeners on reload and dispose` → **UNVERIFIED** —

| `suite/regressions/7209-model-selector-filter-resets-selection.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/7209-model-selector-filter-resets-selection.test.ts`:

- L39 `moves selection to the first row in the All tab when typing a query` → **UNVERIFIED** —
- L85 `moves selection to the first row in the Scoped tab when typing a query` → **UNVERIFIED** —

| `suite/regressions/7253-manual-compact-during-response.test.ts` | 1 | UNRESOLVED | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7253-manual-compact-during-response.test.ts`:

- L26 `persists the aborted response before running the requested manual compaction` → **UNVERIFIED** —

| `suite/regressions/7269-cli-end-of-options.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7269-cli-end-of-options.test.ts`:

- L29 `stops parsing options while retaining @file handling` → **UNVERIFIED** —

| `suite/regressions/7290-json-stream-linear.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7290-json-stream-linear.test.ts`:

- L37 `emits delta-only message updates whose size scales linearly` → **UNVERIFIED** —

| `suite/regressions/7301-stalled-availability-refresh.test.ts` | 3 | UNRESOLVED | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/7301-stalled-availability-refresh.test.ts`:

- L70 `recovers without letting the stalled refresh overwrite the newer snapshot` → **UNVERIFIED** —
- L93 `does not let a stale failure overwrite newer availability error state` → **UNVERIFIED** —
- L108 `does not let a stale provider-scoped failure overwrite a newer availability pass` → **UNVERIFIED** —

| `suite/regressions/7443-model-command-cached-match.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/7443-model-command-cached-match.test.ts`:

- L20 `matches the availability snapshot without starting a catalog refresh` → **UNVERIFIED** —
- L32 `uses a caller-owned deadline only after a cache miss` → **UNVERIFIED** —

| `suite/regressions/7497-session-discovery-symlink.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/7497-session-discovery-symlink.test.ts`:

- L41 `discovers a session through a directory link and preserves the alias path` → **UNVERIFIED** —
- L53 `ignores a broken directory link without hiding valid sessions` → **UNVERIFIED** —

| `suite/regressions/7572-provider-retry-settings-merge.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7572-provider-retry-settings-merge.test.ts`:

- L5 `preserves global provider settings not overridden by the project` → **UNVERIFIED** —

| `suite/regressions/7731-tui-method-wrapping.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/7731-tui-method-wrapping.test.ts`:

- L6 `calls the method captured before a replacement` → **UNVERIFIED** —
- L17 `routes a captured method to a replacement renderer` → **UNVERIFIED** —

| `suite/regressions/7829-invalid-settings-warning.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7829-invalid-settings-warning.test.ts`:

- L15 `renders startup diagnostics inside the transcript` → **UNVERIFIED** —

| `suite/regressions/7911-json-stream-usage.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7911-json-stream-usage.test.ts`:

- L13 `includes cumulative usage without cumulative message snapshots` → **UNVERIFIED** —

| `suite/regressions/7925-toolcall-start-metadata.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/7925-toolcall-start-metadata.test.ts`:

- L13 `includes the tool call id and name without cumulative snapshots` → **UNVERIFIED** —

| `suite/regressions/8237-node-sea-extension-loading.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/8237-node-sea-extension-loading.test.ts`:

- L51 `loads jiti and bundled virtual modules only when importing an extension` → **UNVERIFIED** —

| `suite/regressions/8261-subagent-project-trust.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/8261-subagent-project-trust.test.ts`:

- L69 `skips per-call confirmation for trusted projects` → **UNVERIFIED** —
- L76 `keeps confirmation for untrusted interactive projects` → **UNVERIFIED** —

| `suite/regressions/8328-zero-usage-auto-compaction.test.ts` | 2 | RUST | 0/0/2/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/8328-zero-usage-auto-compaction.test.ts`:

- L50 `uses the message estimate when no assistant has reported usage` → **DIFF** [tests/rpc.rs::split_turn_compaction_keeps_call_results_with_the_call_and_combines_summary_usage](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L66 `does not compact when the zero-usage message estimate is below the threshold` → **DIFF** [tests/rpc.rs::split_turn_compaction_keeps_call_results_with_the_call_and_combines_summary_usage](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/8337-utf8-bom-parsing.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/8337-utf8-bom-parsing.test.ts`:

- L22 `loads frontmatter and settings with a leading BOM` → **UNVERIFIED** —

| `suite/regressions/8423-extension-factory-failure.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/suite/regressions/8423-extension-factory-failure.test.ts`:

- L12 `discards runtime changes and disables the failed API` → **UNVERIFIED** —
- L57 `does not discard a concurrently loaded factory's provider` → **UNVERIFIED** —

| `suite/regressions/8537-custom-message-tool-result-ordering.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/suite/regressions/8537-custom-message-tool-result-ordering.test.ts`:

- L21 `appends the message after the turn's tool results instead of between call and result` → **UNVERIFIED** —
- L61 `keeps session entries and message events in the same order as agent state` → **UNVERIFIED** —
- L103 `produces an llm history where every tool result follows its tool call` → **UNVERIFIED** —

| `suite/regressions/8611-thinking-toggle-pending-bash-output.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/8611-thinking-toggle-pending-bash-output.test.ts`:

- L26 `preserves partial bash output` → **UNVERIFIED** —

| `suite/regressions/8724-in-memory-fork-active-tool.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/8724-in-memory-fork-active-tool.test.ts`:

- L22 `does not append the aborted turn to the replacement session` → **UNVERIFIED** —

| `suite/regressions/8935-parallel-preflight-abort.test.ts` | 1 | RUST | 0/0/1/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/8935-parallel-preflight-abort.test.ts`:

- L16 `does not start prepared tools after a later preflight aborts` → **DIFF** [tests/rpc.rs::abort_cancels_all_parallel_shell_calls](../tests/rpc.rs), [tests/rpc.rs::abort_during_parallel_tool_preparation_finalizes_results_in_source_order](../tests/rpc.rs) + DIFF: [parallel-tool-comparison.py](../tests/reference/parallel-tool-comparison.py), [tool-scheduler-stress.py](../tests/reference/tool-scheduler-stress.py)

| `suite/regressions/8964-extension-provider-streaming.test.ts` | 0 | RUST | 0/0/0/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/8964-extension-provider-streaming.test.ts`:


| `suite/regressions/8989-fork-compaction-label-boundary.test.ts` | 1 | RUST | 0/0/1/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/8989-fork-compaction-label-boundary.test.ts`:

- L6 `preserves compaction context when a fork removes the boundary label` → **DIFF** [tests/sessions.rs::migrates_legacy_session_and_preserves_compaction_boundary](../tests/sessions.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/9068-user-bash-fail-closed.test.ts` | 0 | RUST | 0/0/0/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/9068-user-bash-fail-closed.test.ts`:


| `suite/regressions/9178-tree-during-compaction.test.ts` | 2 | PARTIAL | 0/0/2/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/9178-tree-during-compaction.test.ts`:

- L18 `rejects navigation before the active leaf can change` → **DIFF** [tests/terminal.rs::navigates_session_tree_without_forking](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L69 `rejects a second navigation while the first is waiting` → **DIFF** [tests/terminal.rs::navigates_session_tree_without_forking](../tests/terminal.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/9340-9777-auto-compaction-cancellation.test.ts` | 4 | RUST | 0/0/4/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/9340-9777-auto-compaction-cancellation.test.ts`:

- L47 `does not start post-run auto-compaction after abort` → **DIFF** [tests/rpc.rs::auto_compaction_toggle_persists_and_leaves_manual_compaction_available](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L78 `cancels summarization authentication` → **DIFF** [tests/rpc.rs::auto_compaction_toggle_persists_and_leaves_manual_compaction_available](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L111 `cancels synchronously from compaction_start` → **DIFF** [tests/rpc.rs::auto_compaction_toggle_persists_and_leaves_manual_compaction_available](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)
- L142 `reports extension cancellation as aborted` → **DIFF** [tests/rpc.rs::auto_compaction_toggle_persists_and_leaves_manual_compaction_available](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/9540-extension-loader-lazy.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/9540-extension-loader-lazy.test.ts`:

- L38 `defers ordinary jiti and its virtual modules until importing an extension` → **UNVERIFIED** —

| `suite/regressions/9789-context-handler-system-messages.test.ts` | 6 | RUST | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/suite/regressions/9789-context-handler-system-messages.test.ts`:

- L59 `keeps the prompt and tools when a handler slices from the compaction summary` → **UNVERIFIED** —
- L87 `keeps mid-conversation system messages in place when a handler leaves the conversation unchanged` → **UNVERIFIED** —
- L111 `applies in-place edits to event.messages without a return value` → **UNVERIFIED** —
- L135 `keeps system messages a handler adds after the replayed head` → **UNVERIFIED** —
- L165 `runs after context handlers on the restored transcript and sends its output verbatim` → **UNVERIFIED** —
- L202 `reports a handler that drops the leading system message but honors its output` → **UNVERIFIED** —

| `suite/regressions/extension-factory-cache.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/suite/regressions/extension-factory-cache.test.ts`:

- L69 `caches extension modules for cached same-cwd loads but reruns factories` → **UNVERIFIED** —
- L83 `does not cache direct loadExtensions calls` → **UNVERIFIED** —
- L95 `clears the cache on resource loader reload` → **UNVERIFIED** —
- L115 `keeps the cache scoped to one cwd` → **UNVERIFIED** —

| `suite/regressions/pre-prompt-compaction-no-continue.test.ts` | 1 | RUST | 0/0/1/0/0 |

Cases in `packages/coding-agent/test/suite/regressions/pre-prompt-compaction-no-continue.test.ts`:

- L26 `compacts length-stop overflow before a new prompt without continuing from an assistant message` → **DIFF** [tests/rpc.rs::manual_compaction_hook_reports_rejected_prompt_and_keeps_its_checkpoint](../tests/rpc.rs) + DIFF: [between-turn-compaction.py](../tests/reference/between-turn-compaction.py), [post-error-compaction.py](../tests/reference/post-error-compaction.py), [preprompt-compaction-followup.py](../tests/reference/preprompt-compaction-followup.py)

| `suite/regressions/startup-session-rebind-duplicate-subscription.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/startup-session-rebind-duplicate-subscription.test.ts`:

- L23 `does not subscribe from the stale startup rebind` → **UNVERIFIED** —

| `suite/regressions/tree-during-streaming.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/suite/regressions/tree-during-streaming.test.ts`:

- L7 `rejects navigation without changing the active leaf` → **UNVERIFIED** —

| `suite/virtual-models.test.ts` | 13 | PARTIAL | 0/0/0/0/13 |
| `syntax-highlight.test.ts` | 8 | UNRESOLVED | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/syntax-highlight.test.ts`:

- L37 `loads the twenty most common languages at startup and defers the rest` → **UNVERIFIED** —
- L44 `renders highlighted spans with the provided theme` → **UNVERIFIED** —
- L51 `decodes HTML entities emitted by highlight.js` → **UNVERIFIED** —
- L56 `inherits parent formatting for unmapped nested scopes` → **UNVERIFIED** —
- L67 `keeps parent formatting across unscoped nested spans` → **UNVERIFIED** —
- L74 `highlights code through highlight.js` → **UNVERIFIED** —
- L99 `colors diff additions and deletions in fenced diff blocks` → **UNVERIFIED** —
- L106 `keeps cli-highlight default styled scopes mapped to theme styles` → **UNVERIFIED** —

| `system-prompt-updates.test.ts` | 8 | RUST | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/system-prompt-updates.test.ts`:

- L28 `declares the prompt and tools once and reuses them across resume` → **UNVERIFIED** —
- L56 `opens a transcript without a system message and declares the prompt on the first request` → **UNVERIFIED** —
- L82 `diffs sections into a patch` → **UNVERIFIED** —
- L94 `keeps the preamble untagged and replaces it like any section` → **UNVERIFIED** —
- L112 `a forced prompt is sent as the leading prompt for the run and never recorded` → **UNVERIFIED** —
- L170 `setActiveTools emits prompt sections and tool changes before the next request` → **UNVERIFIED** —
- L235 `setActiveTools in before_agent_start controls the same request` → **UNVERIFIED** —
- L276 `keeps tool declarations stable across a session JSON round-trip` → **UNVERIFIED** —

| `system-prompt.test.ts` | 12 | RUST | 11/0/0/0/1 |

Cases in `packages/coding-agent/test/system-prompt.test.ts`:

- L17 `shows (none) for empty tools list` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: empty)
- L28 `shows file paths guideline even with no tools` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: paths)
- L41 `keeps the default and custom prompt prefixes exact` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: defaultPrefix and customPrefix)
- L55 `preserves an exact forced prompt without sections` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: forced)
- L59 `maps appended instructions and project context to stable sections` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: sections)
- L78 `includes all default tools when snippets are provided` → **UNVERIFIED** —
- L111 `instructs models to resolve pi docs and examples under absolute base paths` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: docs)
- L126 `includes custom tools in available tools section when promptSnippet is provided` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: snippet)
- L140 `omits custom tools from available tools section when promptSnippet is not provided` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: noSnippet)
- L153 `appends promptGuidelines to default guidelines` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: guideline)
- L165 `deduplicates and trims promptGuidelines` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: trim)
- L197 `omits skills without read or bash` → **REVIEWED** tests/reference/prompt-hook-resources.py (pinned: noSkills)

| `system-theme.test.ts` | 8 | PARTIAL | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/system-theme.test.ts`:

- L48 `keeps body text readable (WCAG 4.5:1) on the background and its panels` → **UNVERIFIED** —
- L61 `orders foreground roles by contrast and keeps panels close to the background` → **UNVERIFIED** —
- L78 `uses the terminal foreground and palette hues` → **UNVERIFIED** —
- L87 `keeps pastel palette colors pastel at other lightnesses` → **UNVERIFIED** —
- L106 `renders grayscale at zero saturation` → **UNVERIFIED** —
- L111 `falls back to palette indices and faint text without a background` → **UNVERIFIED** —
- L121 `is listed first, has no export colors, and is generated from the terminal colors` → **UNVERIFIED** —
- L132 `renders faint tokens with SGR 2 and closes it` → **UNVERIFIED** —

| `test-harness.test.ts` | 16 | TS-ONLY / N-A | 0/0/0/16/0 |

Cases in `packages/coding-agent/test/test-harness.test.ts`:

- L19 `simple text response` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L34 `response sequence` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L50 `tool call response triggers tool execution` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L78 `error response` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L91 `turns a pending terminal response into an error` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L105 `retry on transient error` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L123 `custom usage numbers` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L135 `event capture` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L150 `context capture` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L161 `wraps around when more calls than responses` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L177 `streams text deltas` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L191 `streams thinking deltas` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L211 `streams tool call deltas` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L238 `streams thinking then text then tool call in order` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L274 `loads inline extension factories and disambiguates duplicate commands` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.
- L326 `session persistence works` → **TS-ONLY** Tests the TypeScript test harness itself (meta-fixture); no product behavior.

| `theme-controller.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/theme-controller.test.ts`:

- L61 `uses the initial theme without persisting it` → **UNVERIFIED** —
- L78 `applies the theme immediately and lets startup wait for the colors` → **UNVERIFIED** —
- L98 `falls back to palette indices, then applies colors that arrive after the timeout` → **UNVERIFIED** —
- L114 `re-queries the colors on appearance changes and lets them decide` → **UNVERIFIED** —
- L130 `uses the reported scheme for the system theme when the terminal reports no colors` → **UNVERIFIED** —
- L143 `re-renders only when the reported colors change` → **UNVERIFIED** —
- L159 `disables terminal appearance updates when disposed` → **UNVERIFIED** —
- L171 `lets an explicit selection replace the initial theme` → **UNVERIFIED** —
- L188 `reloads theme settings when no initial theme was supplied` → **UNVERIFIED** —

| `theme-detection.test.ts` | 5 | PARTIAL | 0/0/0/0/5 |

Cases in `packages/coding-agent/test/theme-detection.test.ts`:

- L16 `classifies the last field by palette index like Vim` → **UNVERIFIED** —
- L28 `prefers the background, then the reported scheme, then COLORFGBG, then dark` → **UNVERIFIED** —
- L36 `follows the foreground when text is readable that way` → **UNVERIFIED** —
- L47 `uses terminal capabilities` → **UNVERIFIED** —
- L63 `parses and resolves automatic theme settings` → **UNVERIFIED** —

| `theme-export.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/theme-export.test.ts`:

- L39 `resolves export variable references using the same syntax as colors` → **UNVERIFIED** —
- L73 `converts OKHSL export colors to hex because CSS does not support them` → **UNVERIFIED** —
- L95 `resolves recursive vars and converts 256-color export values to hex` → **UNVERIFIED** —

| `theme-picker.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/theme-picker.test.ts`:

- L34 `uses custom theme content names instead of file names` → **UNVERIFIED** —

| `theme-style.test.ts` | 6 | PARTIAL | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/theme-style.test.ts`:

- L36 `renders theme tokens the same as the generic text styler` → **UNVERIFIED** —
- L43 `rejects unknown tokens and tokens in the wrong slot` → **UNVERIFIED** —
- L50 `loads OKLCH theme values` → **UNVERIFIED** —
- L57 `loads OKHSL theme values, including through variables` → **UNVERIFIED** —
- L67 `detects the appearance unless it is declared` → **UNVERIFIED** —
- L90 `renders empty tokens as terminal defaults and reports concrete colors for them` → **UNVERIFIED** —

| `themed-text.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/themed-text.test.ts`:

- L10 `builds lazily and rebuilds with the current theme after invalidation` → **UNVERIFIED** —

| `thinking-selector.test.ts` | 2 | UNRESOLVED | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/thinking-selector.test.ts`:

- L17 `keeps the current thinking level marked while browsing` → **UNVERIFIED** —
- L38 `uses the configured save binding` → **UNVERIFIED** —

| `tool-execution-component.test.ts` | 24 | PARTIAL | 0/0/0/0/24 |
| `tool-renderer-examples.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/tool-renderer-examples.test.ts`:

- L90 `keeps minimal mode's edit tool in the default shell` → **UNVERIFIED** —

| `tool-result-images.test.ts` | 7 | RUST | 0/0/0/0/7 |

Cases in `packages/coding-agent/test/tool-result-images.test.ts`:

- L63 `returns the original array when there are no image blocks` → **UNVERIFIED** —
- L69 `returns the original array when images are already within limits` → **UNVERIFIED** —
- L78 `resizes oversized images and reports the original dimensions` → **UNVERIFIED** —
- L97 `leaves oversized images alone when auto-resize is disabled` → **UNVERIFIED** —
- L105 `converts unsupported image formats even when auto-resize is disabled` → **UNVERIFIED** —
- L118 `keeps undecodable images instead of dropping tool output` → **UNVERIFIED** —
- L124 `preserves surrounding text blocks and their order` → **UNVERIFIED** —

| `tool-search.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/coding-agent/test/tool-search.test.ts`:

- L19 `splits camelCase and snake_case, drops stop words, and folds plurals` → **UNVERIFIED** —
- L36 `ranks by term relevance and respects the limit` → **UNVERIFIED** —
- L48 `returns nothing for unknown or empty queries` → **UNVERIFIED** —
- L56 `includes the namespace in the search text` → **UNVERIFIED** —
- L77 `lists everything without a budget` → **UNVERIFIED** —
- L86 `fills the budget round-robin, cheapest first, and says what is missing` → **UNVERIFIED** —
- L99 `leaves deferred tools and their namespaces out entirely` → **UNVERIFIED** —
- L107 `leaves namespace instructions out` → **UNVERIFIED** —
- L117 `lists only namespaces with a zero budget` → **UNVERIFIED** —

| `tool-system-prompt-contributions.test.ts` | 0 | RUST | 0/0/0/0/0 |

Cases in `packages/coding-agent/test/tool-system-prompt-contributions.test.ts`:


| `tools-manager.test.ts` | 8 | PARTIAL | 0/0/0/0/8 |

Cases in `packages/coding-agent/test/tools-manager.test.ts`:

- L35 `resolves the version from the release page redirect` → **UNVERIFIED** —
- L46 `keeps tags without a v prefix intact` → **UNVERIFIED** —
- L55 `resolves relative redirect targets` → **UNVERIFIED** —
- L64 `discards the redirect response body` → **UNVERIFIED** —
- L78 `fails clearly when the endpoint does not redirect` → **UNVERIFIED** —
- L89 `fails clearly when the redirect does not point at a release tag` → **UNVERIFIED** —
- L102 `reports status through a callback without writing to the console` → **UNVERIFIED** —
- L120 `surfaces the error cause chain when a download fails` → **UNVERIFIED** —

| `tools.test.ts` | 83 | PARTIAL | 79/0/0/0/4 |

Cases in `packages/coding-agent/test/tools.test.ts`:

- L81 `should read file contents that fit within limits` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L94 `should handle non-existent files` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L100 `should truncate files exceeding line limit` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L114 `should truncate when byte limit exceeded` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L128 `should handle offset parameter` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L143 `should handle limit parameter` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L157 `should handle offset + limit together` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L176 `should show error when offset is beyond file length` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L185 `should include truncation details when truncated` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L200 `should detect image MIME type from file magic (not extension)` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L222 `should read BMP files from disk as PNG image attachments` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L240 `should treat files with image extension but non-image content as text` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L253 `should write file contents` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L263 `should create parent directories` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L274 `should replace text in file` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L297 `should fail if text not found` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L310 `should include ENOENT when the edit target does not exist` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L321 `should fail if text appears multiple times` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L334 `should replace multiple disjoint regions in one call` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L352 `should collapse large unchanged gaps in multi-edit diffs` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L375 `should match edits against the original file, not incrementally` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L390 `should fail when edits is empty` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L402 `should fail when multi-edit regions overlap` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L417 `should not partially apply edits when one edit fails` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L435 `should include EACCES for read-only files` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L448 `should include the original error message for unknown edit access errors` → **REVIEWED** src/extensions/core-api.mjs
- L467 `should include ENOENT in diff preview for missing files` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L474 `should include EACCES in diff preview for unreadable files` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L486 `should execute simple commands` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L493 `should report non-zero exit codes as error results with structured content` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L513 `should return up to 1 MiB of output in structured content` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L571 `should reject a null exit code from custom operations` → **REVIEWED** src/extensions/core-api.mjs
- L585 `should respect timeout` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L590 `should include full output path for truncated timeout and abort errors` → **REVIEWED** src/extensions/core-api.mjs
- L626 `should throw error when cwd does not exist` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L636 `should handle process spawn errors` → **UNVERIFIED** —
- L647 `should pass shellPath through to shell resolution` → **UNVERIFIED** —
- L669 `should send commands over stdin when shell resolution requires it` → **UNVERIFIED** —
- L693 `should resolve legacy WSL bash.exe to stdin command transport` → **UNVERIFIED** —
- L719 `should prepend command prefix when configured` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L728 `should include output from both prefix and command` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L737 `should work without command prefix` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L744 `should coalesce streaming updates for chatty output` → **REVIEWED** src/extensions/core-api.mjs
- L764 `should not count a trailing newline as an extra truncated bash output line` → **REVIEWED** src/extensions/core-api.mjs
- L786 `should decode UTF-8 characters split across output chunks` → **REVIEWED** src/extensions/core-api.mjs
- L802 `should expose local bash operations for extension reuse` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L815 `should preserve executeBash sanitization when using local bash operations` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L826 `should persist full output when truncation happens by line count only` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L849 `executeBash should persist full output when truncation happens by line count only` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L869 `should include filename when searching a single file` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L882 `should respect global limit and include context lines` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L903 `should treat flag-like patterns as search text` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L922 `should include hidden files that are not gitignored` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L942 `should respect .gitignore` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L957 `should surface fd glob parse errors` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L966 `should treat flag-like patterns as search text` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L977 `should list dotfiles and directories` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1006 `read uses ctx.cwd when provided` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1021 `write uses ctx.cwd when provided` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1034 `edit uses ctx.cwd when provided` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1049 `grep uses ctx.cwd when provided` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1064 `find uses ctx.cwd when provided` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1078 `ls uses ctx.cwd when provided` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1086 `bash uses ctx.cwd when provided` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1112 `should match text with trailing whitespace stripped` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1128 `should match fullwidth punctuation in Chinese text` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1142 `should match compatibility-equivalent Unicode forms` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1156 `should match smart single quotes to ASCII quotes` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1172 `should match smart double quotes to ASCII quotes` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1188 `should match Unicode dashes to ASCII hyphen` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1204 `should match non-breaking space to regular space` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1220 `should prefer exact match over fuzzy match` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1235 `should still fail when text is not found even with fuzzy matching` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1247 `should detect duplicates after fuzzy normalization` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1260 `should support fuzzy matching in multi-edit mode` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1275 `should preserve the correct occurrence when fuzzy replacement equals a nearby line` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1290 `should preserve untouched lines and produce an applicable patch for fuzzy multi-edits` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1339 `should match LF oldText against CRLF file content` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1352 `should preserve CRLF line endings after edit` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1365 `should preserve LF line endings for LF files` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1378 `should detect duplicates across CRLF/LF variants` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1391 `should preserve UTF-8 BOM after edit` → **REVIEWED** src/tools.rs::upstream_suite_adapter
- L1404 `should preserve CRLF line endings and BOM in multi-edit mode` → **REVIEWED** src/tools.rs::upstream_suite_adapter

| `tree-selector.test.ts` | 18 | UNRESOLVED | 0/0/0/0/18 |
| `trigger-compact-extension.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/coding-agent/test/trigger-compact-extension.test.ts`:

- L28 `only auto-compacts when context usage crosses the threshold` → **UNVERIFIED** —

| `truncate-to-width.test.ts` | 6 | UNRESOLVED | 0/0/0/0/6 |

Cases in `packages/coding-agent/test/truncate-to-width.test.ts`:

- L11 `should truncate messages with Unicode characters correctly` → **UNVERIFIED** —
- L23 `should handle emoji characters` → **UNVERIFIED** —
- L34 `should handle mixed ASCII and wide characters` → **UNVERIFIED** —
- L45 `should not truncate messages that fit` → **UNVERIFIED** —
- L56 `should add ellipsis when truncating` → **UNVERIFIED** —
- L67 `should handle the exact crash case from issue report` → **UNVERIFIED** —

| `trust-manager.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/coding-agent/test/trust-manager.test.ts`:

- L24 `stores decisions and inherits from parent directories` → **UNVERIFIED** —
- L39 `detects trust-requiring project resources` → **UNVERIFIED** —

| `trust-selector.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/coding-agent/test/trust-selector.test.ts`:

- L17 `keeps the saved trusted decision marked while browsing` → **UNVERIFIED** —
- L38 `selects a trust decision` → **UNVERIFIED** —
- L53 `labels saved ancestor decisions as inherited` → **UNVERIFIED** —
- L67 `adds a trust parent option` → **UNVERIFIED** —

| `user-message.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/coding-agent/test/user-message.test.ts`:

- L12 `keeps user message height stable while moving closing OSC markers off line end` → **UNVERIFIED** —
- L27 `chains Markdown transformers with user message context` → **UNVERIFIED** —
- L46 `reapplies Markdown transformers when invalidated` → **UNVERIFIED** —

| `version-check.test.ts` | 10 | UNRESOLVED | 0/0/0/0/10 |

Cases in `packages/coding-agent/test/version-check.test.ts`:

- L28 `compares package versions` → **UNVERIFIED** —
- L37 `returns only newer versions` → **UNVERIFIED** —
- L45 `uses the pi.dev version check api with a pi user agent` → **UNVERIFIED** —
- L61 `retries a transient version request when explicitly requested` → **UNVERIFIED** —
- L73 `keeps automatic version checks to one request` → **UNVERIFIED** —
- L81 `formats nested network error details` → **UNVERIFIED** —
- L92 `returns the active package metadata from the version check api` → **UNVERIFIED** —
- L107 `returns update notes from the version check api` → **UNVERIFIED** —
- L114 `skips automatic api calls when version checks are disabled` → **UNVERIFIED** —
- L123 `allows direct api calls when automatic version checks are disabled` → **UNVERIFIED** —

| `virtual-models.test.ts` | 17 | PARTIAL | 0/0/0/0/17 |

## packages/agent/test (4 files)

| Upstream file | Cases | File verdict | Reviewed / Rust name / differential lead / TS-only lead / no lead |
| --- | ---: | --- | --- |
| `agent-loop.test.ts` | 33 | DIFF | 33/0/0/0/0 |

Cases in `packages/agent/test/agent-loop.test.ts`:

- L94 `uses the configured default when a legacy caller omits streamFn` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L128 `should emit events with AgentMessage types` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L174 `should build provider context exclusively from transcript messages` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L213 `should handle custom message types via convertToLlm` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L267 `should apply transformContext before convertToLlm` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L319 `should handle tool calls and results` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L415 `should not execute tool calls from a length-truncated assistant message` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L487 `should execute mutated beforeToolCall args without revalidation` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L548 `should prepare tool arguments for validation` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L627 `should emit tool_execution_end in completion order but persist tool results in source order` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L721 `should inject queued messages after all tool calls complete` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L826 `should force sequential execution when a tool has executionMode=sequential even with default parallel config` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L908 `should force sequential execution when one of multiple tools has executionMode=sequential` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L994 `should allow parallel execution when all tools have executionMode=parallel` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1067 `runs finishTurn after tool-result messages and before turn_end` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1176 `action:end skips queue polling and next-turn preparation` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1232 `makes exactly one context-only request when no natural request satisfies continuation` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1266 `lets a natural tool-result request satisfy continuation` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1363 `prepares the initial request after pending messages and can replace request state` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1417 `does not poll steering after prepareRequest` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1462 `should use prepareNextTurn snapshot before continuing` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1539 `picks up steering queued during prepareNextTurn before the next request` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1592 `action:end receives finalized turn context and stops before queue polling` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1691 `should stop after a tool batch when every tool result sets terminate=true` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1742 `should stop after a blocked tool call when beforeToolCall sets terminate=true` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1800 `should continue after a mixed batch with one terminating blocked call` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1858 `should continue after parallel tool calls when not all tool results terminate` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1923 `should allow afterToolCall to mark a tool batch as terminating` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1972 `should throw when context has no messages` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L1990 `should continue from existing context without emitting user message events` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L2031 `should allow custom message types as last message (caller responsibility)` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L2126 `validates, runs the hooks, and reports failures as error outcomes` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute
- L2173 `lets afterToolCall replace structured content and drops it when only content is replaced` → **REVIEWED** [js-sdk-only] tests/reference/agent-core-suite.py::execute

| `agent.test.ts` | 30 | DIFF | 30/0/0/0/0 |

Cases in `packages/agent/test/agent.test.ts`:

- L107 `uses the configured default when a legacy caller omits streamFn` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L128 `should create an agent instance with default state` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L142 `should create an agent instance with custom initial state` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L158 `converts initial prompt and tools into transcript state` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L178 `declares tool loadout changes to the model before the next request` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L226 `merges tool changes into a pending system message` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L261 `rewrites pending tool declarations to match the executable set` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L296 `restores the transcript baseline when reset` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.reset
- L323 `should subscribe to events` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.processEvents
- L345 `emits full lifecycle events for thrown run failures` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.processEvents
- L376 `should await async subscribers before prompt resolves` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.processEvents
- L414 `waitForIdle should wait for async subscribers` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.processEvents
- L449 `should pass the active abort signal to subscribers` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.abort
- L487 `should ignore tool updates after the tool execution settles` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::executePreparedToolCall
- L552 `should ignore a settled parallel tool update while another tool is still running` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::executePreparedToolCall
- L628 `should update state with mutators` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L663 `should support steering message queue` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L673 `should support follow-up message queue` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L683 `should handle abort controller` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.abort
- L690 `should reject reset while processing without corrupting the transcript` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.reset
- L724 `should throw when prompt() called while streaming` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent
- L764 `should throw when continue() called while streaming` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L800 `continue() should process queued follow-up messages after an assistant turn` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L874 `keeps legacy prepareNextTurn signal callback behavior` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L915 `forwards finishTurn through AgentOptions with the active abort signal` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::Agent.abort
- L1057 `keeps steering ahead of follow-up from a non-assistant continuation tail` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L1123 `keeps queues when finishTurn ends the run` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L1150 `previews the next selected queued messages without consuming them` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::runLoop
- L1169 `forwards provider stream event observers through AgentOptions` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::streamAssistantResponse
- L1191 `forwards sessionId to streamFunction options` → **REVIEWED** [js-sdk-only] src/extensions/agent-core.mjs::streamAssistantResponse

| `e2e.test.ts` | 10 | PARTIAL | 0/0/0/0/10 |

Cases in `packages/agent/test/e2e.test.ts`:

- L187 `handles a basic text prompt` → **UNVERIFIED** —
- L193 `executes tools and tracks pending tool calls` → **UNVERIFIED** —
- L208 `handles abort during streaming` → **UNVERIFIED** —
- L221 `emits lifecycle updates while streaming` → **UNVERIFIED** —
- L227 `maintains context across multiple turns` → **UNVERIFIED** —
- L243 `preserves thinking content blocks` → **UNVERIFIED** —
- L270 `throws when no messages in context` → **UNVERIFIED** —
- L283 `throws when last message is assistant` → **UNVERIFIED** —
- L318 `continues and gets a response when last message is user` → **UNVERIFIED** —
- L352 `continues and processes tool results` → **UNVERIFIED** —

| `proxy.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/agent/test/proxy.test.ts`:

- L33 `preserves tool-call metadata received only on toolcall_end` → **UNVERIFIED** —
- L78 `processes terminal metadata when the event is not newline-terminated` → **UNVERIFIED** —
- L99 `emits an error instead of hanging when the stream ends without a terminal event` → **UNVERIFIED** —


## packages/ai/test (164 files)

| Upstream file | Cases | File verdict | Reviewed / Rust name / differential lead / TS-only lead / no lead |
| --- | ---: | --- | --- |
| `abort.test.ts` | 39 | PARTIAL | 39/0/0/0/0 |

Cases in `packages/ai/test/abort.test.ts`:

- L104 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L108 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L121 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L125 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L133 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L137 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L147 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L151 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L159 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L163 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L171 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L175 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L183 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L187 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L195 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L199 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L207 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L211 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L219 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L223 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L231 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L235 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L243 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L247 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L255 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L259 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L267 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L271 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L279 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L283 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L291 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L295 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L303 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L307 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L315 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L319 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L339 `should abort mid-stream` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L343 `should handle immediate abort` → **REVIEWED** tests/reference/abort-suite-loopback.py::main
- L347 `should handle abort then new message` → **REVIEWED** tests/reference/abort-suite-loopback.py::main

| `anthropic-adaptive-thinking-models.test.ts` | 1 | RUST | 1/0/0/0/0 |

Cases in `packages/ai/test/anthropic-adaptive-thinking-models.test.ts`:

- L29 `marks built-in Anthropic Messages models that use adaptive thinking` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `anthropic-auth-token.test.ts` | 10 | PARTIAL | 0/0/0/0/10 |

Cases in `packages/ai/test/anthropic-auth-token.test.ts`:

- L93 `resolves ANTHROPIC_AUTH_TOKEN as a bearer Authorization header` → **UNVERIFIED** —
- L114 `preserves ANTHROPIC_OAUTH_TOKEN as OAuth-shaped API auth` → **UNVERIFIED** —
- L134 `uses Authorization headers without OAuth-mode request shaping` → **UNVERIFIED** —
- L148 `threads authContext ANTHROPIC_AUTH_TOKEN through request headers` → **UNVERIFIED** —
- L167 `preserves OAuth request shaping for ANTHROPIC_OAUTH_TOKEN` → **UNVERIFIED** —
- L183 `lets explicit request headers override ANTHROPIC_AUTH_TOKEN` → **UNVERIFIED** —
- L202 `uses pi's User-Agent by default for Anthropic Messages requests` → **UNVERIFIED** —
- L209 `lets explicit headers override the default Anthropic Messages User-Agent` → **UNVERIFIED** —
- L219 `preserves explicit Anthropic beta header replacement` → **UNVERIFIED** —
- L228 `preserves explicit Anthropic beta header suppression` → **UNVERIFIED** —

| `anthropic-cache-write-1h-cost.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/ai/test/anthropic-cache-write-1h-cost.test.ts`:

- L62 `prices the 1h portion at 2x input and the rest at the 5m rate` → **UNVERIFIED** —
- L78 `prices 1h cache writes reported only in message_delta` → **UNVERIFIED** —
- L112 `falls back to the 5m rate when no breakdown is reported` → **UNVERIFIED** —

| `anthropic-eager-tool-input-compat.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/ai/test/anthropic-eager-tool-input-compat.test.ts`:

- L107 `sends per-tool eager_input_streaming by default` → **UNVERIFIED** —
- L114 `uses the legacy fine-grained tool streaming beta when eager tool input streaming is disabled` → **UNVERIFIED** —
- L121 `does not send the legacy fine-grained tool streaming beta when there are no tools` → **UNVERIFIED** —

| `anthropic-eager-tool-input-e2e.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/anthropic-eager-tool-input-e2e.test.ts`:

- L127 `covers every generated anthropic-messages model` → **UNVERIFIED** —

| `anthropic-empty-thinking-signature-compat.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/ai/test/anthropic-empty-thinking-signature-compat.test.ts`:

- L82 `converts empty-signature thinking to text by default` → **UNVERIFIED** —
- L88 `preserves empty thinking text when the signature is present` → **UNVERIFIED** —
- L94 `preserves empty-signature thinking when allowEmptySignature is enabled` → **UNVERIFIED** —
- L101 `allows empty thinking signatures for every Vercel AI Gateway model` → **UNVERIFIED** —
- L127 `still converts cross-model Fireworks thinking to text` → **UNVERIFIED** —

| `anthropic-federation-sdk.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/anthropic-federation-sdk.test.ts`:

- L90 `exchanges the identity token once across requests` → **UNVERIFIED** —
- L107 `does not run the SDK credential chain for header-owned auth` → **UNVERIFIED** —

| `anthropic-federation.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/ai/test/anthropic-federation.test.ts`:

- L104 `resolves the federation variables as provider env with no request auth` → **UNVERIFIED** —
- L112 `passes ANTHROPIC_WORKSPACE_ID through when set` → **UNVERIFIED** —
- L117 `is not configured when a federation variable is missing` → **UNVERIFIED** —
- L122 `treats ANTHROPIC_SERVICE_ACCOUNT_ID as optional, like the SDK` → **UNVERIFIED** —
- L137 `keeps API key and auth token precedence over federation` → **UNVERIFIED** —
- L148 `hands the SDK a federation config instead of a key` → **UNVERIFIED** —
- L159 `threads authContext federation variables through Models` → **UNVERIFIED** —
- L174 `lets an explicit API key win over federation env` → **UNVERIFIED** —
- L181 `does not federate other anthropic-messages providers` → **UNVERIFIED** —

| `anthropic-force-adaptive-thinking.test.ts` | 5 | RUST | 5/0/0/0/0 |

Cases in `packages/ai/test/anthropic-force-adaptive-thinking.test.ts`:

- L71 `sends legacy thinking payload for custom model ids by default` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L78 `sends adaptive thinking payload when compat.forceAdaptiveThinking is true` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L85 `uses adaptive thinking with native xhigh effort for Claude Fable 5` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L106 `allows built-in adaptive models to opt out with compat.forceAdaptiveThinking false` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L117 `preserves thinking.type=disabled when reasoning is off regardless of override` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `anthropic-long-cache-retention-e2e.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/anthropic-long-cache-retention-e2e.test.ts`:

- L111 `covers every generated anthropic-messages model` → **UNVERIFIED** —

| `anthropic-mid-conversation-effort.test.ts` | 6 | RUST | 6/0/0/0/0 |

Cases in `packages/ai/test/anthropic-mid-conversation-effort.test.ts`:

- L92 `reconstructs an exact historical marker prefix and appends the current marker` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L128 `defaults omitted effort to high and still enables drop_block` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L139 `does not invent markers for legacy or other-provider assistants` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L151 `leaves unsupported models on top-level effort` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L161 `sends the effort and binding beta headers` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L196 `generates exact model and transport gates` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `anthropic-oauth.test.ts` | 6 | PARTIAL | 0/0/0/0/6 |

Cases in `packages/ai/test/anthropic-oauth.test.ts`:

- L42 `keeps the localhost redirect_uri for manual callback login` → **UNVERIFIED** —
- L80 `offers browser login first and uses the selected Anthropic copy code flow` → **UNVERIFIED** —
- L132 `cancels when Anthropic login method selection is cancelled` → **UNVERIFIED** —
- L144 `omits scope from refresh token requests` → **UNVERIFIED** —
- L176 `anthropicOAuth.login resolves through the manual_code prompt and aborts it after settling` → **UNVERIFIED** —
- L212 `completes login through the browser callback and shows the sign-in page` → **UNVERIFIED** —

| `anthropic-opus-4-8-smoke.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/anthropic-opus-4-8-smoke.test.ts`:

- L25 `streams Claude Opus 4.8 with reasoning enabled` → **UNVERIFIED** —

| `anthropic-sse-parsing.test.ts` | 14 | PARTIAL | 0/0/0/0/14 |
| `anthropic-strict-tool-schema.test.ts` | 2 | RUST | 0/0/2/0/0 |

Cases in `packages/ai/test/anthropic-strict-tool-schema.test.ts`:

- L71 `only sends the full input schema for strict JSON-schema tools` → **DIFF** [tests/events.rs::google_tool_modes_respect_explicit_choice_and_strict_schema](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L102 `sends prefer tools non-strict when they use keywords Anthropic strict mode rejects` → **DIFF** [tests/events.rs::google_tool_modes_respect_explicit_choice_and_strict_schema](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)

| `anthropic-temperature-compat.test.ts` | 6 | RUST | 6/0/0/0/0 |

Cases in `packages/ai/test/anthropic-temperature-compat.test.ts`:

- L68 `omits temperature for Claude Opus 4.7` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L74 `omits temperature for Claude Opus 4.8` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L80 `omits default temperature for Claude Opus 4.7` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L86 `keeps temperature for Claude Opus 4.6` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L92 `keeps temperature for Claude Sonnet 4.6` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L98 `omits temperature for custom models with supportsTemperature disabled` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `anthropic-thinking-binding-e2e.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/anthropic-thinking-binding-e2e.test.ts`:

- L35 `replays managed effort markers required by signed Fable thinking` → **UNVERIFIED** —

| `anthropic-thinking-disable.test.ts` | 8 | RUST | 7/0/0/0/1 |

Cases in `packages/ai/test/anthropic-thinking-disable.test.ts`:

- L113 `sends thinking.type=disabled for budget-based reasoning models when thinking is off` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L120 `sends thinking.type=disabled for adaptive reasoning models when thinking is off` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L127 `sends thinking.type=disabled for Claude Opus 4.8 when thinking is off` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L134 `omits thinking.type=disabled for Claude Fable 5 when thinking is off` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L141 `uses adaptive thinking for Claude Opus 4.8 when reasoning is enabled` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L148 `uses adaptive thinking for Claude Sonnet 5 when reasoning is enabled` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L155 `maps xhigh reasoning to effort=xhigh for Claude Opus 4.8` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L164 `disables thinking for Claude reasoning models` → **UNVERIFIED** —

| `anthropic-tool-name-normalization.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/ai/test/anthropic-tool-name-normalization.test.ts`:

- L28 `should normalize user-defined tool matching CC name (todowrite -> TodoWrite -> todowrite)` → **UNVERIFIED** —
- L70 `should handle pi's built-in tools (read, write, edit, bash)` → **UNVERIFIED** —
- L111 `should NOT map find to Glob - find is not a CC tool name` → **UNVERIFIED** —
- L164 `should handle custom tools that don't match any CC tool names` → **UNVERIFIED** —

| `assistant-message-frame.test.ts` | 20 | PARTIAL | 20/0/0/0/0 |

Cases in `packages/ai/test/assistant-message-frame.test.ts`:

- L41 `uses authoritative text end content and signature` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L64 `preserves provider thinking level from the stream start` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L74 `preserves initial and final thinking metadata, including redaction` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L108 `parses unfinished tool JSON once and uses authoritative completed arguments` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L147 `round-trips OpenAI Responses content supplied only by authoritative end events` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L230 `reconciles queued text events against one advanced live partial without duplicate content` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L252 `trims only the covered prefix when a start snapshot lands inside a delta` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L268 `checkpoints queued tool JSON without replaying covered deltas` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L296 `resumes legacy grammar tool JSON from initial arguments` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L331 `streams tool JSON compactly from an empty argument start` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L359 `accepts a pre-generation error but rejects success or updates before start` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L382 `treats end signature metadata, including absence, as authoritative` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L424 `stores authoritative final arguments in toolcall_end frames` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L451 `whitelists public block fields from provider-shaped partials` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L489 `supports interleaved streams by contentIndex` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L514 `snapshots mutable event data and keeps reduction pure` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L545 `omits terminal events because settlement is separate` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L558 `returns undefined when there is no start frame` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L563 `rejects frames before start, wrong block kinds, duplicate ends, and index gaps` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main
- L597 `rejects conversion events whose contentIndex points to the wrong block kind` → **REVIEWED** [js-sdk-only] tests/reference/assistant-message-frames-public-suite.py::main

| `azure-openai-base-url.test.ts` | 17 | PARTIAL | 17/0/0/0/0 |

Cases in `packages/ai/test/azure-openai-base-url.test.ts`:

- L122 `normalizes Cognitive Services root endpoints to /openai/v1` → **REVIEWED** tests/reference/azure-openai-base-url.py::normalizes_cognitive_services_root_endpoints
- L127 `normalizes Microsoft Foundry root endpoints to /openai/v1` → **REVIEWED** tests/reference/azure-openai-base-url.py::normalizes_microsoft_foundry_root_endpoints
- L132 `normalizes Azure OpenAI root endpoints to /openai/v1` → **REVIEWED** tests/reference/azure-openai-base-url.py::normalizes_azure_openai_root_endpoints
- L137 `normalizes /openai to /openai/v1` → **REVIEWED** tests/reference/azure-openai-base-url.py::normalizes_openai_path_to_v1
- L142 `preserves /openai/v1 endpoints` → **REVIEWED** tests/reference/azure-openai-base-url.py::preserves_openai_v1_endpoints
- L147 `normalizes /openai/v1/responses to /openai/v1` → **REVIEWED** tests/reference/azure-openai-base-url.py::normalizes_openai_v1_responses_to_v1
- L152 `preserves explicit non-Azure proxy paths` → **REVIEWED** tests/reference/azure-openai-base-url.py::preserves_explicit_non_azure_proxy_paths
- L157 `strips query params when normalizing Azure host URLs` → **REVIEWED** tests/reference/azure-openai-base-url.py::strips_query_params_when_normalizing_azure_host_urls
- L162 `preserves query params on non-Azure proxy URLs` → **REVIEWED** tests/reference/azure-openai-base-url.py::preserves_query_params_on_non_azure_proxy_urls
- L167 `throws on invalid URLs` → **REVIEWED** tests/reference/azure-openai-base-url.py::throws_on_invalid_urls
- L177 `clamps prompt_cache_key to OpenAI's 64-character limit` → **REVIEWED** tests/reference/azure-openai-base-url.py::clamps_prompt_cache_key
- L188 `disables server-side response storage` → **REVIEWED** tests/reference/azure-openai-base-url.py::disables_server_side_response_storage
- L198 `honors supportsStrictMode: false` → **REVIEWED** tests/reference/azure-openai-base-url.py::honors_supports_strict_mode_false
- L224 `builds correct default URL from AZURE_OPENAI_RESOURCE_NAME` → **REVIEWED** tests/reference/azure-openai-base-url.py::builds_default_url_from_resource_name
- L234 `forwards parsed events in order before normalizing the response` → **REVIEWED** tests/reference/azure-openai-base-url.py::forwards_provider_stream_events
- L266 `uses pi's User-Agent by default` → **REVIEWED** tests/reference/azure-openai-base-url.py::uses_pi_user_agent_by_default
- L270 `lets explicit headers override the default User-Agent` → **REVIEWED** tests/reference/azure-openai-base-url.py::lets_explicit_headers_override_user_agent

| `azure-openai-responses-reasoning-replay.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/ai/test/azure-openai-responses-reasoning-replay.test.ts`:

- L83 `preserves existing encrypted_content from output_item.done` → **UNVERIFIED** —
- L111 `fills encrypted_content when output_item.done omitted it` → **UNVERIFIED** —

| `azure-openai-tool-choice.test.ts` | 2 | RUST | 0/0/2/0/0 |

Cases in `packages/ai/test/azure-openai-tool-choice.test.ts`:

- L21 `forwards provider-specific tool choice while preserving tool definitions` → **DIFF** [tests/events.rs::openai_direct_tool_choice_preserves_tool_definitions](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L51 `forwards provider-neutral tool choice from simple options` → **DIFF** [tests/events.rs::openai_direct_tool_choice_preserves_tool_definitions](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)

| `baseten-models.test.ts` | 5 | PARTIAL | 0/0/0/0/5 |

Cases in `packages/ai/test/baseten-models.test.ts`:

- L17 `keeps both GLM 5.2 endpoints text-only` → **UNVERIFIED** —
- L22 `models Kimi K2.6 reasoning as an explicit off/on toggle` → **UNVERIFIED** —
- L59 `sends Baseten chat_template_args with reasoning effort` → **UNVERIFIED** —
- L80 `disables Baseten opt-in reasoning when thinking is off` → **UNVERIFIED** —
- L100 `resolves BASETEN_API_KEY from the environment` → **UNVERIFIED** —

| `bedrock-cache-write-1h-cost.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/bedrock-cache-write-1h-cost.test.ts`:

- L68 `prices the 1h cache details at 2x while preserving the total cache write` → **UNVERIFIED** —

| `bedrock-convert-messages.test.ts` | 12 | PARTIAL | 0/0/0/0/12 |

Cases in `packages/ai/test/bedrock-convert-messages.test.ts`:

- L101 `gates native strict tool use by model capability` → **UNVERIFIED** —
- L129 `preserves empty property names in streamed tool arguments` → **UNVERIFIED** —
- L178 `skips unknown user content blocks instead of throwing` → **UNVERIFIED** —
- L197 `skips unknown assistant content blocks instead of throwing` → **UNVERIFIED** —
- L228 `replaces user messages with only unknown content blocks with a placeholder` → **UNVERIFIED** —
- L243 `replaces blank user string content with a placeholder` → **UNVERIFIED** —
- L253 `filters blank user text blocks when other content remains` → **UNVERIFIED** —
- L272 `replaces user content emptied by surrogate sanitization with a placeholder` → **UNVERIFIED** —
- L282 `skips assistant text blocks emptied by surrogate sanitization` → **UNVERIFIED** —
- L308 `replaces blank tool result content with a placeholder` → **UNVERIFIED** —
- L328 `skips assistant messages with only unknown content blocks` → **UNVERIFIED** —
- L354 `removes empty property names only from replayed Bedrock input` → **UNVERIFIED** —

| `bedrock-credentials.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/ai/test/bedrock-credentials.test.ts`:

- L71 `prefers explicit and scoped profiles over ambient AWS access keys` → **UNVERIFIED** —
- L87 `uses ambient AWS access keys when no profile is configured` → **UNVERIFIED** —
- L101 `uses ambient AWS access keys when only an ambient profile is set` → **UNVERIFIED** —

| `bedrock-custom-headers.test.ts` | 6 | RUST | 0/0/0/0/6 |

Cases in `packages/ai/test/bedrock-custom-headers.test.ts`:

- L90 `VC1: registers a build-step middleware that injects the caller header (happy path)` → **UNVERIFIED** —
- L110 `VC2: skips reserved headers case-insensitively while applying allowed ones` → **UNVERIFIED** —
- L154 `VC3: registers no middleware when headers is undefined` → **UNVERIFIED** —
- L160 `VC3: registers no middleware when headers is empty` → **UNVERIFIED** —
- L166 `VC3 (structural guard): passes through unchanged when the request has no headers` → **UNVERIFIED** —
- L185 `VC4: streamSimpleBedrock forwards headers end-to-end (regression guard)` → **UNVERIFIED** —

| `bedrock-endpoint-resolution.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/ai/test/bedrock-endpoint-resolution.test.ts`:

- L97 `assigns eu-central-1 runtime URLs to built-in EU inference profiles` → **UNVERIFIED** —
- L103 `does not pin standard AWS endpoints when AWS_REGION is configured` → **UNVERIFIED** —
- L113 `derives region from a built-in EU endpoint when no region or profile is configured` → **UNVERIFIED** —
- L122 `handles missing regions for explicit, scoped, and ambient profiles` → **UNVERIFIED** —
- L145 `still passes custom Bedrock endpoints through to the SDK client` → **UNVERIFIED** —
- L159 `extracts region from inference profile ARN regardless of AWS_REGION` → **UNVERIFIED** —
- L172 `extracts region from GovCloud inference profile ARN` → **UNVERIFIED** —
- L185 `preserves ambient AWS auth for custom model IDs through compat dispatch` → **UNVERIFIED** —
- L200 `uses the generic API key option as a Bedrock bearer token` → **UNVERIFIED** —

| `bedrock-error-metadata.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/ai/test/bedrock-error-metadata.test.ts`:

- L103 `records status, error code and request id for a non-2xx from client.send()` → **UNVERIFIED** —
- L120 `leaves errorMessage untouched so retry classification is unaffected` → **UNVERIFIED** —
- L132 `reports only the request id for a modeled mid-stream exception` → **UNVERIFIED** —
- L142 `captures the error code for an unmodeled mid-stream error` → **UNVERIFIED** —
- L154 `does not report a transport failure name as a provider error code` → **UNVERIFIED** —
- L163 `emits no diagnostic when the failure carries no provider metadata` → **UNVERIFIED** —
- L173 `emits no diagnostic for an aborted turn` → **UNVERIFIED** —
- L189 `drops header-derived values that exceed the length bound` → **UNVERIFIED** —
- L200 `omits the SDK's Unknown placeholder instead of reporting it as a code` → **UNVERIFIED** —

| `bedrock-models.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/bedrock-models.test.ts`:

- L27 `should get all available Bedrock models` → **UNVERIFIED** —
- L32 `exposes Claude Opus 5 through an inference profile only` → **UNVERIFIED** —
- L39 `should make a simple request with ${model.id}` → **UNVERIFIED** —

| `bedrock-raw-stop-reason.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/ai/test/bedrock-raw-stop-reason.test.ts`:

- L72 `forwards SDK stream items in order before normalizing them` → **UNVERIFIED** —
- L97 `forwards SDK error items before reporting them` → **UNVERIFIED** —
- L115 `preserves raw Bedrock stop reasons for successful stops` → **UNVERIFIED** —
- L125 `preserves raw Bedrock stop reasons for provider error stops` → **UNVERIFIED** —

| `bedrock-redacted-reasoning.test.ts` | 6 | PARTIAL | 0/0/0/0/6 |

Cases in `packages/ai/test/bedrock-redacted-reasoning.test.ts`:

- L137 `does not fail the stream when reasoning arrives as redactedContent` → **UNVERIFIED** —
- L148 `preserves the encrypted reasoning payload on the assistant message` → **UNVERIFIED** —
- L164 `encodes the payload when the stream never sends contentBlockStop` → **UNVERIFIED** —
- L185 `joins encrypted reasoning split across deltas` → **UNVERIFIED** —
- L203 `replays redacted reasoning as reasoningContent.redactedContent` → **UNVERIFIED** —
- L232 `replays redacted reasoning before the toolUse block it belongs to` → **UNVERIFIED** —

| `bedrock-response-headers.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/bedrock-response-headers.test.ts`:

- L37 `forwards raw Smithy response headers to onResponse` → **UNVERIFIED** —

| `bedrock-thinking-payload.test.ts` | 13 | PARTIAL | 0/0/0/0/13 |
| `cache-retention.test.ts` | 11 | PARTIAL | 0/0/0/0/11 |

Cases in `packages/ai/test/cache-retention.test.ts`:

- L99 `should add ttl for non-api.anthropic.com baseUrl by default` → **UNVERIFIED** —
- L138 `should omit ttl when supportsLongCacheRetention is false` → **UNVERIFIED** —
- L167 `should omit cache_control when cacheRetention is none` → **UNVERIFIED** —
- L191 `should add cache_control to string user messages` → **UNVERIFIED** —
- L217 `should set 1h cache TTL when cacheRetention is long` → **UNVERIFIED** —
- L295 `should set prompt_cache_retention for non-api.openai.com baseUrl by default` → **UNVERIFIED** —
- L327 `should omit prompt_cache_retention when supportsLongCacheRetention is false` → **UNVERIFIED** —
- L355 `should omit prompt_cache_key and disable implicit writes when cacheRetention is none` → **UNVERIFIED** —
- L382 `should omit prompt_cache_options for models that reject it` → **UNVERIFIED** —
- L457 `should set prompt_cache_retention for non-api.openai.com baseUrl by default` → **UNVERIFIED** —
- L482 `should omit prompt_cache_retention when supportsLongCacheRetention is false` → **UNVERIFIED** —

| `classifier-models.test.ts` | 4 | PARTIAL | 4/0/0/0/0 |

Cases in `packages/ai/test/classifier-models.test.ts`:

- L53 `keeps chat and classifier entries with the same provider and id separate` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L94 `rejects chat models at the classifier entry point at runtime` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L114 `exposes Jev only through classifier catalog accessors` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L165 `routes OpenRouter classifier models through the System One API` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `cloudflare-ai-binding.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/cloudflare-ai-binding.test.ts`:

- L26 `passes requests to the binding untouched` → **UNVERIFIED** —
- L64 `rejects a binding with no fetch() at construction, not on first request` → **UNVERIFIED** —
- L70 `keeps SDK placeholder auth off the wire when paired with null auth headers` → **UNVERIFIED** —

| `cloudflare-stream.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/cloudflare-stream.test.ts`:

- L23 `materializes the model endpoint before dispatch` → **UNVERIFIED** —
- L49 `keeps placeholders when the provider env does not resolve them` → **UNVERIFIED** —

| `cloudflare-workers-ai-system-one.test.ts` | 4 | RUST | 4/0/0/0/0 |

Cases in `packages/ai/test/cloudflare-workers-ai-system-one.test.ts`:

- L59 `exposes Jev only through classifier catalog accessors` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L66 `runs Jev through the account-scoped /ai/run endpoint` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L90 `reports runs that did not complete` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L101 `reports Cloudflare envelope errors` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `compat-env.test.ts` | 1 | PARTIAL | 1/0/0/0/0 |

Cases in `packages/ai/test/compat-env.test.ts`:

- L46 `dispatches unknown providers through the legacy API registry` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `constrained-sampling.test.ts` | 7 | RUST | 0/0/7/0/0 |

Cases in `packages/ai/test/constrained-sampling.test.ts`:

- L90 `converts supported constraints and falls back when unsupported` → **DIFF** [tests/events.rs::mistral_direct_tool_schemas_honor_explicit_constrained_sampling](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L129 `derives strict provider schemas without changing tool definitions` → **DIFF** [tests/events.rs::mistral_direct_tool_schemas_honor_explicit_constrained_sampling](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L156 `falls back or rejects schemas that cannot be safely converted` → **DIFF** [tests/events.rs::mistral_direct_tool_schemas_honor_explicit_constrained_sampling](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L201 `replays grammar calls as custom Responses items` → **DIFF** [tests/events.rs::mistral_direct_tool_schemas_honor_explicit_constrained_sampling](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L260 `drops foreign item ids when replaying grammar calls as custom Responses items` → **DIFF** [tests/events.rs::mistral_direct_tool_schemas_honor_explicit_constrained_sampling](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L293 `keeps grammar input JSON deltas append-only` → **DIFF** [tests/events.rs::mistral_direct_tool_schemas_honor_explicit_constrained_sampling](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)
- L305 `starts custom Responses tool calls with their initial input` → **DIFF** [tests/events.rs::mistral_direct_tool_schemas_honor_explicit_constrained_sampling](../tests/events.rs) + DIFF: [provider-tool-sampling.py](../tests/reference/provider-tool-sampling.py)

| `context-estimate.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/context-estimate.test.ts`:

- L45 `ignores stale assistant usage after a newer message is inserted before it` → **UNVERIFIED** —
- L64 `uses assistant usage again after a response to the inserted context` → **UNVERIFIED** —

| `context-overflow.test.ts` | 32 | RUST | 0/0/0/0/32 |
| `cross-provider-handoff.test.ts` | 0 | RUST | 0/0/0/0/0 |

Cases in `packages/ai/test/cross-provider-handoff.test.ts`:


| `empty.test.ts` | 104 | DIFF | 104/0/0/0/0 |

Cases in `packages/ai/test/empty.test.ts`:

- L150 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Google Provider Empty Messages
- L154 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Google Provider Empty Messages
- L158 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Google Provider Empty Messages
- L162 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Google Provider Empty Messages
- L170 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Completions Provider Empty Messages
- L174 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Completions Provider Empty Messages
- L178 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Completions Provider Empty Messages
- L182 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Completions Provider Empty Messages
- L190 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Responses Provider Empty Messages
- L194 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Responses Provider Empty Messages
- L198 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Responses Provider Empty Messages
- L202 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::OpenAI Responses Provider Empty Messages
- L212 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Azure OpenAI Responses Provider Empty Messages
- L216 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Azure OpenAI Responses Provider Empty Messages
- L220 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Azure OpenAI Responses Provider Empty Messages
- L224 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Azure OpenAI Responses Provider Empty Messages
- L232 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Anthropic Provider Empty Messages
- L236 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Anthropic Provider Empty Messages
- L240 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Anthropic Provider Empty Messages
- L244 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Anthropic Provider Empty Messages
- L252 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::xAI Provider Empty Messages
- L256 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::xAI Provider Empty Messages
- L260 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::xAI Provider Empty Messages
- L264 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::xAI Provider Empty Messages
- L272 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Groq Provider Empty Messages
- L276 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Groq Provider Empty Messages
- L280 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Groq Provider Empty Messages
- L284 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Groq Provider Empty Messages
- L292 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Cerebras Provider Empty Messages
- L296 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Cerebras Provider Empty Messages
- L300 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Cerebras Provider Empty Messages
- L304 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Cerebras Provider Empty Messages
- L312 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare Workers AI Provider Empty Messages
- L316 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare Workers AI Provider Empty Messages
- L320 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare Workers AI Provider Empty Messages
- L324 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare Workers AI Provider Empty Messages
- L332 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare AI Gateway Provider Empty Messages
- L336 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare AI Gateway Provider Empty Messages
- L340 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare AI Gateway Provider Empty Messages
- L344 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Cloudflare AI Gateway Provider Empty Messages
- L352 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Hugging Face Provider Empty Messages
- L356 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Hugging Face Provider Empty Messages
- L360 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Hugging Face Provider Empty Messages
- L364 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Hugging Face Provider Empty Messages
- L372 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Together AI Provider Empty Messages
- L376 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Together AI Provider Empty Messages
- L380 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Together AI Provider Empty Messages
- L384 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Together AI Provider Empty Messages
- L393 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Baseten Provider Empty Messages
- L397 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Baseten Provider Empty Messages
- L401 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Baseten Provider Empty Messages
- L405 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Baseten Provider Empty Messages
- L413 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::zAI Provider Empty Messages
- L417 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::zAI Provider Empty Messages
- L421 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::zAI Provider Empty Messages
- L425 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::zAI Provider Empty Messages
- L433 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Mistral Provider Empty Messages
- L437 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Mistral Provider Empty Messages
- L441 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Mistral Provider Empty Messages
- L445 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Mistral Provider Empty Messages
- L453 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::MiniMax Provider Empty Messages
- L457 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::MiniMax Provider Empty Messages
- L461 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::MiniMax Provider Empty Messages
- L465 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::MiniMax Provider Empty Messages
- L473 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo (API billing) Provider Empty Messages
- L477 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo (API billing) Provider Empty Messages
- L481 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo (API billing) Provider Empty Messages
- L485 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo (API billing) Provider Empty Messages
- L495 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (CN) Provider Empty Messages
- L499 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (CN) Provider Empty Messages
- L503 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (CN) Provider Empty Messages
- L507 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (CN) Provider Empty Messages
- L518 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (AMS) Provider Empty Messages
- L522 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (AMS) Provider Empty Messages
- L526 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (AMS) Provider Empty Messages
- L530 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (AMS) Provider Empty Messages
- L541 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (SGP) Provider Empty Messages
- L545 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (SGP) Provider Empty Messages
- L549 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (SGP) Provider Empty Messages
- L553 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Xiaomi MiMo Token Plan (SGP) Provider Empty Messages
- L562 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Provider Empty Messages
- L566 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Provider Empty Messages
- L570 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Provider Empty Messages
- L574 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Provider Empty Messages
- L582 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Individual Provider Empty Messages
- L586 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Individual Provider Empty Messages
- L590 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Individual Provider Empty Messages
- L594 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan Individual Provider Empty Messages
- L602 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan (CN) Provider Empty Messages
- L606 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan (CN) Provider Empty Messages
- L610 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan (CN) Provider Empty Messages
- L614 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Qwen Token Plan (CN) Provider Empty Messages
- L622 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Kimi For Coding Provider Empty Messages
- L626 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Kimi For Coding Provider Empty Messages
- L630 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Kimi For Coding Provider Empty Messages
- L634 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Kimi For Coding Provider Empty Messages
- L642 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Vercel AI Gateway Provider Empty Messages
- L646 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Vercel AI Gateway Provider Empty Messages
- L650 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Vercel AI Gateway Provider Empty Messages
- L654 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Vercel AI Gateway Provider Empty Messages
- L662 `should handle empty content array` → **REVIEWED** tests/reference/empty-message-suite.py::Amazon Bedrock Provider Empty Messages
- L666 `should handle empty string content` → **REVIEWED** tests/reference/empty-message-suite.py::Amazon Bedrock Provider Empty Messages
- L670 `should handle whitespace-only content` → **REVIEWED** tests/reference/empty-message-suite.py::Amazon Bedrock Provider Empty Messages
- L674 `should handle empty assistant message in conversation` → **REVIEWED** tests/reference/empty-message-suite.py::Amazon Bedrock Provider Empty Messages

| `env-api-keys.test.ts` | 7 | PARTIAL | 7/0/0/0/0 |

Cases in `packages/ai/test/env-api-keys.test.ts`:

- L57 `does not treat generic GitHub tokens as GitHub Copilot credentials` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L66 `resolves GitHub Copilot credentials from COPILOT_GITHUB_TOKEN` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L75 `resolves ZAI China Coding Plan credentials from ZAI_CODING_CN_API_KEY` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L82 `reports ANTHROPIC_AUTH_TOKEN but preserves OAuth token API key lookup` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L91 `does not return ANTHROPIC_AUTH_TOKEN as an API key` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L100 `preserves ANTHROPIC_OAUTH_TOKEN as an API key` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L109 `falls back to ANTHROPIC_API_KEY for API key lookup` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `error-body.test.ts` | 16 | RUST | 0/0/0/0/16 |
| `event-stream.test.ts` | 5 | RUST | 5/0/0/0/0 |

Cases in `packages/ai/test/event-stream.test.ts`:

- L6 `drains buffered events in order and ignores events pushed after completion` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L25 `preserves order when events arrive after buffered draining starts` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L44 `delivers events to waiting consumers in registration order` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L61 `drains buffered events after end and resolves the explicit result` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L79 `wakes all waiting consumers when ended without a result` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `faux-provider.test.ts` | 23 | PARTIAL | 23/0/0/0/0 |

Cases in `packages/ai/test/faux-provider.test.ts`:

- L31 `registers a custom provider and estimates usage` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxRegistry::register and with_usage_estimate)
- L49 `supports helper blocks for text, thinking, and tool calls` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxStream::next_event)
- L70 `supports multiple models with per-model reasoning and model-aware factories` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxProvider::from_options and resolve_factory)
- L99 `rewrites api, provider, and model on returned messages` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::clone_message)
- L117 `consumes queued responses in order and errors when exhausted` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/extensions/host.cjs::createFauxRuntime synchronous pendingResponses.shift and FauxRegistry::start)
- L138 `can replace and append queued responses` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/extensions/host.cjs::createFauxRuntime setResponses and appendResponses)
- L161 `supports async response factories` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/extensions/host.cjs::createFauxRuntime resolveResponse and FauxRegistry::start)
- L175 `emits an error when a response factory throws` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/extensions/host.cjs::createFauxRuntime factory_error and FauxRegistry::start)
- L196 `rejects a queued response without a terminal stop reason` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxStream::finish_end)
- L214 `estimates prompt and output tokens from serialized context` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::serialize_context and with_usage_estimate)
- L266 `does not share cache across sessions or requests without sessionId` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::with_usage_estimate)
- L299 `simulates prompt caching per sessionId` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::with_usage_estimate)
- L327 `does not simulate caching when cacheRetention is none` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::with_usage_estimate)
- L347 `streams thinking, text, and partial tool call deltas` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::split_by_token_size and FauxStream::start_block)
- L382 `streams an exact event order for fixed-size chunks` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxStream::next_event)
- L411 `streams multiple tool calls in one message` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxStream::start_block)
- L432 `streams an explicit assistant error message as a terminal error` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxStream::finish_end)
- L457 `streams an explicit assistant aborted message as a terminal error` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::FauxStream::finish_end)
- L482 `supports aborting before the first chunk` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::HostBridge::dispatch abort, StreamControl::abort and FauxStream::next_event)
- L505 `supports aborting mid-text stream when paced` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::HostBridge::dispatch abort, StreamControl::wait and FauxStream::next_event)
- L533 `supports aborting mid-thinking stream when paced` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::HostBridge::dispatch abort, StreamControl::wait and FauxStream::next_event)
- L566 `supports aborting mid-toolcall stream when paced` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::HostBridge::dispatch abort, StreamControl::wait and FauxStream::next_event)
- L607 `unregisters the provider` → **REVIEWED** src/extensions/host.cjs::registerFauxProvider (rust: src/faux.rs::registerFauxProvider().unregister -> unregisterApiProviders; captured cores keep Rust registration state)

| `fetch-option.test.ts` | 6 | PARTIAL | 6/0/0/0/0 |

Cases in `packages/ai/test/fetch-option.test.ts`:

- L63 `passes fetch through streamSimple to the Anthropic SDK` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L73 `passes fetch through streamSimple to OpenAI SDK adapters` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L103 `uses fetch for Mistral, Codex SSE, and pi-messages HTTP requests` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L124 `rejects custom fetch for Google adapters instead of silently bypassing it` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L142 `allows Google adapters to receive globalThis.fetch explicitly` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L161 `uses fetch for image generation` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `fireworks-model-generation.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/ai/test/fireworks-model-generation.test.ts`:

- L68 `combines upstream effort and toggle metadata with narrow corrections` → **UNVERIFIED** —
- L108 `automatically sends native effort for newly cataloged Messages models` → **UNVERIFIED** —
- L129 `does not infer adaptive thinking from toggle, budget, or missing metadata` → **UNVERIFIED** —
- L144 `prefers updated upstream efforts over fixed maps and the Qwen fallback` → **UNVERIFIED** —

| `fireworks-models.test.ts` | 16 | PARTIAL | 0/0/0/0/16 |
| `generate-models-strict.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/generate-models-strict.test.ts`:

- L16 `fails before mutating generated data when an Individual model loses tool support` → **UNVERIFIED** —

| `github-copilot-anthropic.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/github-copilot-anthropic.test.ts`:

- L59 `applies Copilot-specific adaptive thinking effort overrides` → **UNVERIFIED** —
- L83 `uses Bearer auth, Copilot headers, and valid Anthropic Messages payload` → **UNVERIFIED** —
- L117 `omits interleaved-thinking beta for adaptive-thinking models` → **UNVERIFIED** —

| `github-copilot-oauth.test.ts` | 13 | RUST | 0/0/0/0/13 |
| `google-raw-stop-reason.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/ai/test/google-raw-stop-reason.test.ts`:

- L123 `preserves raw Gemini finish reasons for Google Generative AI errors` → **UNVERIFIED** —
- L138 `preserves raw Gemini finish reasons for Google Vertex errors` → **UNVERIFIED** —
- L253 `uses pi's User-Agent by default` → **UNVERIFIED** —
- L257 `lets explicit headers override the default User-Agent` → **UNVERIFIED** —

| `google-shared-convert-tools.test.ts` | 8 | PARTIAL | 0/0/0/0/8 |

Cases in `packages/ai/test/google-shared-convert-tools.test.ts`:

- L18 `strips JSON Schema meta keys from parameters when useParameters=true` → **UNVERIFIED** —
- L56 `recursively strips nested JSON Schema meta keys` → **UNVERIFIED** —
- L85 `preserves $ref while stripping meta keys` → **UNVERIFIED** —
- L114 `does not mutate the original Tool.parameters object` → **UNVERIFIED** —
- L137 `preserves $schema in parametersJsonSchema when useParameters=false` → **UNVERIFIED** —
- L163 `handles tools without $schema gracefully` → **UNVERIFIED** —
- L187 `uses validated function calling for strict tools on Gemini 3` → **UNVERIFIED** —
- L199 `returns undefined for empty tool list` → **UNVERIFIED** —

| `google-shared-gemini3-unsigned-tool-call.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/ai/test/google-shared-gemini3-unsigned-tool-call.test.ts`:

- L100 `does not add skip_thought_signature_validator for unsigned Google Gen AI tool calls` → **UNVERIFIED** —
- L118 `does not add skip_thought_signature_validator for unsigned Vertex tool calls` → **UNVERIFIED** —
- L130 `preserves valid thoughtSignature when present for the same provider and model` → **UNVERIFIED** —
- L142 `does not add a thoughtSignature for non-Gemini-3 models` → **UNVERIFIED** —

| `google-shared-image-tool-result-routing.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/ai/test/google-shared-image-tool-result-routing.test.ts`:

- L80 `keeps separate synthetic image turn for Gemini 2.x Google API models` → **UNVERIFIED** —
- L91 `nests image tool results for Gemini 3 Google API models` → **UNVERIFIED** —

| `google-shared-retry.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/google-shared-retry.test.ts`:

- L14 `retries a headers-less SDK error with a retryable status` → **UNVERIFIED** —
- L25 `does not retry when maxRetries is unset` → **UNVERIFIED** —
- L33 `does not retry a non-retryable status` → **UNVERIFIED** —

| `google-shared-signed-empty-blocks.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/ai/test/google-shared-signed-empty-blocks.test.ts`:

- L59 `keeps a signed empty thinking block so its signature is echoed back` → **UNVERIFIED** —
- L76 `keeps a signed empty text block the same way` → **UNVERIFIED** —
- L92 `still drops unsigned empty blocks` → **UNVERIFIED** —
- L109 `still drops signed empty blocks from a different provider/model (signature unusable)` → **UNVERIFIED** —

| `google-thinking-disable.test.ts` | 7 | RUST | 0/0/0/0/7 |

Cases in `packages/ai/test/google-thinking-disable.test.ts`:

- L93 `disables thinking for budget-based reasoning models` → **UNVERIFIED** —
- L99 `disables thinking for adaptive reasoning models` → **UNVERIFIED** —
- L107 `disables thinking for Gemini 2.5` → **UNVERIFIED** —
- L111 `disables thinking for Gemini 3.x` → **UNVERIFIED** —
- L115 `does not error when thinking is off for Gemini 3.1 Pro` → **UNVERIFIED** —
- L147 `disables thinking for Responses reasoning models` → **UNVERIFIED** —
- L155 `disables thinking for Qwen 3.5 reasoning models` → **UNVERIFIED** —

| `google-thinking-level-map.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/ai/test/google-thinking-level-map.test.ts`:

- L101 `exhaustively resolves supported logical levels and mapping values` → **UNVERIFIED** —
- L178 `honors uppercase provider values for standard Google Generative AI levels` → **UNVERIFIED** —
- L184 `uses mapped Google Generative AI levels for token budgets` → **UNVERIFIED** —
- L192 `maps Google Vertex extended levels` → **UNVERIFIED** —
- L198 `uses mapped Google Vertex levels for token budgets` → **UNVERIFIED** —

| `google-thinking-signature.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/ai/test/google-thinking-signature.test.ts`:

- L5 `treats part.thought === true as thinking` → **UNVERIFIED** —
- L10 `does not treat thoughtSignature alone as thinking` → **UNVERIFIED** —
- L18 `does not treat empty/missing signatures as thinking if thought is not set` → **UNVERIFIED** —
- L23 `preserves the existing signature when subsequent deltas omit thoughtSignature` → **UNVERIFIED** —
- L34 `updates the signature when a new non-empty signature arrives` → **UNVERIFIED** —

| `google-vertex-api-key-resolution.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/ai/test/google-vertex-api-key-resolution.test.ts`:

- L75 `falls back to ADC when options.apiKey is a placeholder marker` → **UNVERIFIED** —
- L94 `falls back to ADC when options.apiKey is the gcp-vertex-credentials marker` → **UNVERIFIED** —
- L113 `falls back to ADC when GOOGLE_CLOUD_API_KEY is a placeholder marker` → **UNVERIFIED** —
- L133 `still uses the API key client for real API keys` → **UNVERIFIED** —
- L150 `does not forward generated Vertex base URL placeholders` → **UNVERIFIED** —
- L164 `lets explicit headers override the default User-Agent` → **UNVERIFIED** —
- L179 `forwards custom baseUrl to the ADC client` → **UNVERIFIED** —
- L201 `forwards custom baseUrl to the API key client` → **UNVERIFIED** —
- L221 `does not append apiVersion when custom baseUrl already includes one` → **UNVERIFIED** —

| `image-model-data.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/ai/test/image-model-data.test.ts`:

- L47 `emits image-only models from the image listing as image models` → **UNVERIFIED** —
- L62 `emits separate chat and image entries for an id that supports both operations` → **UNVERIFIED** —
- L71 `ignores listed models that neither support tools nor emit images` → **UNVERIFIED** —
- L82 `emits decision models as System One classifier models` → **UNVERIFIED** —

| `image-tool-result.test.ts` | 38 | PARTIAL | 2/0/0/0/36 |

Cases in `packages/ai/test/image-tool-result.test.ts`:

- L213 `should handle tool result with only image` → **UNVERIFIED** —
- L217 `should handle tool result with text and image` → **UNVERIFIED** —
- L230 `should handle tool result with only image` → **UNVERIFIED** —
- L234 `should handle tool result with text and image` → **UNVERIFIED** —
- L242 `should handle tool result with only image` → **UNVERIFIED** —
- L246 `should handle tool result with text and image` → **UNVERIFIED** —
- L256 `should handle tool result with only image` → **UNVERIFIED** —
- L260 `should handle tool result with text and image` → **UNVERIFIED** —
- L268 `should handle tool result with only image` → **UNVERIFIED** —
- L272 `should handle tool result with text and image` → **UNVERIFIED** —
- L280 `should handle tool result with only image` → **REVIEWED** tests/reference/live-openrouter-tool-images.py::run_host
- L284 `should handle tool result with text and image` → **REVIEWED** tests/reference/live-openrouter-tool-images.py::run_host
- L292 `should handle tool result with only image` → **UNVERIFIED** —
- L296 `should handle tool result with text and image` → **UNVERIFIED** —
- L305 `should handle tool result with only image` → **UNVERIFIED** —
- L309 `should handle tool result with text and image` → **UNVERIFIED** —
- L318 `should handle tool result with only image` → **UNVERIFIED** —
- L322 `should handle tool result with text and image` → **UNVERIFIED** —
- L330 `should handle tool result with only image` → **UNVERIFIED** —
- L341 `should handle tool result with text and image` → **UNVERIFIED** —
- L351 `should handle tool result with only image` → **UNVERIFIED** —
- L357 `should handle tool result with text and image` → **UNVERIFIED** —
- L368 `should handle tool result with only image` → **UNVERIFIED** —
- L374 `should handle tool result with text and image` → **UNVERIFIED** —
- L385 `should handle tool result with only image` → **UNVERIFIED** —
- L391 `should handle tool result with text and image` → **UNVERIFIED** —
- L400 `should handle tool result with only image` → **UNVERIFIED** —
- L404 `should handle tool result with text and image` → **UNVERIFIED** —
- L412 `should handle tool result with only image` → **UNVERIFIED** —
- L416 `should handle tool result with text and image` → **UNVERIFIED** —
- L424 `should handle tool result with only image` → **UNVERIFIED** —
- L428 `should handle tool result with text and image` → **UNVERIFIED** —
- L436 `should handle tool result with only image` → **UNVERIFIED** —
- L440 `should handle tool result with text and image` → **UNVERIFIED** —
- L448 `should handle tool result with only image` → **UNVERIFIED** —
- L452 `should handle tool result with text and image` → **UNVERIFIED** —
- L460 `should handle tool result with only image` → **UNVERIFIED** —
- L464 `should handle tool result with text and image` → **UNVERIFIED** —

| `images-models.test.ts` | 13 | PARTIAL | 13/0/0/0/0 |

Cases in `packages/ai/test/images-models.test.ts`:

- L125 `treats models without a type as chat models` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L144 `lists models without a type as chat models at createProvider boundaries` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L165 `lists chat, image, and all models through typed accessors` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L189 `splits available models by type` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L202 `resolves auth through the provider and merges it into image requests; explicit options win` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L220 `merges provider-resolved env and applies header transforms` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L263 `returns error results instead of rejecting` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L311 `rejects chat models at the image entry point at runtime` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L321 `rejects image models at the stream entry points at runtime` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L331 `requires at least one concrete operation implementation` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L347 `supports dynamic providers listing image models via refresh` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L374 `keeps existing built-in and compat model reads chat-only` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L389 `builtinModels exposes OpenRouter image models under the openrouter provider` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `images.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/images.test.ts`:

- L57 `should generate a basic image` → **UNVERIFIED** —
- L61 `should handle image input` → **UNVERIFIED** —

| `interleaved-thinking.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/ai/test/interleaved-thinking.test.ts`:

- L123 `should do interleaved thinking on Claude Opus 4.5` → **UNVERIFIED** —
- L128 `should do interleaved thinking on Claude Opus 4.6` → **UNVERIFIED** —
- L135 `should do interleaved thinking on Claude Opus 4.5` → **UNVERIFIED** —
- L140 `should do interleaved thinking on Claude Opus 4.6` → **UNVERIFIED** —

| `kimi-coding-oauth.test.ts` | 6 | RUST | 0/0/0/0/6 |

Cases in `packages/ai/test/kimi-coding-oauth.test.ts`:

- L52 `logs in with the device authorization flow` → **UNVERIFIED** —
- L121 `fails when the device code expires` → **UNVERIFIED** —
- L143 `fails when the user denies the login` → **UNVERIFIED** —
- L165 `honors the KIMI_CODE_OAUTH_HOST override` → **UNVERIFIED** —
- L194 `refreshes tokens and returns a Bearer header for requests` → **UNVERIFIED** —
- L231 `retries refresh on 429 and fails unauthorized on invalid_grant` → **UNVERIFIED** —

| `lax-message-content.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/lax-message-content.test.ts`:

- L31 `normalizes null/missing content to an empty array instead of crashing` → **UNVERIFIED** —

| `lazy-module-load.test.ts` | 5 | TS-ONLY / N-A | 0/0/0/5/0 |

Cases in `packages/ai/test/lazy-module-load.test.ts`:

- L60 `does not load provider SDKs when importing the root barrel` → **TS-ONLY** Asserts Node/TypeScript lazy module loading; Rust binary has no JS module graph (extension host loading covered separately in resources.rs).
- L65 `does not load provider SDKs when building all builtin providers` → **TS-ONLY** Asserts Node/TypeScript lazy module loading; Rust binary has no JS module graph (extension host loading covered separately in resources.rs).
- L74 `does not load provider SDKs when importing the compat entrypoint` → **TS-ONLY** Asserts Node/TypeScript lazy module loading; Rust binary has no JS module graph (extension host loading covered separately in resources.rs).
- L81 `loads only the Anthropic SDK when streaming through the lazy API wrapper` → **TS-ONLY** Asserts Node/TypeScript lazy module loading; Rust binary has no JS module graph (extension host loading covered separately in resources.rs).
- L103 `loads only the Anthropic SDK when dispatching through streamSimple` → **TS-ONLY** Asserts Node/TypeScript lazy module loading; Rust binary has no JS module graph (extension host loading covered separately in resources.rs).

| `llama-cpp-classify.test.ts` | 15 | PARTIAL | 15/0/0/0/0 |

Cases in `packages/ai/test/llama-cpp-classify.test.ts`:

- L117 `answers choice, bool and score questions from label log-probabilities` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L157 `repeats the state around all questions and ends with this question's labels` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L201 `shares everything before the final question across the questions of a request` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L216 `divides label log-probabilities by the temperature` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L229 `rejects non-positive temperatures before sending requests` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L238 `retries deeper readouts when a label is missing and fails without inventing zeros` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L257 `closes a reasoning block the template leaves open` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L269 `reads labels in reply position and rejects labels that are not one token` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L292 `caches label tokens per server and model` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L306 `validates option counts before sending requests` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L325 `passes completion payloads and responses through the request hooks` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L352 `reports server errors and cancellation` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L373 `rejects models for other classifier APIs` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L381 `derives the server root from OpenAI-compatible base URLs` → **REVIEWED** tests/reference/llama-classifier-suite.py
- L387 `computes TypeSafe's confidence and expected scores` → **REVIEWED** tests/reference/llama-classifier-suite.py

| `max-thinking.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/max-thinking.test.ts`:

- L15 `is opt-in for ordinary reasoning models` → **UNVERIFIED** —
- L51 `supports a hole between high and max` → **UNVERIFIED** —

| `message-types.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/message-types.test.ts`:

- L14 `preserves JSON-compatible detail types without requiring index signatures` → **UNVERIFIED** —
- L49 `rejects non-JSON detail types` → **UNVERIFIED** —

| `meta-oauth.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/ai/test/meta-oauth.test.ts`:

- L39 `logs in with the device flow and mints a Model API key` → **UNVERIFIED** —
- L105 `re-mints the API key from the stored identity token on refresh` → **UNVERIFIED** —
- L131 `reports the setup URL when Meta issues no key` → **UNVERIFIED** —
- L144 `uses the minted key as the request api key` → **UNVERIFIED** —

| `mistral-http-transport.test.ts` | 10 | RUST | 9/0/0/0/1 |

Cases in `packages/ai/test/mistral-http-transport.test.ts`:

- L40 `serializes SDK-style payloads to the Mistral wire format` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L161 `serializes assistant thinking, tool calls, and tool results for replay` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L238 `parses native thinking, text, fragmented tool calls, and cached-token usage` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L327 `ignores empty content deltas` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L367 `forwards each parsed SSE payload before normalizing it` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L402 `parses SSE and UTF-8 sequences split across transport chunks` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L421 `honors case-insensitive header overrides and explicit affinity suppression` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L447 `aborts while waiting for an SSE chunk` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L472 `applies the request timeout while waiting for an SSE chunk` → **UNVERIFIED** —
- L495 `preserves HTTP status and response bodies in errors` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `mistral-raw-stop-reason.test.ts` | 3 | RUST | 3/0/0/0/0 |

Cases in `packages/ai/test/mistral-raw-stop-reason.test.ts`:

- L35 `preserves raw Mistral finish reasons for successful stops` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L46 `preserves raw Mistral finish reasons for provider error stops` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L57 `treats unknown Mistral finish reasons as provider error stops` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `mistral-reasoning-mode.test.ts` | 10 | RUST | 0/0/0/0/10 |

Cases in `packages/ai/test/mistral-reasoning-mode.test.ts`:

- L74 `uses prompt_mode for reasoning models without a thinking level map (Magistral)` → **UNVERIFIED** —
- L81 `omits reasoning controls for Magistral when thinking is off` → **UNVERIFIED** —
- L92 `uses reasoning_effort when thinking is enabled` → **UNVERIFIED** —
- L99 `clamps unsupported levels to a supported effort` → **UNVERIFIED** —
- L105 `sends reasoning_effort none when thinking is off` → **UNVERIFIED** —
- L114 `sends max for GLM-5.2` → **UNVERIFIED** —
- L128 `maps medium to high` → **UNVERIFIED** —
- L136 `omits reasoning controls for non-reasoning models` → **UNVERIFIED** —
- L143 `uses the session id as prompt cache key` → **UNVERIFIED** —
- L151 `omits prompt cache key when cache retention is disabled` → **UNVERIFIED** —

| `mistral-tool-schema.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/mistral-tool-schema.test.ts`:

- L18 `strips TypeBox symbol keys before the SDK validates tool schemas` → **UNVERIFIED** —

| `model-catalog-types.test.ts` | 3 | TS-ONLY / N-A | 0/0/0/3/0 |

Cases in `packages/ai/test/model-catalog-types.test.ts`:

- L5 `derives model API, ID, and provider literals from grouped model data` → **TS-ONLY** TypeScript type-level catalog contract; Rust equivalent is models.json schema validation in model_config tests, no TS types to execute.
- L16 `routes GitHub Copilot Grok 4.5 through the Responses API` → **TS-ONLY** TypeScript type-level catalog contract; Rust equivalent is models.json schema validation in model_config tests, no TS types to execute.
- L22 `routes all GitHub Copilot GPT models through the Responses API` → **TS-ONLY** TypeScript type-level catalog contract; Rust equivalent is models.json schema validation in model_config tests, no TS types to execute.

| `model-data-validation.test.ts` | 14 | PARTIAL | 0/0/0/0/14 |
| `model-types.test.ts` | 4 | TS-ONLY / N-A | 0/0/0/4/0 |

Cases in `packages/ai/test/model-types.test.ts`:

- L54 `work through a handwritten provider without getAllModels` → **TS-ONLY** TypeScript type-level model contract; no runtime CLI surface.
- L83 `narrow mixed lists with isModelType` → **TS-ONLY** TypeScript type-level model contract; no runtime CLI surface.
- L92 `return model shapes that can be reassigned within one api` → **TS-ONLY** TypeScript type-level model contract; no runtime CLI surface.
- L105 `are dropped instead of failing the refresh` → **TS-ONLY** TypeScript type-level model contract; no runtime CLI surface.

| `models-entry.test.ts` | 0 | PARTIAL | 0/0/0/0/0 |

Cases in `packages/ai/test/models-entry.test.ts`:


| `models-runtime.test.ts` | 40 | PARTIAL | 40/0/0/0/0 |

Cases in `packages/ai/test/models-runtime.test.ts`:

- L110 `enumerates credential metadata without exposing secrets` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L126 `applies request-wide pricing tiers above the configured input threshold` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L162 `registers, replaces, and deletes providers` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L180 `lists and finds models per provider` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L201 `keeps chat reads independent from the all-model catalog` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L215 `swallows provider source failures for both all-provider and single-provider listing` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L233 `refresh() updates every configured dynamic provider and reports failures` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L274 `restricts refresh work to selected providers` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L294 `restores cached models before waiting for network auth` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L338 `lets providers choose persistent deletion and ephemeral publication atomically` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L379 `persists dynamic catalogs and restores them without network access` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L410 `passes effective API-key credentials and refresh options while skipping unconfigured providers` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L442 `refreshes expired OAuth before refreshing models` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L476 `always gives providers a concrete signal` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L494 `binds model-store waits to the provider refresh signal` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L529 `returns aborted state without reporting cancellation as a provider error` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L547 `stops waiting on abort when a provider ignores its signal` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L584 `rejects late publication from a superseded non-cooperative provider` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L631 `passes caller signals to provider auth callbacks` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L663 `stops waiting for non-cooperative auth callbacks` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L718 `cancels queued credential mutations without running them later` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L749 `passes cancellation to OAuth refresh and preserves the previous credential` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L791 `resolves auth: stored credential owns the provider, ambient only when nothing stored` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L820 `checks provider auth without refreshing OAuth and filters available models` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L854 `runs provider login and logout through the credential store` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L872 `a stored credential without a matching handler blocks ambient fallback` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L882 `refreshes expired oauth credentials and persists the rotated credential` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L901 `refreshes oauth credentials with less than five minutes remaining` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L921 `honors a caller's longer OAuth minimum validity` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L941 `rejects with code oauth when refresh fails, preserving the stored credential` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L957 `serializes concurrent OAuth refreshes through store.modify (no double refresh)` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L979 `valid oauth tokens resolve without touching modify` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1004 `wraps credential store failures in ModelsError` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1032 `keeps the underlying reason in wrapped oauth refresh errors` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1054 `wraps api-key auth failures in ModelsError` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1066 `uses explicit request api key and env during provider auth resolution` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1090 `merges resolved auth into stream options; explicit options win per field` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1122 `adds model headers only for model auth and transforms assembled headers once` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1152 `produces an error stream for unknown providers instead of throwing` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L1159 `streams through the provider` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `node-http-proxy.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/ai/test/node-http-proxy.test.ts`:

- L40 `respects NO_PROXY exclusions` → **UNVERIFIED** —
- L48 `resolves HTTP and HTTPS proxy URLs` → **UNVERIFIED** —
- L57 `prefers scoped proxy env aliases before process env aliases` → **UNVERIFIED** —
- L68 `rejects SOCKS and PAC proxy URLs explicitly` → **UNVERIFIED** —
- L77 `handles subdomain wildcards, IPv6, and ports in NO_PROXY` → **UNVERIFIED** —

| `oauth-auth.test.ts` | 13 | PARTIAL | 10/0/0/0/3 |

Cases in `packages/ai/test/oauth-auth.test.ts`:

- L23 `keeps the extension OAuth barrel free of built-in flow implementations` → **UNVERIFIED** —
- L32 `identifies only subscription-backed OAuth flows as subscriptions` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (authShapes)
- L46 `anthropic toAuth derives the api key from the access token` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (oauth:anthropic)
- L51 `OpenAI exposes ChatGPT OAuth alongside API-key auth` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (authShapes, oauth:openai)
- L61 `openai-codex toAuth derives the api key from the access token` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (oauth:openai-codex)
- L66 `openrouter derives the api key and keeps the permanent credential on refresh` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (openrouterPermanentCredential)
- L72 `xAI toAuth derives the api key from the access token` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (oauth:xai)
- L77 `github-copilot toAuth derives baseUrl from the token proxy endpoint` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (oauth:github-copilot)
- L83 `github-copilot toAuth falls back to the enterprise domain, then the individual endpoint` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (oauth:github-copilot)
- L102 `anthropic refresh exchanges the refresh token and returns a typed credential` → **UNVERIFIED** —
- L120 `github-copilot refresh preserves the enterprise domain` → **UNVERIFIED** —
- L149 `resolves stored anthropic oauth credentials via the lazy flow import` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (oauth:anthropic stored)
- L167 `resolves stored github-copilot oauth credentials including per-credential baseUrl` → **REVIEWED** tests/reference/package-sdk-provider-callbacks.py (oauth:github-copilot stored)

| `oauth-callback-server.test.ts` | 12 | PARTIAL | 0/0/0/0/12 |

Cases in `packages/ai/test/oauth-callback-server.test.ts`:

- L52 `ignores stray requests and resolves with the completed code` → **UNVERIFIED** —
- L80 `uses the redirect host and skips the state check when none is expected` → **UNVERIFIED** —
- L88 `shows completion failures on the page and rejects the wait` → **UNVERIFIED** —
- L103 `rejects the wait when the provider redirects with an error` → **UNVERIFIED** —
- L119 `completes only the first callback` → **UNVERIFIED** —
- L139 `resolves with undefined after cancel` → **UNVERIFIED** —
- L147 `rejects the wait on abort and on timeout` → **UNVERIFIED** —
- L161 `fails instead of picking another port when the requested port is taken` → **UNVERIFIED** —
- L175 `returns the browser callback and aborts the manual prompt` → **UNVERIFIED** —
- L202 `returns pasted input and stops waiting for the browser` → **UNVERIFIED** —
- L225 `uses only the manual prompt without a callback server` → **UNVERIFIED** —
- L237 `propagates manual prompt failures` → **UNVERIFIED** —

| `oauth-device-code.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/ai/test/oauth-device-code.test.ts`:

- L11 `polls immediately and returns the completed value` → **UNVERIFIED** —
- L44 `can wait before the first poll` → **UNVERIFIED** —
- L68 `increases the interval by 5 seconds after slow_down without a server interval` → **UNVERIFIED** —
- L98 `honors a server-provided slow_down interval` → **UNVERIFIED** —
- L131 `cancels an in-flight wait` → **UNVERIFIED** —

| `openai-chatgpt-oauth.test.ts` | 6 | PARTIAL | 0/0/0/0/6 |

Cases in `packages/ai/test/openai-chatgpt-oauth.test.ts`:

- L74 `registers a user-owned client and stores its issued ID and granted scopes` → **UNVERIFIED** —
- L111 `rejects registration without an issued client ID` → **UNVERIFIED** —
- L120 `rejects a token response that did not grant direct token use` → **UNVERIFIED** —
- L130 `requires a device ID before starting authorization` → **UNVERIFIED** —
- L145 `requires refresh responses to rotate the refresh token` → **UNVERIFIED** —
- L154 `refreshes with the credential's issued client ID and stores replacement scopes` → **UNVERIFIED** —

| `openai-codex-cache-affinity-e2e.test.ts` | 0 | PARTIAL | 0/0/0/0/0 |

Cases in `packages/ai/test/openai-codex-cache-affinity-e2e.test.ts`:


| `openai-codex-oauth.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/ai/test/openai-codex-oauth.test.ts`:

- L78 `logs in with the OpenAI Codex device code flow` → **UNVERIFIED** —
- L181 `offers browser login first and uses the selected OpenAI Codex device code flow` → **UNVERIFIED** —
- L267 `cancels when OpenAI Codex login method selection is cancelled` → **UNVERIFIED** —
- L279 `cancels the OpenAI Codex device code flow while waiting` → **UNVERIFIED** —
- L324 `times out the OpenAI Codex device code flow after 15 minutes` → **UNVERIFIED** —
- L367 `treats OpenAI Codex device auth 403 and 404 responses as pending` → **UNVERIFIED** —
- L429 `includes the response body in OpenAI Codex device auth poll failures` → **UNVERIFIED** —
- L457 `does not write token refresh failures to stderr` → **UNVERIFIED** —
- L488 `falls back to the pasted redirect URL when the fixed callback port is taken` → **UNVERIFIED** —

| `openai-codex-stream.test.ts` | 25 | PARTIAL | 25/0/0/0/0 |

Cases in `packages/ai/test/openai-codex-stream.test.ts`:

- L101 `streams SSE responses and forwards raw provider events` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_streams_sse_events_and_text
- L231 `processes a terminal SSE event without a trailing blank line` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_accepts_terminal_sse_event_without_trailing_blank_line
- L261 `completes after response.completed even when the SSE body stays open` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_stops_reading_after_response_completed
- L322 `maps response.incomplete to stopReason length even when the SSE body stays open` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_maps_response_incomplete_to_length
- L382 `aborts SSE fetch after the configured HTTP timeout when response headers do not arrive` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_times_out_while_waiting_for_response_headers
- L438 `aborts SSE body reads after response headers arrive` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_aborts_while_reading_the_response_body
- L546 `sets session-id/x-client-request-id headers and prompt_cache_key when sessionId is provided` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_sends_session_and_cache_headers
- L651 `omits SSE cache affinity when cacheRetention is none` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_omits_cache_affinity_when_retention_is_none
- L702 `clamps prompt_cache_key to OpenAI's 64-character limit` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_clamps_prompt_cache_key_to_64_characters
- L752 `clamps Codex session-id header to 64 characters` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_clamps_session_id_header_to_64_characters
- L800 `preserves gpt-5.5 xhigh reasoning effort from simple options` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_honors_xhigh_reasoning_for_gpt_5_5
- L861 `forwards required tool choice` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_sends_required_tool_choice
- L916 `sets Codex strict mode explicitly and honors constrained sampling` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_sends_strict_tools_and_constrained_sampling
- L1184 `does not set session-id/x-client-request-id headers when sessionId is not provided` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_omits_session_headers_when_session_is_absent
- L1283 `forwards auto transport and raw provider events from streamSimple` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_streams_auto_websocket_events_and_end_turn
- L1414 `scopes cached websockets to the authenticated account` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_scopes_cached_websockets_by_account
- L1514 `closes one-shot websockets when cacheRetention is none` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_closes_one_shot_websockets_when_cache_is_disabled
- L1608 `falls back to SSE when websocket connect does not open before the connect timeout` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_falls_back_to_sse_when_websocket_connect_times_out
- L1695 `reconnects once when the websocket connection limit is reached before output starts` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_reconnects_once_when_websocket_hits_the_connection_limit
- L1753 `falls back to SSE when a websocket is idle before the first event` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_falls_back_to_sse_when_websocket_is_idle_before_first_event
- L1855 `errors when a websocket is idle after the stream started` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_reports_websocket_idle_timeout_after_stream_starts
- L1940 `opens a fresh cached websocket before the backend connection age limit` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_opens_a_fresh_cached_websocket_before_the_age_limit
- L2044 `sends only response input deltas in websocket-cached mode` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_sends_only_input_deltas_on_cached_websocket_continuations
- L2547 `zstd-compresses SSE request bodies` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_compresses_sse_request_bodies_with_zstd
- L2620 `uses exponential backoff across repeated SSE retries without retry headers` → **REVIEWED** src/codex_responses/upstream_stream_tests.rs::upstream_codex_uses_exponential_backoff_without_retry_after

| `openai-completions-cache-control-format.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/ai/test/openai-completions-cache-control-format.test.ts`:

- L130 `applies Anthropic-style cache markers when model compat enables them` → **UNVERIFIED** —
- L156 `preserves Anthropic-style cache markers for OpenRouter Anthropic batch aliases` → **UNVERIFIED** —
- L162 `moves the conversation cache marker to a tool result` → **UNVERIFIED** —
- L203 `omits Anthropic-style cache markers when cacheRetention is none` → **UNVERIFIED** —

| `openai-completions-empty-tools.test.ts` | 11 | RUST | 0/0/0/0/11 |

Cases in `packages/ai/test/openai-completions-empty-tools.test.ts`:

- L62 `omits tools field when context.tools is an empty array` → **UNVERIFIED** —
- L79 `omits tools field when context.tools is undefined` → **UNVERIFIED** —
- L95 `sends default maxTokens` → **UNVERIFIED** —
- L112 `sends explicit maxTokens` → **UNVERIFIED** —
- L129 `clamps default maxTokens to remaining context` → **UNVERIFIED** —
- L146 `clamps explicit maxTokens to remaining context` → **UNVERIFIED** —
- L163 `uses conservative OpenAI-compatible fields for Cloudflare AI Gateway /compat models` → **UNVERIFIED** —
- L200 `resolves Cloudflare AI Gateway base URL through provider auth` → **UNVERIFIED** —
- L214 `preserves inline upstream Authorization for Cloudflare AI Gateway BYOK requests` → **UNVERIFIED** —
- L233 `sends session affinity headers for Workers AI through Cloudflare AI Gateway` → **UNVERIFIED** —
- L253 `still emits tools: [] for Anthropic/LiteLLM proxy when conversation has tool history` → **UNVERIFIED** —

| `openai-completions-prompt-cache.test.ts` | 14 | DIFF | 14/0/0/0/0 |

Cases in `packages/ai/test/openai-completions-prompt-cache.test.ts`:

- L115 `sets prompt_cache_key for direct OpenAI requests when caching is enabled` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-openai, default)
- L122 `sets prompt_cache_retention to 24h for direct OpenAI requests when cacheRetention is long` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-openai, long)
- L129 `clamps prompt_cache_key to OpenAI's 64-character limit` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-openai, long session ID)
- L136 `omits prompt cache fields when cacheRetention is none` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-openai, none)
- L143 `omits prompt cache fields for non-OpenAI base URLs without compatible long retention` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-disabled)
- L154 `uses PI_CACHE_RETENTION for direct OpenAI requests` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-openai, environment long)
- L162 `sends known session-affinity headers when compat.sendSessionAffinityHeaders is enabled` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-affinity, default)
- L184 `sends Baseten session affinity for built-in catalog models` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (baseten/zai-org/GLM-5.2)
- L192 `uses OpenAI no-session format when configured` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-nosession)
- L206 `uses OpenRouter session-affinity header when configured` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-openrouter)
- L221 `sends OpenRouter session-affinity header by default for built-in OpenRouter models` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (openrouter/auto)
- L233 `omits OpenRouter session-affinity data when disabled` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (no-affinity)
- L246 `omits session-affinity headers when cacheRetention is none` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-affinity, none)
- L258 `lets explicit headers override generated session-affinity headers` → **REVIEWED** tests/reference/direct-provider-loopback.py::cache_requests (cache-affinity, explicit headers)

| `openai-completions-provider-stream-event.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/openai-completions-provider-stream-event.test.ts`:

- L58 `exposes provider chunks including OpenRouter metadata` → **UNVERIFIED** —

| `openai-completions-raw-stop-reason.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/openai-completions-raw-stop-reason.test.ts`:

- L61 `preserves raw finish reasons for successful stops` → **UNVERIFIED** —
- L71 `preserves raw finish reasons for provider error stops` → **UNVERIFIED** —

| `openai-completions-reasoning-details.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/ai/test/openai-completions-reasoning-details.test.ts`:

- L118 `preserves reasoning_details in the thinking signature` → **UNVERIFIED** —
- L144 `falls back to encrypted tool-call signatures for older stored assistant messages` → **UNVERIFIED** —
- L161 `preserves signed text and summary reasoning_details in their original sequence` → **UNVERIFIED** —
- L188 `merges consecutive text and summary reasoning_details deltas before replay` → **UNVERIFIED** —

| `openai-completions-response-model.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/ai/test/openai-completions-response-model.test.ts`:

- L61 `surfaces routed chunk.model on responseModel without changing model` → **UNVERIFIED** —
- L89 `leaves responseModel undefined when chunks echo the requested id` → **UNVERIFIED** —
- L115 `ignores empty or missing chunk.model` → **UNVERIFIED** —

| `openai-completions-retry.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/ai/test/openai-completions-retry.test.ts`:

- L88 `disables SDK retries by default` → **UNVERIFIED** —
- L93 `honors provider retries while keeping SDK retries disabled` → **UNVERIFIED** —
- L125 `fails immediately when a provider-requested retry delay exceeds the limit` → **UNVERIFIED** —

| `openai-completions-thinking-as-text.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/openai-completions-thinking-as-text.test.ts`:

- L119 `serializes same-model thinking-plus-text replay as assistant text parts` → **UNVERIFIED** —
- L142 `serializes same-model thinking-only replay as assistant text parts` → **UNVERIFIED** —
- L155 `reaches the endpoint when replay contains both thinking and text` → **UNVERIFIED** —

| `openai-completions-thinking-token-budget.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/ai/test/openai-completions-thinking-token-budget.test.ts`:

- L105 `sends the configured budget for the requested level` → **UNVERIFIED** —
- L110 `omits the budget when neither the field nor the alias is set` → **UNVERIFIED** —
- L120 `omits the budget when thinking is off` → **UNVERIFIED** —
- L125 `clamps xhigh and max to the high budget` → **UNVERIFIED** —
- L132 `leaves room for the answer when the budget meets the response ceiling` → **UNVERIFIED** —
- L137 `uses the caller max_tokens as the ceiling when it is lower than the model cap` → **UNVERIFIED** —
- L158 `lets thinkingTokenBudgetField win over the boolean alias` → **UNVERIFIED** —
- L171 `puts the clamped budget in chat_template_kwargs when $var is thinking.budget` → **UNVERIFIED** —
- L189 `omits thinking.budget from chat_template_kwargs when thinking is off` → **UNVERIFIED** —

| `openai-completions-tool-choice.test.ts` | 49 | RUST | 49/0/0/0/0 |

Cases in `packages/ai/test/openai-completions-tool-choice.test.ts`:

- L112 `forwards toolChoice from simple options to payload` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::forwards_tool_choice_from_simple_options_to_payload
- L153 `includes toolChoice when no tools are provided` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::includes_tool_choice_when_no_tools_are_provided
- L177 `omits strict when compat disables strict mode` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::omits_strict_when_compat_disables_strict_mode
- L222 `defaults unknown OpenAI-compatible endpoints to non-strict tools` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::defaults_unknown_openai_compatible_endpoints_to_non_strict_tools
- L262 `preserves strict tools for capable built-in Chat Completions models` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::preserves_strict_tools_for_capable_builtin_chat_completions_models
- L298 `maps Groq Qwen reasoning levels to default reasoning_effort` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::maps_groq_qwen_reasoning_levels_to_default_reasoning_effort
- L326 `keeps normal reasoning_effort for groq models without compat mapping` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::keeps_normal_reasoning_effort_for_groq_models_without_compat_mapping
- L354 `enables tool_stream for supported z.ai models with tools` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::enables_tool_stream_for_supported_zai_models_with_tools
- L391 `stores z.ai tool_stream support in model compat metadata` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::stores_zai_tool_stream_support_in_model_compat_metadata
- L398 `stores z.ai effort metadata` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::stores_zai_effort_metadata
- L428 `maps z.ai GLM-5.2 thinking levels to reasoning_effort` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::maps_zai_glm_5_2_thinking_levels_to_reasoning_effort
- L466 `preserves z.ai thinking when replaying reasoning_content` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::preserves_zai_thinking_when_replaying_reasoning_content
- L526 `omits z.ai GLM-5.2 reasoning_effort when thinking is off` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::omits_zai_glm_5_2_reasoning_effort_when_thinking_is_off
- L554 `respects explicit z.ai tool_stream compat override` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::respects_explicit_zai_tool_stream_compat_override
- L598 `omits tool_stream when no tools are provided` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::omits_tool_stream_when_no_tools_are_provided
- L625 `maps non-standard provider finish_reason values to stopReason error` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::maps_non_standard_provider_finish_reason_values_to_stopreason_error
- L660 `ignores null stream chunks from openai-compatible providers` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::ignores_null_stream_chunks_from_openai_compatible_providers
- L702 `errors when a stream ends after only null finish_reason chunks` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::errors_when_a_stream_ends_after_only_null_finish_reason_chunks
- L734 `accepts streams without finish_reason when compat disables it` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::accepts_streams_without_finish_reason_when_compat_disables_it
- L761 `ignores empty custom objects on function tool call deltas` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::ignores_empty_custom_objects_on_function_tool_call_deltas
- L810 `coalesces tool call deltas by stable index when provider mutates ids mid-stream` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::coalesces_tool_call_deltas_by_stable_index_when_provider_mutates_ids_mid_stream
- L921 `accumulates mixed content, reasoning, and parallel tool call deltas independently` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::accumulates_mixed_content_reasoning_and_parallel_tool_call_deltas_independently
- L1153 `uses system messages for non-OpenAI/Anthropic OpenRouter reasoning model instructions` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::uses_system_messages_for_non_openai_anthropic_openrouter_reasoning_model_instructions
- L1175 `keeps developer messages for OpenAI and Anthropic OpenRouter batch instructions` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::keeps_developer_messages_for_openai_and_anthropic_openrouter_batch_instructions
- L1202 `keeps developer messages for OpenAI reasoning model instructions` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::keeps_developer_messages_for_openai_reasoning_model_instructions
- L1225 `stores OpenRouter Kimi K2.6 reasoning replay compat in built-in metadata` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::stores_openrouter_kimi_k2_6_reasoning_replay_compat_in_builtin_metadata
- L1233 `stores Xiaomi MiMo reasoning replay compat in built-in metadata` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::stores_xiaomi_mimo_reasoning_replay_compat_in_builtin_metadata
- L1245 `stores Qwen Token Plan reasoning replay compat in built-in metadata` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::stores_qwen_token_plan_reasoning_replay_compat_in_builtin_metadata
- L1257 `replays Xiaomi MiMo assistant tool calls with empty reasoning_content when thinking is missing` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::replays_xiaomi_mimo_assistant_tool_calls_with_empty_reasoning_content_when_thinking_is_missing
- L1315 `normalizes OpenCode Go reasoning deltas to reasoning_content for replay` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::normalizes_opencode_go_reasoning_deltas_to_reasoning_content_for_replay
- L1342 `keeps non-OpenCode Go reasoning deltas on the original reasoning field` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::keeps_non_opencode_go_reasoning_deltas_on_the_original_reasoning_field
- L1369 `replays OpenCode Go reasoning thinking blocks as reasoning_content` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::replays_opencode_go_reasoning_thinking_blocks_as_reasoning_content
- L1428 `sends thinking disabled for OpenCode Kimi K2.6 when thinking is off` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::sends_thinking_disabled_for_opencode_kimi_k2_6_when_thinking_is_off
- L1450 `sends thinking enabled for OpenCode Kimi K2.6 when thinking is enabled` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::sends_thinking_enabled_for_opencode_kimi_k2_6_when_thinking_is_enabled
- L1473 `omits disabled thinking for Moonshot Kimi K2.7 Code models` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::omits_disabled_thinking_for_moonshot_kimi_k2_7_code_models
- L1499 `keeps disabled thinking for Moonshot Kimi K2.6 when thinking is off` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::keeps_disabled_thinking_for_moonshot_kimi_k2_6_when_thinking_is_off
- L1521 `sends max_tokens for OpenCode completions models` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::sends_max_tokens_for_opencode_completions_models
- L1548 `sends max_tokens for built-in and custom DeepSeek API models` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::sends_max_tokens_for_builtin_and_custom_deepseek_api_models
- L1592 `sends max_tokens for Z.AI completions models` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::sends_max_tokens_for_zai_completions_models
- L1619 `omits reasoning effort for OpenCode Grok Build` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::omits_reasoning_effort_for_opencode_grok_build
- L1641 `does not double-count reasoning tokens in completion usage` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::does_not_double_count_reasoning_tokens_in_completion_usage
- L1676 `preserves prompt_tokens_details cache read/write fields from chunk usage` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::preserves_prompt_tokens_details_cache_read_write_fields_from_chunk_usage
- L1717 `preserves prompt_tokens_details cache read/write fields from choice usage fallback` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::preserves_prompt_tokens_details_cache_read_write_fields_from_choice_usage_fallback
- L1763 `uses OpenRouter reasoning object instead of reasoning_effort` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::uses_openrouter_reasoning_object_instead_of_reasoning_effort
- L1795 `uses configurable chat template boolean thinking kwargs` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::uses_configurable_chat_template_boolean_thinking_kwargs
- L1819 `uses qwen chat template thinking kwargs` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::uses_qwen_chat_template_thinking_kwargs
- L1844 `uses configurable chat template effort kwargs with static kwargs` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::uses_configurable_chat_template_effort_kwargs_with_static_kwargs
- L1866 `uses Ant Ling compatibility metadata` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::uses_ant_ling_compatibility_metadata
- L1919 `omits Ant Ling reasoning for unmapped direct reasoning efforts and non-reasoning models` → **REVIEWED** src/provider/upstream_tool_choice_tests.rs::omits_ant_ling_reasoning_for_unmapped_direct_reasoning_efforts_and_non_reasoning_models

| `openai-completions-tool-result-images.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/ai/test/openai-completions-tool-result-images.test.ts`:

- L73 `omits empty text parts from user messages with images` → **UNVERIFIED** —
- L101 `batches tool-result images after consecutive tool results` → **UNVERIFIED** —
- L147 `uses '(no tool output)' placeholder for empty tool results without images` → **UNVERIFIED** —

| `openai-completions-vllm-priority.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/ai/test/openai-completions-vllm-priority.test.ts`:

- L80 `sends compat.vllmPriority as the top-level priority request field` → **UNVERIFIED** —
- L88 `omits priority when vllmPriority is not set` → **UNVERIFIED** —

| `openai-responses-cache-affinity-e2e.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/openai-responses-cache-affinity-e2e.test.ts`:

- L6 `handles direct OpenAI Responses requests with aligned cache-affinity identifiers` → **UNVERIFIED** —

| `openai-responses-chatgpt-sign-in.test.ts` | 2 | RUST | 2/0/0/0/0 |

Cases in `packages/ai/test/openai-responses-chatgpt-sign-in.test.ts`:

- L45 `omits request fields that token sharing rejects` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L53 `omits prompt_cache_options on models with explicit prompt cache mode` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `openai-responses-compat.test.ts` | 15 | PARTIAL | 0/0/0/0/15 |
| `openai-responses-empty-tool-result.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/openai-responses-empty-tool-result.test.ts`:

- L27 `uses '(no tool output)' placeholder for empty tool results without images` → **UNVERIFIED** —

| `openai-responses-foreign-toolcall-id.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/openai-responses-foreign-toolcall-id.test.ts`:

- L20 `hashes foreign Copilot tool item IDs into a bounded Codex-safe fc_<hash> shape` → **UNVERIFIED** —

| `openai-responses-message-id.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/openai-responses-message-id.test.ts`:

- L17 `generates unique fallback message IDs for multiple text blocks in one assistant turn` → **UNVERIFIED** —

| `openai-responses-namespace.test.ts` | 5 | PARTIAL | 0/0/0/0/5 |

Cases in `packages/ai/test/openai-responses-namespace.test.ts`:

- L114 `omits an absent error message` → **UNVERIFIED** —
- L123 `round-trips a function namespace received only on output_item.done` → **UNVERIFIED** —
- L150 `round-trips a custom-tool namespace received only on output_item.done` → **UNVERIFIED** —
- L178 `drops namespaces when the target cannot replay their load items` → **UNVERIFIED** —
- L226 `does not add a namespace to ordinary function calls` → **UNVERIFIED** —

| `openai-responses-partial-json-cleanup.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/openai-responses-partial-json-cleanup.test.ts`:

- L68 `removes partialJson from persisted tool-call blocks at output_item.done` → **UNVERIFIED** —

| `openai-responses-reasoning-replay-e2e.test.ts` | 3 | RUST | 0/0/0/0/3 |

Cases in `packages/ai/test/openai-responses-reasoning-replay-e2e.test.ts`:

- L19 `skips reasoning-only history after an aborted turn` → **UNVERIFIED** —
- L83 `handles same-provider different-model handoff with tool calls` → **UNVERIFIED** —
- L183 `handles cross-provider handoff from Anthropic to OpenAI Codex` → **UNVERIFIED** —

| `openai-responses-terminal-event.test.ts` | 11 | RUST | 0/0/0/0/11 |

Cases in `packages/ai/test/openai-responses-terminal-event.test.ts`:

- L244 `rejects streams that end before a terminal response event` → **UNVERIFIED** —
- L254 `rejects completed streams whose tool call never received output_item.done` → **UNVERIFIED** —
- L268 `rejects parallel tool calls without output_index instead of running mixed-up calls` → **UNVERIFIED** —
- L281 `forwards parsed provider stream events in order` → **UNVERIFIED** —
- L310 `emits an error final result when the wrapper stream ends before a terminal response event` → **UNVERIFIED** —
- L355 `replaces a provisional final-answer stop with an incomplete terminal reason` → **UNVERIFIED** —
- L377 `finalizes completed terminal events as stop` → **UNVERIFIED** —
- L396 `finalizes incomplete terminal events as length stops` → **UNVERIFIED** —
- L415 `finalizes content-filtered incomplete responses as non-retryable errors` → **UNVERIFIED** —
- L427 `preserves unknown provider incomplete reasons as non-retryable errors` → **UNVERIFIED** —
- L439 `rejects failed terminal events with the provider error` → **UNVERIFIED** —

| `openai-responses-tool-result-images.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/ai/test/openai-responses-tool-result-images.test.ts`:

- L150 `should send tool result images in function_call_output` → **UNVERIFIED** —
- L160 `should send tool result images in function_call_output` → **UNVERIFIED** —

| `openai-responses-usage-limit.test.ts` | 2 | RUST | 2/0/0/0/0 |

Cases in `packages/ai/test/openai-responses-usage-limit.test.ts`:

- L40 `links to ChatGPT usage when the request is rejected` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L52 `links to ChatGPT usage when the stream fails` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `opencode-provider-headers.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/opencode-provider-headers.test.ts`:

- L78 `does not fabricate a session header when sessionId is absent` → **UNVERIFIED** —

| `openrouter-cache-control-models.test.ts` | 0 | RUST | 0/0/0/0/0 |

Cases in `packages/ai/test/openrouter-cache-control-models.test.ts`:


| `openrouter-cache-write-repro.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/openrouter-cache-write-repro.test.ts`:

- L14 `regression: preserves cache_write_tokens on openai-completions stream path` → **UNVERIFIED** —

| `openrouter-images.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/openrouter-images.test.ts`:

- L67 `returns text plus images in final output` → **UNVERIFIED** —
- L100 `passes through abort signal and returns aborted result` → **UNVERIFIED** —
- L124 `generateImages resolves the final assistant images result` → **UNVERIFIED** —

| `openrouter-oauth.test.ts` | 13 | PARTIAL | 0/0/0/0/13 |
| `openrouter-reasoning-options.test.ts` | 7 | PARTIAL | 0/0/0/0/7 |

Cases in `packages/ai/test/openrouter-reasoning-options.test.ts`:

- L43 `marks mandatory reasoning and unsupported efforts unavailable` → **UNVERIFIED** —
- L62 `still marks off unavailable when OpenRouter omits effort metadata` → **UNVERIFIED** —
- L66 `keeps off available while restricting optional models to supported efforts` → **UNVERIFIED** —
- L84 `does not add metadata for optional models without effort controls` → **UNVERIFIED** —
- L95 `omits reasoning when a background call does not request it` → **UNVERIFIED** —
- L99 `still sends an explicitly selected supported effort` → **UNVERIFIED** —
- L105 `continues to explicitly disable reasoning for optional models` → **UNVERIFIED** —

| `overflow.test.ts` | 20 | RUST | 20/0/0/0/0 |

Cases in `packages/ai/test/overflow.test.ts`:

- L33 `detects explicit Ollama prompt-too-long errors` → **REVIEWED** src/compaction.rs::overflow_detects_explicit_ollama_prompt_too_long_errors
- L38 `detects z.ai prompt-too-long errors` → **REVIEWED** src/compaction.rs::overflow_detects_z_ai_prompt_too_long_errors
- L44 `detects z.ai CN endpoint prompt-exceeds-max-length errors` → **REVIEWED** src/compaction.rs::overflow_detects_z_ai_cn_endpoint_prompt_exceeds_max_length_errors
- L50 `detects Together AI context length errors` → **REVIEWED** src/compaction.rs::overflow_detects_together_ai_context_length_errors
- L57 `detects LiteLLM-wrapped OpenAI maximum context length errors` → **REVIEWED** src/compaction.rs::overflow_detects_litellm_wrapped_openai_maximum_context_length_errors
- L64 `detects OpenAI-compatible parenthesized maximum context length errors` → **REVIEWED** src/compaction.rs::overflow_detects_openai_compatible_parenthesized_maximum_context_length_errors
- L71 `detects OpenRouter Poolside maximum allowed input length errors` → **REVIEWED** src/compaction.rs::overflow_detects_openrouter_poolside_maximum_allowed_input_length_errors
- L78 `detects DS4 configured context size errors` → **REVIEWED** src/compaction.rs::overflow_detects_ds4_configured_context_size_errors
- L90 `does not treat generic non-overflow Ollama errors as overflow` → **REVIEWED** src/compaction.rs::overflow_does_not_treat_generic_non_overflow_ollama_errors_as_overflow
- L95 `only treats bodyless 400 and 413 errors as overflow for Cerebras` → **REVIEWED** src/compaction.rs::overflow_only_treats_bodyless_400_and_413_errors_as_overflow_for_cerebras
- L103 `does not treat Bedrock throttling 'Too many tokens' as overflow` → **REVIEWED** src/compaction.rs::overflow_does_not_treat_bedrock_throttling_too_many_tokens_as_overflow
- L110 `does not treat Bedrock service unavailable as overflow` → **REVIEWED** src/compaction.rs::overflow_does_not_treat_bedrock_service_unavailable_as_overflow
- L115 `does not treat generic rate limit errors as overflow` → **REVIEWED** src/compaction.rs::overflow_does_not_treat_generic_rate_limit_errors_as_overflow
- L120 `does not treat HTTP 429 style errors as overflow` → **REVIEWED** src/compaction.rs::overflow_does_not_treat_http_429_style_errors_as_overflow
- L154 `detects Xiaomi-style overflow (length stop with zero output and filled context)` → **REVIEWED** src/compaction.rs::overflow_detects_xiaomi_style_length_stop_with_zero_output_and_filled_context
- L165 `treats a length stop below the desired output limit as recoverable` → **REVIEWED** src/compaction.rs::recoverable_length_accepts_a_length_stop_below_the_desired_output_limit
- L178 `does not recover a length stop that reached the desired output limit` → **REVIEWED** src/compaction.rs::recoverable_length_rejects_a_length_stop_that_reached_the_desired_output_limit
- L183 `treats zero-output length stops as recoverable without context metadata` → **REVIEWED** src/compaction.rs::recoverable_length_accepts_zero_output_length_stops_without_context_metadata
- L188 `does not treat normal length stops with output as context overflow` → **REVIEWED** src/compaction.rs::overflow_does_not_treat_normal_length_stops_with_output_as_context_overflow
- L193 `does not treat zero-output length stops far below context as context overflow` → **REVIEWED** src/compaction.rs::overflow_does_not_treat_zero_output_length_stops_far_below_context_as_overflow

| `pi-messages.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/ai/test/pi-messages.test.ts`:

- L98 `streams text and tool calls and resolves the terminal message` → **UNVERIFIED** —
- L168 `forwards parsed wire events in order before converting them` → **UNVERIFIED** —
- L196 `appends debug=1 and reports response headers via onResponse` → **UNVERIFIED** —
- L218 `surfaces backend error responses with diagnostics` → **UNVERIFIED** —
- L235 `propagates server-sent error events` → **UNVERIFIED** —
- L248 `errors when no API key is provided` → **UNVERIFIED** —
- L257 `errors when the stream ends without a terminal event` → **UNVERIFIED** —
- L275 `is registered as a builtin api provider` → **UNVERIFIED** —
- L280 `is a known api usable on models` → **UNVERIFIED** —

| `pre-generation-error.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/pre-generation-error.test.ts`:

- L32 `throws synchronously when auth is missing` → **UNVERIFIED** —

| `provider-error-body-passthrough.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/ai/test/provider-error-body-passthrough.test.ts`:

- L54 `surfaces the HTTP body reason instead of the opaque SDK message (openrouter images)` → **UNVERIFIED** —

| `provider-error-body-regression.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/ai/test/provider-error-body-regression.test.ts`:

- L140 `openai-completions (body-blind text) surfaces status + body` → **UNVERIFIED** —
- L149 `openai-completions does not double-print the OpenRouter metadata.raw extra` → **UNVERIFIED** —
- L166 `openai-responses (status-only) keeps the prefix and surfaces the body` → **UNVERIFIED** —
- L174 `bedrock (body-blind) surfaces the gateway body instead of Unknown: UnknownError` → **UNVERIFIED** —
- L192 `bedrock preserves the SDK validation message when the response body is a stream` → **UNVERIFIED** —

| `provider-retry.test.ts` | 5 | RUST | 0/0/0/0/5 |

Cases in `packages/ai/test/provider-retry.test.ts`:

- L16 `retries retryable provider errors` → **UNVERIFIED** —
- L32 `does not retry errors the provider marks as non-retryable` → **UNVERIFIED** —
- L40 `rejects a provider-requested retry delay above the limit` → **UNVERIFIED** —
- L49 `allows disabling the provider-requested retry delay cap` → **UNVERIFIED** —
- L65 `aborts a provider-requested retry delay` → **UNVERIFIED** —

| `providers.test.ts` | 30 | PARTIAL | 30/0/0/0/0 |

Cases in `packages/ai/test/providers.test.ts`:

- L56 `builtinModels registers every builtin provider with models` → **REVIEWED** tests/reference/providers-suite.py::main
- L79 `returns empty results for unknown provider ids` → **REVIEWED** tests/reference/providers-suite.py::main
- L94 `stores native constrained-sampling capabilities in model metadata` → **REVIEWED** tests/reference/providers-suite.py::main
- L105 `keeps the conservative resize profile on every vision model` → **REVIEWED** tests/reference/providers-suite.py::main
- L115 `records known direct-provider image request limits` → **REVIEWED** tests/reference/providers-suite.py::main
- L134 `does not infer image limits from gateway API compatibility` → **REVIEWED** tests/reference/providers-suite.py::main
- L139 `uses models.dev effort levels for Google thinking models` → **REVIEWED** tests/reference/providers-suite.py::main
- L162 `enables mid-conversation system messages only for verified models` → **REVIEWED** tests/reference/providers-suite.py::main
- L221 `routes proxied tool changes through verified transports only` → **REVIEWED** tests/reference/providers-suite.py::main
- L263 `uses official Kimi K3 pricing for Moonshot providers` → **REVIEWED** tests/reference/providers-suite.py::main
- L275 `uses API-equivalent implied pricing for Kimi Coding subscription models` → **REVIEWED** tests/reference/providers-suite.py::main
- L287 `resolves Anthropic bearer auth from env with auth token precedence` → **REVIEWED** tests/reference/providers-suite.py::main
- L303 `preserves Anthropic OAuth token precedence over the API key` → **REVIEWED** tests/reference/providers-suite.py::main
- L314 `runs provider-owned Bedrock bearer token and AWS profile login flows` → **REVIEWED** tests/reference/providers-suite.py::main
- L349 `reports bedrock as configured from ambient AWS credentials without an api key` → **REVIEWED** tests/reference/providers-suite.py::main
- L363 `requires Cloudflare Workers AI account config and returns scoped env` → **REVIEWED** tests/reference/providers-suite.py::main
- L378 `requires Cloudflare AI Gateway account and gateway config and returns scoped env headers` → **REVIEWED** tests/reference/providers-suite.py::main
- L408 `runs provider-owned Vertex API key and ADC login flows` → **REVIEWED** tests/reference/providers-suite.py::main
- L452 `resolves vertex via ADC file plus project and location` → **REVIEWED** tests/reference/providers-suite.py::main
- L477 `prefers the stored credential key and falls back through env vars in order` → **REVIEWED** tests/reference/providers-suite.py::main
- L495 `login prompts for a secret and returns an api-key credential` → **REVIEWED** tests/reference/providers-suite.py::main
- L538 `lazily exposes only declared deferred capabilities` → **REVIEWED** tests/reference/providers-suite.py::main
- L563 `dispatches on model.api for mixed-API providers` → **REVIEWED** tests/reference/providers-suite.py::main
- L579 `merges provider-resolved env into stream options` → **REVIEWED** tests/reference/providers-suite.py::main
- L620 `applies resolved request options to deferred fetch and cancellation` → **REVIEWED** tests/reference/providers-suite.py::main
- L695 `produces a stream error for a model whose api has no implementation` → **REVIEWED** tests/reference/providers-suite.py::main
- L707 `lets a newer dynamic refresh bypass and supersede older network work` → **REVIEWED** tests/reference/providers-suite.py::main
- L755 `streams queued responses through a Models collection` → **REVIEWED** tests/reference/providers-suite.py::main
- L768 `submits, polls, and redeems deferred responses` → **REVIEWED** tests/reference/providers-suite.py::main
- L801 `records cancellation and returns deferred fetch failures in-band` → **REVIEWED** tests/reference/providers-suite.py::main

| `qwen-token-plan-models.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/qwen-token-plan-models.test.ts`:

- L122 `exposes exactly the documented Individual text models` → **UNVERIFIED** —
- L130 `reuses the international Token Plan environment variable` → **UNVERIFIED** —

| `radius-oauth.test.ts` | 4 | RUST | 0/0/4/0/0 |

Cases in `packages/ai/test/radius-oauth.test.ts`:

- L37 `uses gateway endpoints directly for device login` → **DIFF** [tests/terminal.rs::radius_oauth_account_login_and_refresh_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L94 `refreshes directly through the gateway without discovery` → **DIFF** [tests/terminal.rs::radius_oauth_account_login_and_refresh_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L119 `discovers only the interactive browser authorization endpoint` → **DIFF** [tests/terminal.rs::radius_oauth_account_login_and_refresh_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)
- L131 `exchanges the browser callback code before showing the sign-in page` → **DIFF** [tests/terminal.rs::radius_oauth_account_login_and_refresh_on_a_pseudoterminal](../tests/terminal.rs) + DIFF: [credential-lifecycle.py](../tests/reference/credential-lifecycle.py)

| `radius-provider.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/ai/test/radius-provider.test.ts`:

- L39 `ships a static public catalog for the default gateway` → **UNVERIFIED** —
- L47 `does not apply the public Radius catalog to custom gateways` → **UNVERIFIED** —
- L52 `overlays refreshed models on the static public catalog` → **UNVERIFIED** —
- L76 `overlays a cached effective catalog without network access` → **UNVERIFIED** —

| `reasoning-options.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/reasoning-options.test.ts`:

- L5 `exposes only verified effort values and none` → **UNVERIFIED** —
- L19 `does not infer thinking-off from an effort list` → **UNVERIFIED** —
- L31 `leaves toggle and budget controls for their adapter-specific implementations` → **UNVERIFIED** —

| `responseid.test.ts` | 6 | PARTIAL | 0/0/0/0/6 |

Cases in `packages/ai/test/responseid.test.ts`:

- L29 `should expose responseId` → **UNVERIFIED** —
- L59 `should expose responseId` → **UNVERIFIED** —
- L67 `should expose responseId` → **UNVERIFIED** —
- L75 `should expose responseId` → **UNVERIFIED** —
- L85 `should expose responseId` → **UNVERIFIED** —
- L93 `should expose responseId` → **UNVERIFIED** —

| `retry.test.ts` | 19 | PARTIAL | 0/0/0/0/19 |
| `sampling-options.test.ts` | 5 | PARTIAL | 5/0/0/0/0 |

Cases in `packages/ai/test/sampling-options.test.ts`:

- L69 `merges request sampling params into the request body` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L79 `omits sampling params when neither options nor model set them` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L99 `passes request sampling params through streamSimple` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L112 `overrides named request fields` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L121 `is ignored by non-OpenAI-compatible APIs` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `stream.test.ts` | 189 | PARTIAL | 170/0/0/0/19 |

Cases in `packages/ai/test/stream.test.ts`:

- L354 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L358 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L362 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L366 `should handle thinking` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L370 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L374 `should handle image input` → **UNVERIFIED** —
- L432 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L436 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L440 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L444 `should handle image input` → **UNVERIFIED** —
- L452 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L456 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L460 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L464 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L468 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L476 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L480 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L484 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L488 `should handle thinking` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L492 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L496 `should handle image input` → **UNVERIFIED** —
- L504 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L508 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L512 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L516 `should handle image input` → **UNVERIFIED** —
- L526 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L530 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L534 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L538 `should handle image input` → **UNVERIFIED** —
- L546 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L550 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L554 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L558 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L562 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L570 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L574 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L578 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L582 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L586 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L594 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L598 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L602 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L606 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L610 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L620 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L624 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L628 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L632 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L636 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L647 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L651 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L655 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L659 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L663 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L680 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L684 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L688 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L692 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L696 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L713 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L717 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L721 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L725 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L729 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L738 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L742 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L746 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L750 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L754 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L762 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L766 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L770 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L774 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L778 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L782 `should handle image input` → **UNVERIFIED** —
- L791 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L795 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L799 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L803 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L807 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L815 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L819 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L823 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L827 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L831 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L839 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L843 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L847 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L851 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L855 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L859 `should handle image input` → **UNVERIFIED** —
- L869 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L873 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L877 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L881 `should handle image input` → **UNVERIFIED** —
- L885 `should handle multi-turn with tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L896 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L900 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L904 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L908 `should handle image input` → **UNVERIFIED** —
- L912 `should handle multi-turn with tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L923 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L927 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L931 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L935 `should handle image input` → **UNVERIFIED** —
- L939 `should handle multi-turn with tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L948 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L952 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L956 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L960 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L964 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L968 `should handle image input` → **UNVERIFIED** —
- L976 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L980 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L984 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L988 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L993 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1002 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1006 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1010 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1014 `should handle image input` → **UNVERIFIED** —
- L1022 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1026 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1030 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1034 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1038 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1048 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1052 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1056 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1060 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1064 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1073 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1077 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1081 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1085 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1089 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1103 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1107 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1111 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1115 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1119 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1134 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1138 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1142 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1146 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1150 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1165 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1169 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1173 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1177 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1181 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1196 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1200 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1204 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1208 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1212 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1227 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1231 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1235 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1239 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1243 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1258 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1262 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1266 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1270 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1274 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1287 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1291 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1295 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1299 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1303 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1311 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1315 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1319 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1323 `should handle thinking mode` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1516 `should complete basic text generation` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1520 `should handle tool calling` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1524 `should handle streaming` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1528 `should handle thinking` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1532 `should handle multi-turn with thinking and tools` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1536 `should handle image input` → **UNVERIFIED** —
- L1544 `should use adaptive thinking without anthropic_beta` → **UNVERIFIED** —
- L1587 `should pass requestMetadata to the SDK payload` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1615 `should omit requestMetadata from payload when not provided` → **REVIEWED** tests/reference/stream-suite-loopback.py::main
- L1721 `should complete basic text generation` → **UNVERIFIED** —
- L1725 `should handle tool calling` → **UNVERIFIED** —
- L1729 `should handle streaming` → **UNVERIFIED** —
- L1733 `should handle thinking mode` → **UNVERIFIED** —
- L1737 `should handle multi-turn with thinking and tools` → **UNVERIFIED** —

| `supports-xhigh.test.ts` | 24 | DIFF | 24/0/0/0/0 |

Cases in `packages/ai/test/supports-xhigh.test.ts`:

- L5 `includes max but not xhigh for Anthropic Opus 4.6 on anthropic-messages API` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L12 `includes xhigh and max for Anthropic Opus 4.8 on anthropic-messages API` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L19 `includes xhigh and max for Anthropic Opus 5 on anthropic-messages API` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L26 `includes Claude Opus 5.5 with its always-on effort levels and official pricing` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L42 `includes Claude Sonnet 5.5 with managed effort levels and official pricing` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L59 `includes max but not xhigh for Anthropic Sonnet 4.6 on anthropic-messages API` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L66 `includes xhigh and max for Anthropic Sonnet 5 on anthropic-messages API` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L73 `includes xhigh and max but not off for Anthropic Claude Fable 5 on anthropic-messages API` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L81 `does not include xhigh or max for Claude Sonnet 4.5` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L113 `does not support off for GPT-6.1 Sol` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L160 `includes only medium/high/xhigh for OpenAI GPT-5.5 Pro` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L166 `includes only medium/high/xhigh for OpenRouter GPT-5.5 Pro` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L172 `includes low/high/max plus off for DeepSeek V4.1 Flash on the DeepSeek provider` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L178 `includes low/high/max plus off for DeepSeek V4 Flash on opencode-go` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L184 `preserves low/high/max metadata for DeepSeek V4.1 Flash on OpenRouter` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L190 `preserves low/high/max metadata for DeepSeek V4.1 Flash on opencode-go` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L196 `excludes thinking off for Moonshot Kimi K2.7 Code models` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L211 `includes only low, high, max for Kimi Coding K3` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L217 `includes only high for OpenCode Grok Build` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L223 `includes only high/xhigh plus off for DeepSeek V4 Flash on OpenRouter` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L229 `includes max but not xhigh for OpenRouter Opus 4.6 (openai-completions API)` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L236 `includes xhigh and max for Bedrock Claude Opus 5` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L243 `includes xhigh but not off or max for xAI Grok 4.6` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter
- L249 `includes xhigh and max but not off for Bedrock Claude Fable 5` → **REVIEWED** src/catalog/upstream_suite_tests.rs::upstream_suite_adapter

| `system-message-replay.test.ts` | 9 | PARTIAL | 9/0/0/0/0 |

Cases in `packages/ai/test/system-message-replay.test.ts`:

- L44 `replays content, sections, and tools into one leading message` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L56 `collapse keeps only non-system messages after the replayed head` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L62 `replay of a transcript without system messages is empty` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L69 `a late full patch on a transcript without a leading message replays as the prompt` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L86 `renders complete prompts and framed updates` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L100 `normalizes the legacy prompt and tool fields into a leading system message` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L110 `compares tool declarations without executable or undefined fields` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L117 `tool state changes treat changed definitions as removal plus addition` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L126 `detects non-additive tool history and redefinitions` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `telemetry-options.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/telemetry-options.test.ts`:

- L69 `is inherited by every request option surface and simple-stream conversion` → **UNVERIFIED** —
- L75 `survives provider and Models stream/deferred dispatch` → **UNVERIFIED** —
- L122 `survives direct and Models image dispatch` → **UNVERIFIED** —

| `text.test.ts` | 4 | PARTIAL | 4/0/0/0/0 |

Cases in `packages/ai/test/text.test.ts`:

- L12 `extracts assistant text blocks` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L16 `supports custom separators` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L20 `passes string content through` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L24 `extracts text from tool-result content` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `together-models.test.ts` | 3 | PARTIAL | 3/0/0/0/0 |

Cases in `packages/ai/test/together-models.test.ts`:

- L16 `registers the default Kimi K3 model via OpenAI-compatible Chat Completions API` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L45 `models Together reasoning controls from the Together API surface` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L80 `resolves TOGETHER_API_KEY from the environment` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `tokens.test.ts` | 27 | PARTIAL | 23/0/0/0/4 |

Cases in `packages/ai/test/tokens.test.ts`:

- L90 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L103 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L111 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L121 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L129 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L137 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L145 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L155 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L167 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L175 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L183 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L191 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L199 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L207 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L215 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L223 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L231 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L239 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L247 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L260 `should include token stats when aborted mid-stream` → **UNVERIFIED** —
- L270 `should include token stats when aborted mid-stream` → **UNVERIFIED** —
- L280 `should include token stats when aborted mid-stream` → **UNVERIFIED** —
- L290 `should include token stats when aborted mid-stream` → **UNVERIFIED** —
- L298 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L306 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L314 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main
- L369 `should include token stats when aborted mid-stream` → **REVIEWED** tests/reference/tokens-suite-loopback.py::main

| `tool-call-id-normalization.test.ts` | 0 | RUST | 0/0/0/0/0 |

Cases in `packages/ai/test/tool-call-id-normalization.test.ts`:


| `tool-call-without-result.test.ts` | 26 | RUST | 26/0/0/0/0 |

Cases in `packages/ai/test/tool-call-without-result.test.ts`:

- L101 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L114 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L122 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L132 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L140 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L148 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L156 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L164 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L172 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L180 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L188 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L196 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L204 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L212 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L220 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L228 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L236 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L244 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L252 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L260 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L268 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L276 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L284 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L292 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L300 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main
- L308 `should filter out tool calls without corresponding tool results` → **REVIEWED** tests/reference/tool-call-without-result-suite.py::main

| `total-tokens.test.ts` | 31 | DIFF | 31/0/0/0/0 |

Cases in `packages/ai/test/total-tokens.test.ts`:

- L106 `claude-sonnet-4-5 - should return totalTokens equal to sum of components` → **REVIEWED** src/anthropic.rs::pi_usage
- L156 `gpt-4o-mini - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L180 `claude-haiku-4.5 - should return totalTokens equal to sum of components` → **REVIEWED** src/responses.rs::event
- L199 `gpt-4o-mini - should return totalTokens equal to sum of components` → **REVIEWED** src/responses.rs::event
- L224 `gemini-2.5-flash - should return totalTokens equal to sum of components` → **REVIEWED** src/google.rs::event
- L247 `grok-4.3 - should return totalTokens equal to sum of components` → **REVIEWED** src/responses.rs::event
- L266 `openai/gpt-oss-120b - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L289 `gpt-oss-120b - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L312 `@cf/moonshotai/kimi-k2.6 - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L337 `workers-ai/@cf/moonshotai/kimi-k2.6 - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L362 `Kimi-K2.5 - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L381 `Kimi-K2.6 - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L403 `GLM 5.2 - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L425 `glm-5.2 - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L444 `devstral-medium-latest - should return totalTokens equal to sum of components` → **REVIEWED** src/mistral.rs::event
- L467 `MiniMax-M2.7 - should return totalTokens equal to sum of components` → **REVIEWED** src/anthropic.rs::pi_usage
- L490 `mimo-v2.5-pro - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L513 `mimo-v2.5-pro - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L538 `mimo-v2.5-pro - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L563 `mimo-v2.5-pro - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L588 `qwen3.7-max - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L613 `qwen3.8-max - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L638 `qwen3.7-max - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L663 `kimi-for-coding - should return totalTokens equal to sum of components` → **REVIEWED** src/anthropic.rs::pi_usage
- L686 `google/gemini-2.5-flash - should return totalTokens equal to sum of components` → **REVIEWED** src/anthropic.rs::pi_usage
- L709 `anthropic/claude-sonnet-4 - should return totalTokens equal to sum of components` → **REVIEWED** src/anthropic.rs::pi_usage
- L726 `deepseek/deepseek-chat - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L743 `mistralai/mistral-small-3.2-24b-instruct - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L760 `google/gemini-2.5-flash - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L777 `deepseek/deepseek-chat - should return totalTokens equal to sum of components` → **REVIEWED** src/session_message.rs::normalized_usage
- L842 `claude-sonnet-4-5 - should return totalTokens equal to sum of components` → **REVIEWED** src/bedrock/stream.rs::event

| `transcript-tool-changes.test.ts` | 11 | RUST | 11/0/0/0/0 |

Cases in `packages/ai/test/transcript-tool-changes.test.ts`:

- L82 `sends Anthropic updates and tool changes in native system messages` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L119 `sends the current Anthropic tool list when native tool changes cannot express the history` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L154 `folds Anthropic updates into the system prompt without native support` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L177 `requires both Anthropic capabilities for native tool changes` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L197 `anchors OpenAI additions at their developer message` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L222 `maps system-message additions into synthetic tool search` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L243 `folds OpenAI updates into the leading developer message without native support` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L262 `falls back to the complete current tool state when removals are unsupported` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L281 `anchors Kimi additions in tool-bearing system messages` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L304 `keeps Kimi K2 system text inline without dynamic tool messages` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L325 `folds OpenAI-compatible updates into the system prompt without native support` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `transform-messages-copilot-openai-to-anthropic.test.ts` | 4 | RUST | 0/0/0/0/4 |

Cases in `packages/ai/test/transform-messages-copilot-openai-to-anthropic.test.ts`:

- L50 `converts thinking blocks to plain text when source model differs` → **UNVERIFIED** —
- L90 `removes thoughtSignature from tool calls when migrating between models` → **UNVERIFIED** —
- L136 `adds synthetic tool results for trailing orphaned tool calls` → **UNVERIFIED** —
- L162 `adds synthetic results only for trailing tool calls that are still missing results` → **UNVERIFIED** —

| `typesafe-system-one.test.ts` | 9 | TS-ONLY / N-A | 8/0/0/1/0 |

Cases in `packages/ai/test/typesafe-system-one.test.ts`:

- L50 `maps public bool questions and answers to TypeSafe noul values` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L83 `posts OpenRouter System One requests to its TypeSafe-compatible endpoint` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L111 `rejects models for other classifier APIs` → **TS-ONLY** TypeScript type-safety of System One client API; observable classify behavior mapped under classifier rows.
- L123 `merges headers case-insensitively and supports null suppression` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L150 `preserves prototype-sensitive question IDs in answers` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L170 `reports request timeouts separately from caller cancellation` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L188 `creates a fresh timeout for every retry attempt` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L210 `returns malformed responses as classifier errors` → **REVIEWED** tests/reference/models-runtime-parity.py::main
- L223 `ignores malformed usage` → **REVIEWED** tests/reference/models-runtime-parity.py::main

| `unicode-surrogate.test.ts` | 78 | DIFF | 78/0/0/0/0 |

Cases in `packages/ai/test/unicode-surrogate.test.ts`:

- L289 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Google Provider Unicode Handling
- L293 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Google Provider Unicode Handling
- L297 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Google Provider Unicode Handling
- L305 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::OpenAI Completions Provider Unicode Handling
- L309 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::OpenAI Completions Provider Unicode Handling
- L313 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::OpenAI Completions Provider Unicode Handling
- L321 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::OpenAI Responses Provider Unicode Handling
- L325 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::OpenAI Responses Provider Unicode Handling
- L329 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::OpenAI Responses Provider Unicode Handling
- L339 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Azure OpenAI Responses Provider Unicode Handling
- L343 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Azure OpenAI Responses Provider Unicode Handling
- L347 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Azure OpenAI Responses Provider Unicode Handling
- L355 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Anthropic Provider Unicode Handling
- L359 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Anthropic Provider Unicode Handling
- L363 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Anthropic Provider Unicode Handling
- L455 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::xAI Provider Unicode Handling
- L459 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::xAI Provider Unicode Handling
- L463 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::xAI Provider Unicode Handling
- L471 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Groq Provider Unicode Handling
- L475 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Groq Provider Unicode Handling
- L479 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Groq Provider Unicode Handling
- L487 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cerebras Provider Unicode Handling
- L491 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cerebras Provider Unicode Handling
- L495 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cerebras Provider Unicode Handling
- L503 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cloudflare Workers AI Provider Unicode Handling
- L507 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cloudflare Workers AI Provider Unicode Handling
- L511 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cloudflare Workers AI Provider Unicode Handling
- L519 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cloudflare AI Gateway Provider Unicode Handling
- L523 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cloudflare AI Gateway Provider Unicode Handling
- L527 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Cloudflare AI Gateway Provider Unicode Handling
- L535 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Hugging Face Provider Unicode Handling
- L539 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Hugging Face Provider Unicode Handling
- L543 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Hugging Face Provider Unicode Handling
- L552 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Together AI Provider Unicode Handling
- L556 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Together AI Provider Unicode Handling
- L560 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Together AI Provider Unicode Handling
- L569 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Baseten Provider Unicode Handling
- L573 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Baseten Provider Unicode Handling
- L577 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Baseten Provider Unicode Handling
- L585 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::zAI Provider Unicode Handling
- L589 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::zAI Provider Unicode Handling
- L593 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::zAI Provider Unicode Handling
- L601 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Mistral Provider Unicode Handling
- L605 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Mistral Provider Unicode Handling
- L609 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Mistral Provider Unicode Handling
- L617 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::MiniMax Provider Unicode Handling
- L621 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::MiniMax Provider Unicode Handling
- L625 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::MiniMax Provider Unicode Handling
- L633 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo (API billing) Provider Unicode Handling
- L637 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo (API billing) Provider Unicode Handling
- L641 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo (API billing) Provider Unicode Handling
- L651 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (CN) Provider Unicode Handling
- L655 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (CN) Provider Unicode Handling
- L659 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (CN) Provider Unicode Handling
- L674 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (AMS) Provider Unicode Handling
- L678 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (AMS) Provider Unicode Handling
- L682 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (AMS) Provider Unicode Handling
- L697 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (SGP) Provider Unicode Handling
- L701 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (SGP) Provider Unicode Handling
- L705 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Xiaomi MiMo Token Plan (SGP) Provider Unicode Handling
- L718 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan Provider Unicode Handling
- L722 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan Provider Unicode Handling
- L726 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan Provider Unicode Handling
- L734 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan Individual Provider Unicode Handling
- L738 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan Individual Provider Unicode Handling
- L742 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan Individual Provider Unicode Handling
- L750 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan (CN) Provider Unicode Handling
- L754 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan (CN) Provider Unicode Handling
- L758 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Qwen Token Plan (CN) Provider Unicode Handling
- L766 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Kimi For Coding Provider Unicode Handling
- L770 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Kimi For Coding Provider Unicode Handling
- L774 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Kimi For Coding Provider Unicode Handling
- L782 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Vercel AI Gateway Provider Unicode Handling
- L786 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Vercel AI Gateway Provider Unicode Handling
- L790 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Vercel AI Gateway Provider Unicode Handling
- L798 `should handle emoji in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Amazon Bedrock Provider Unicode Handling
- L802 `should handle real-world LinkedIn comment data with emoji` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Amazon Bedrock Provider Unicode Handling
- L806 `should handle unpaired high surrogate (0xD83D) in tool results` → **REVIEWED** tests/reference/unicode-surrogate-suite.py::Amazon Bedrock Provider Unicode Handling

| `uuid.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/ai/test/uuid.test.ts`:

- L17 `generates ordered UUIDv7s while preserving follower timestamps` → **UNVERIFIED** —
- L39 `uses fresh randomness for every UUID tail` → **UNVERIFIED** —

| `validation.test.ts` | 9 | PARTIAL | 8/0/0/0/1 |

Cases in `packages/ai/test/validation.test.ts`:

- L37 `still validates when Function constructor is unavailable` → **UNVERIFIED** —
- L64 `coerces serialized plain JSON schemas with AJV-compatible primitive rules` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L101 `treats null as omission for optional non-nullable properties` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L126 `preserves optional nulls whose referenced schema is nullable` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L146 `preserves a value that already matches a nullable union arm` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L164 `preserves a value that already matches a oneOf nullable union arm` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L173 `still coerces nullable unions when the original value does not match any arm` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L182 `accepts null for nullable array schemas with items` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L194 `rejects invalid coercions for serialized plain JSON schemas` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `xai-oauth.test.ts` | 9 | RUST | 0/0/0/0/9 |

Cases in `packages/ai/test/xai-oauth.test.ts`:

- L85 `uses the device grant, delays polling, and handles pending and slow_down` → **UNVERIFIED** —
- L158 `falls back to the default poll interval when the response reports interval 0` → **UNVERIFIED** —
- L181 `prefers verification_uri_complete when the server provides it` → **UNVERIFIED** —
- L211 `rejects a non-https verification_uri_complete` → **UNVERIFIED** —
- L260 `cancels while waiting for the first token poll` → **UNVERIFIED** —
- L275 `refreshes tokens and preserves an unrotated refresh token` → **UNVERIFIED** —
- L303 `assumes a one-hour lifetime when expires_in is missing` → **UNVERIFIED** —
- L316 `rejects token responses with missing fields` → **UNVERIFIED** —
- L325 `surfaces the upstream error code and description on refresh failure` → **UNVERIFIED** —

| `xai-responses.test.ts` | 11 | PARTIAL | 0/0/0/0/11 |

Cases in `packages/ai/test/xai-responses.test.ts`:

- L116 `excludes retired and redundant models from the built-in catalog` → **UNVERIFIED** —
- L129 `routes every built-in xAI model through Responses` → **UNVERIFIED** —
- L139 `includes Grok 4.7 capabilities and long-context pricing` → **UNVERIFIED** —
- L164 `uses /responses with bearer auth and xAI-compatible request fields` → **UNVERIFIED** —
- L202 `requests encrypted reasoning without an effort override` → **UNVERIFIED** —
- L217 `uses /responses for Grok 4.7 with xhigh effort and encrypted reasoning` → **UNVERIFIED** —
- L240 `uses /responses for Grok 4.3` → **UNVERIFIED** —
- L261 `uses pi's User-Agent by default for Responses requests` → **UNVERIFIED** —
- L283 `lets explicit headers override the default Responses User-Agent` → **UNVERIFIED** —
- L293 `uses pi's User-Agent by default for Completions requests` → **UNVERIFIED** —
- L297 `lets explicit headers override the default Completions User-Agent` → **UNVERIFIED** —

| `xhigh.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/ai/test/xhigh.test.ts`:

- L20 `should work with openai-responses` → **UNVERIFIED** —
- L39 `should error with openai-responses when using xhigh` → **UNVERIFIED** —
- L52 `should error with openai-completions when using xhigh` → **UNVERIFIED** —

| `xiaomi-models.test.ts` | 0 | PARTIAL | 0/0/0/0/0 |

Cases in `packages/ai/test/xiaomi-models.test.ts`:


| `xiaomi-token-plan-ams-anthropic-empty-signature-smoke.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/xiaomi-token-plan-ams-anthropic-empty-signature-smoke.test.ts`:

- L74 `reproduces empty thinking signatures and preserves them for replay` → **UNVERIFIED** —

| `zai-coding-plan-models.test.ts` | 3 | PARTIAL | 3/0/0/0/0 |

Cases in `packages/ai/test/zai-coding-plan-models.test.ts`:

- L4 `exposes GLM-4.6V on the China Coding Plan catalog` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L25 `uses API-equivalent reference costs for Coding Plan models` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main
- L42 `keeps zero costs for Coding Plan models without a matching API price` → **REVIEWED** [js-sdk-only] tests/reference/models-runtime-parity.py::main

| `zen.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/ai/test/zen.test.ts`:

- L15 `${label}: ${model.id}` → **UNVERIFIED** —


## packages/tui/test (42 files)

| Upstream file | Cases | File verdict | Reviewed / Rust name / differential lead / TS-only lead / no lead |
| --- | ---: | --- | --- |
| `autocomplete-skill-slash.test.ts` | 7 | PARTIAL | 0/0/0/0/7 |

Cases in `packages/tui/test/autocomplete-skill-slash.test.ts`:

- L24 `ranks skill:research-idea first for query 'idea'` → **UNVERIFIED** —
- L30 `keeps ordinary slash commands matching` → **UNVERIFIED** —
- L35 `completes commands after leading whitespace and preserves it` → **UNVERIFIED** —
- L57 `completes command arguments after leading whitespace` → **UNVERIFIED** —
- L80 `keeps explicit skill: queries working` → **UNVERIFIED** —
- L86 `lists skills while typing the skill prefix` → **UNVERIFIED** —
- L94 `keeps fuzzy skill-prefix shorthand working` → **UNVERIFIED** —

| `autocomplete.test.ts` | 40 | DIFF | 40/0/0/0/0 |

Cases in `packages/tui/test/autocomplete.test.ts`:

- L59 `extracts / from 'hey /' when forced` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L73 `extracts /A from '/A' when forced` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L89 `does not trigger for slash commands` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L101 `triggers for absolute paths after slash command argument` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L134 `returns all files and folders for empty @ query` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L150 `recognizes @ after CJK punctuation without consuming the preceding text` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L170 `recognizes @ after opening wrappers like ( and backticks` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L185 `preserves CJK characters and embedded @ in attachment paths` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L205 `completes quoted CJK attachments after prose without losing path segments or quotes` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L227 `does not interpret email addresses or @ after ASCII or CJK letters as attachment prefixes` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L238 `matches file with extension in query` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L253 `filters are case insensitive` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L269 `ranks directories before files` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L287 `returns nested file paths` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L302 `matches deeply nested paths` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L319 `matches directory in middle of path with --full-path` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L336 `scopes fuzzy search to relative directories and searches recursively` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L355 `ranks shallower same-score @ matches before deeper matches` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L369 `includes scoped direct children when recursive @ matches are flooded` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L391 `quotes paths containing whitespace or CJK punctuation for @ suggestions` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L408 `includes hidden paths but excludes .git` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L428 `follows symlinked directories for fuzzy @ search` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L450 `returns symlinked directories when matching their name` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L466 `returns symlinked files without requiring type l` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L483 `returns the same @ suggestions when the cwd path contains the query` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L516 `continues autocomplete inside quoted @ paths` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L534 `applies quoted @ completion without duplicating closing quote` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L566 `completes Chinese path prefixes after whitespace or CJK punctuation on Tab` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L597 `treats unquoted separators as boundaries even when a matching literal path exists` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L629 `handles an empty prefix after whitespace or CJK punctuation consistently` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L647 `completes paths after opening wrappers like ( [ { < and backticks` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L668 `completes quoted paths after opening wrappers` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L681 `keeps wrappers that are closed inside the path` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L700 `preserves CJK characters in unprefixed Tab completions` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L713 `preserves ./ prefix when completing paths` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L730 `preserves ./ prefix for directory completions` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L759 `quotes paths containing whitespace or CJK punctuation for direct completion` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L779 `keeps quoted directories before files` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L790 `continues completion inside quoted paths` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter
- L808 `applies quoted completion without duplicating closing quote` → **REVIEWED** src/editor_completion.rs::upstream_suite_adapter

| `bug-regression-isimageline-startswith-bug.test.ts` | 11 | PARTIAL | 0/0/0/0/11 |

Cases in `packages/tui/test/bug-regression-isimageline-startswith-bug.test.ts`:

- L20 `old implementation would return false, causing crash` → **UNVERIFIED** —
- L58 `new implementation returns true correctly` → **UNVERIFIED** —
- L70 `new implementation detects Kitty sequences in any position` → **UNVERIFIED** —
- L87 `new implementation detects iTerm2 sequences in any position` → **UNVERIFIED** —
- L123 `detects image sequences in read tool output` → **UNVERIFIED** —
- L133 `detects Kitty sequences from Image component` → **UNVERIFIED** —
- L142 `handles ANSI codes before image sequences` → **UNVERIFIED** —
- L163 `does NOT crash on very long lines with image sequences` → **UNVERIFIED** —
- L192 `handles lines exactly matching crash log dimensions` → **UNVERIFIED** —
- L213 `does not detect images in regular long text` → **UNVERIFIED** —
- L222 `does not detect images in lines with file paths` → **UNVERIFIED** —

| `colors.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/tui/test/colors.test.ts`:

- L16 `parses hex and OKLCH colors and rejects everything else` → **UNVERIFIED** —
- L23 `gamut-maps OKLCH to sRGB, including the lightness limits` → **UNVERIFIED** —
- L29 `parses OKHSL colors and round-trips them` → **UNVERIFIED** —
- L40 `styles text and closes sequences in reverse order` → **UNVERIFIED** —

| `editor-history-keybindings.test.ts` | 1 | RUST | 0/0/0/0/1 |

Cases in `packages/tui/test/editor-history-keybindings.test.ts`:

- L14 `browses history directly without first moving the cursor` → **UNVERIFIED** —

| `editor.test.ts` | 192 | PARTIAL | 192/0/0/0/0 |

Cases in `packages/tui/test/editor.test.ts`:

- L47 `does nothing on Up arrow when history is empty` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L55 `shows most recent history entry on Up arrow when editor is empty` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L66 `cycles through history entries on repeated Up arrow` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L86 `jumps to start before entering history from a non-empty draft` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L106 `navigates forward through history with Down arrow` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L131 `exits history mode when typing a character` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L142 `exits history mode on setText` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L156 `does not add empty strings to history` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L171 `does not add consecutive duplicates to history` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L185 `allows non-consecutive duplicates in history` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L202 `uses cursor movement instead of history when editor has content` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L218 `limits history to 100 entries` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L239 `places cursor at start after browsing history upward` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L254 `places cursor at end after browsing history downward` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L273 `allows opposite-direction cursor movement within multi-line history entry` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L292 `returns cursor position` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L307 `returns lines as a defensive copy` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L320 `inserts backslash immediately (no buffering)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L329 `converts standalone backslash to newline on Enter` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L338 `inserts backslash normally when followed by other characters` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L347 `does not trigger newline when backslash is not immediately before cursor` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L363 `only removes one backslash when multiple are present` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L378 `ignores printable CSI-u sequences with unsupported modifiers` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L386 `inserts shifted CSI-u letters as text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L394 `inserts shifted xterm modifyOtherKeys letters as text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L404 `inserts mixed ASCII, umlauts, and emojis as literal text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L423 `deletes single-code-unit unicode characters (umlauts) with Backspace` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L437 `deletes multi-code-unit emojis with single Backspace` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L450 `inserts characters at the correct position after cursor movement over umlauts` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L468 `moves cursor across multi-code-unit emojis with single arrow key` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L488 `preserves umlauts across line breaks` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L503 `replaces the entire document with unicode text via setText (paste simulation)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L513 `moves cursor to document start on Ctrl+A and inserts at the beginning` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L525 `deletes words correctly with Ctrl+W and Alt+Backspace` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L575 `navigates words correctly with Ctrl+Left/Right` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L629 `stops at fullwidth Chinese punctuation (issue #4972)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L661 `handles mixed CJK and ASCII word movement` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L707 `centers scroll indicators on wide borders` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L720 `keeps truncated scroll indicators within width and preserves their color (issue #6962)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L745 `wraps lines correctly when text contains wide emojis` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L760 `wraps long text with emojis at correct positions` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L777 `renders isolated Thai and Lao AM clusters without width drift` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L789 `wraps CJK characters correctly (each is 2 columns wide)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L809 `handles mixed ASCII and wide characters in wrapping` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L825 `renders cursor correctly on wide characters` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L841 `does not exceed terminal width with emoji at wrap boundary` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L856 `shows cursor at end of line before wrap, wraps on next char` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L878 `wraps at word boundaries instead of mid-word` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L900 `does not start lines with leading whitespace after word wrap` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L921 `breaks long words (URLs) at character level` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L935 `preserves multiple spaces within words on same line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L947 `handles empty string` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L958 `handles single word that fits exactly` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L971 `wraps word to next line when it ends exactly at terminal width` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L981 `keeps whitespace at terminal width boundary on same line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L991 `handles unbreakable word filling width exactly followed by space` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L999 `wraps word to next line when it fits width but not remaining space` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1007 `keeps word with multi-space and following word together when they fit` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1015 `keeps word with multi-space and following word when they fill width exactly` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1023 `splits when word plus multi-space plus word exceeds width` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1032 `breaks long whitespace at line boundary` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1041 `breaks long whitespace at line boundary 2` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1050 `breaks whitespace spanning full lines` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1059 `force-breaks when wide char after word boundary wrap still overflows` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1077 `splits oversized atomic segment across multiple chunks` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1102 `splits oversized atomic segment at start of line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1122 `splits oversized atomic segment at end of line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1141 `splits consecutive oversized atomic segments` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1163 `wraps normally after oversized atomic segment` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1201 `Ctrl+W saves deleted text to kill ring and Ctrl+Y yanks it` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1214 `Ctrl+U saves deleted text to kill ring` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1234 `Ctrl+K saves deleted text to kill ring` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1247 `Ctrl+Y does nothing when kill ring is empty` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1255 `Alt+Y cycles through kill ring after Ctrl+Y` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1282 `Alt+Y does nothing if not preceded by yank` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1298 `Alt+Y does nothing if kill ring has ≤1 entry` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1311 `consecutive Ctrl+W accumulates into one kill ring entry` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1326 `Ctrl+U accumulates multiline deletes including newlines` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1358 `backward deletions prepend, forward deletions append during accumulation` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1374 `non-delete actions break kill accumulation` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1397 `non-yank actions break Alt+Y chain` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1416 `kill ring rotation persists after cycling` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1444 `consecutive deletions across lines coalesce into one entry` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1469 `Ctrl+K at line end deletes newline and coalesces` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1496 `handles yank in middle of text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1511 `handles yank-pop in middle of text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1536 `multiline yank and yank-pop in middle of text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1564 `Alt+D deletes word forward and saves to kill ring` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1581 `Alt+D at end of line deletes newline` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1598 `does nothing when undo stack is empty` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1605 `coalesces consecutive word characters into one undo unit` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1630 `undoes spaces one at a time` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1652 `undoes newlines and signals next word to capture state` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1678 `undoes backspace` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1693 `undoes forward delete` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1710 `undoes Ctrl+W (delete word backward)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1733 `undoes Ctrl+K (delete to line end)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1760 `undoes Ctrl+U (delete to line start)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1784 `undoes yank` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1801 `undoes single-line paste atomically` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1820 `does not trigger autocomplete during single-line paste` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1840 `decodes CSI-u Ctrl+letter sequences inside bracketed paste (tmux popup)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1850 `undoes multi-line paste atomically` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1869 `undoes insertTextAtCursor atomically` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1888 `insertTextAtCursor handles multiline text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1909 `insertTextAtCursor normalizes CRLF and CR line endings` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1926 `undoes setText to empty string` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1949 `clears undo stack on submit` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L1971 `exits history browsing mode on undo` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2003 `undo restores to pre-history state even after multiple history navigations` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2042 `cursor movement starts new undo unit` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2075 `no-op delete operations do not push undo snapshots` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2096 `undoes autocomplete` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2135 `triggers and debounces symbol completion after CJK punctuation` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2178 `does not auto-trigger after CJK letters or for unprefixed paths` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2221 `requests path completion after CJK punctuation only on Tab` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2242 `completes Chinese path prefixes after whitespace or CJK punctuation with Tab` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2264 `ends unquoted trigger and debounce contexts at whitespace or CJK punctuation` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2297 `re-triggers CJK path completion after accepting directories and deleting` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2347 `auto-applies single force-file suggestion without showing menu` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2388 `shows menu when force-file has multiple suggestions` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2432 `keeps suggestions open when typing in force mode (Tab-triggered)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2484 `debounces @ autocomplete while typing` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2517 `re-queries the autocomplete picker when the cursor moves back into the command name` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2576 `debounces # autocomplete while typing` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2609 `debounces custom triggerCharacters autocomplete while typing` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2635 `resets custom triggerCharacters when provider changes` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2661 `aborts active @ autocomplete when typing continues` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2698 `hides autocomplete when backspacing slash command to empty` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2738 `applies exact typed slash-argument value on Enter even when first item is highlighted` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2794 `selects first prefix match on Enter when typed arg is not exact match` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2845 `highlights unique prefix match as user types (before full exact match)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2894 `selects first prefix match when multiple items match` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L2940 `works for built-in-style command argument completion path (model-like)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3003 `awaits async slash command argument completions` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3028 `ignores invalid slash command argument completion results` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3051 `does not show argument completions when command has no argument completer` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3079 `jumps forward to first occurrence of character on same line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3092 `jumps forward to next occurrence after cursor` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3107 `jumps forward across multiple lines` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3123 `jumps backward to first occurrence before cursor on same line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3136 `jumps backward across multiple lines` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3149 `does nothing when character is not found (forward)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3162 `does nothing when character is not found (backward)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3175 `is case-sensitive` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3195 `cancels jump mode when Ctrl+] is pressed again` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3210 `cancels jump mode on Escape and processes the Escape` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3228 `cancels backward jump mode when Ctrl+Alt+] is pressed again` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3243 `searches for special characters` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3263 `handles empty text gracefully` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3275 `resets lastAction when jumping` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3311 `preserves target column when moving up through a shorter line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3334 `preserves target column when moving down through a shorter line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3355 `resets sticky column on horizontal movement (left arrow)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3380 `resets sticky column on horizontal movement (right arrow)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3407 `resets sticky column on typing` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3431 `resets sticky column on backspace` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3455 `resets sticky column on Ctrl+A (move to line start)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3476 `resets sticky column on Ctrl+E (move to line end)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3500 `resets sticky column on word movement (Ctrl+Left)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3523 `resets sticky column on word movement (Ctrl+Right)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3549 `resets sticky column on undo` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3587 `handles multiple consecutive up/down movements` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3612 `moves correctly through wrapped visual lines without getting stuck` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3636 `handles setText resetting sticky column` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3656 `sets preferredVisualCol when pressing right at end of prompt (last line)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3685 `handles editor resizes when preferredVisualCol is on the same line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3710 `handles editor resizes when preferredVisualCol is on a different line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3748 `rewrapped lines: target fits current visual column` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3774 `rewrapped lines: target shorter than current visual column` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3815 `creates a paste marker for large pastes` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3821 `treats paste marker as single unit for right arrow` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3846 `treats paste marker as single unit for left arrow` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3868 `treats paste marker as single unit for backspace` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3890 `treats paste marker as single unit for forward delete` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3906 `treats paste marker as single unit for word movement` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3930 `undo restores marker after backspace deletion` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3952 `undo after paste marker deletion restores the paste registry` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3967 `undo after deleting the first of two paste markers restores both registry entries` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L3986 `renumbers the paste registry in ascending id order when markers are out of order in text` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4007 `undo after setText restores paste markers and registry` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4022 `handles multiple paste markers in same line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4051 `does not treat manually typed marker-like text as atomic (no valid paste ID)` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4066 `does not crash when paste marker is wider than terminal width` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4089 `does not crash when text + paste marker exceeds terminal width with cursor on marker` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4124 `wordWrapLine re-checks overflow after backtracking to wrap opportunity` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4153 `expands large pasted content literally in getExpandedText` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4175 `snaps to the paste marker start when navigating down into it` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4210 `preserves sticky column when navigating through paste marker line` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4252 `does not get stuck moving down from a multi-visual-line paste marker` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4313 `skips marker continuation VLs when preferred col falls in marker tail` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor
- L4354 `submits large pasted content literally` → **REVIEWED** src/editor.rs::editor_suite_adapter + tests/reference/tui-editor-sdk.py::public Editor

| `fuzzy.test.ts` | 14 | PARTIAL | 14/0/0/0/0 |

Cases in `packages/tui/test/fuzzy.test.ts`:

- L6 `empty query matches everything with score 0` → **REVIEWED** src/fuzzy.rs::upstream_match_empty_query_matches_everything_with_score_0
- L12 `query longer than text does not match` → **REVIEWED** src/fuzzy.rs::upstream_match_query_longer_than_text_does_not_match
- L17 `exact match has good score` → **REVIEWED** src/fuzzy.rs::upstream_match_exact_match_has_good_score
- L23 `characters must appear in order` → **REVIEWED** src/fuzzy.rs::upstream_match_characters_must_appear_in_order
- L31 `case insensitive matching` → **REVIEWED** src/fuzzy.rs::upstream_match_case_insensitive_matching
- L39 `consecutive matches score better than scattered matches` → **REVIEWED** src/fuzzy.rs::upstream_match_consecutive_matches_score_better_than_scattered_matches
- L48 `word boundary matches score better` → **REVIEWED** src/fuzzy.rs::upstream_match_word_boundary_matches_score_better
- L57 `matches swapped alpha numeric tokens` → **REVIEWED** src/fuzzy.rs::upstream_match_matches_swapped_alpha_numeric_tokens
- L64 `empty query returns all items unchanged` → **REVIEWED** src/fuzzy.rs::upstream_filter_empty_query_returns_all_items_unchanged
- L70 `filters out non-matching items` → **REVIEWED** src/fuzzy.rs::upstream_filter_filters_out_non_matching_items
- L78 `sorts results by match quality` → **REVIEWED** src/fuzzy.rs::upstream_filter_sorts_results_by_match_quality
- L86 `prioritizes exact matches over longer prefix matches` → **REVIEWED** src/fuzzy.rs::upstream_filter_prioritizes_exact_matches_over_longer_prefix_matches
- L93 `works with custom getText function` → **REVIEWED** src/fuzzy.rs::upstream_filter_works_with_custom_get_text_function
- L106 `matches slash-separated provider/model queries against reordered text` → **REVIEWED** src/fuzzy.rs::upstream_filter_matches_slash_separated_provider_model_queries_against_reordered_text

| `input.test.ts` | 36 | PARTIAL | 36/0/0/0/0 |

Cases in `packages/tui/test/input.test.ts`:

- L7 `submits value including backslash on Enter` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L28 `inserts backslash as regular character` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L38 `supports a custom prompt and styled placeholder` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L55 `does not overflow with wide CJK and fullwidth text` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L88 `keeps the cursor visible when horizontally scrolling wide text` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L104 `Ctrl+W saves deleted text to kill ring and Ctrl+Y yanks it` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L120 `Ctrl+W preserves ASCII punctuation boundaries` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L134 `Ctrl+W handles Unicode word boundaries` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L154 `Ctrl+U saves deleted text to kill ring` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L169 `Ctrl+K saves deleted text to kill ring` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L182 `Ctrl+Y does nothing when kill ring is empty` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L191 `Alt+Y cycles through kill ring after Ctrl+Y` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L220 `Alt+Y does nothing if not preceded by yank` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L237 `Alt+Y does nothing if kill ring has one entry` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L251 `consecutive Ctrl+W accumulates into one kill ring entry` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L266 `non-delete actions break kill accumulation` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L287 `non-yank actions break Alt+Y chain` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L308 `kill ring rotation persists after cycling` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L335 `backward deletions prepend, forward deletions append during accumulation` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L350 `Alt+D deletes word forward and saves to kill ring` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L367 `Alt+D preserves ASCII punctuation boundaries` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L380 `Alt+D handles Unicode word boundaries` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L400 `handles yank in middle of text` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L415 `handles yank-pop in middle of text` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L440 `does nothing when undo stack is empty` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L447 `coalesces consecutive word characters into one undo unit` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L472 `undoes spaces one at a time` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L494 `undoes backspace` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L509 `undoes forward delete` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L526 `undoes Ctrl+W (delete word backward)` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L549 `undoes Ctrl+K (delete to line end)` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L573 `undoes Ctrl+U (delete to line start)` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L597 `undoes yank` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L614 `undoes paste atomically` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L630 `undoes Alt+D (delete word forward)` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input
- L643 `cursor movement starts new undo unit` → **REVIEWED** [js-sdk-only] tests/reference/tui-input-sdk.py::public Input

| `keybindings.test.ts` | 7 | PARTIAL | 0/0/0/0/7 |

Cases in `packages/tui/test/keybindings.test.ts`:

- L6 `binds Ctrl+J as a default newline alias` → **UNVERIFIED** —
- L14 `binds modified and unmodified editor viewport navigation` → **UNVERIFIED** —
- L23 `leaves dedicated prompt history navigation unbound by default` → **UNVERIFIED** —
- L30 `binds unmodified terminal viewport shortcuts to alternate-screen navigation` → **UNVERIFIED** —
- L49 `does not evict selector confirm when input submit is rebound` → **UNVERIFIED** —
- L58 `does not evict cursor bindings when another action reuses the same key` → **UNVERIFIED** —
- L67 `still reports direct user binding conflicts without evicting defaults` → **UNVERIFIED** —

| `keys.test.ts` | 60 | PARTIAL | 60/0/0/0/0 |

Cases in `packages/tui/test/keys.test.ts`:

- L47 `should match Ctrl+c when pressing Ctrl+С (Cyrillic) with base layout key` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match Ctrl+c when pressing Ctrl+С (Cyrillic) with base layout key
- L56 `should match Ctrl+d when pressing Ctrl+В (Cyrillic) with base layout key` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match Ctrl+d when pressing Ctrl+В (Cyrillic) with base layout key
- L64 `should match Ctrl+z when pressing Ctrl+Я (Cyrillic) with base layout key` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match Ctrl+z when pressing Ctrl+Я (Cyrillic) with base layout key
- L72 `should match Ctrl+Shift+p with base layout key` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match Ctrl+Shift+p with base layout key
- L81 `should still match direct codepoint when no base layout key` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should still match direct codepoint when no base layout key
- L89 `should match super-modified Kitty bindings, including combined modifiers` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match super-modified Kitty bindings, including combined modifiers
- L104 `should match digit bindings via Kitty CSI-u` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match digit bindings via Kitty CSI-u
- L114 `should normalize Kitty keypad functional keys to logical digits, symbols, and navigation` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should normalize Kitty keypad functional keys to logical digits, symbols, and navigation
- L137 `should handle shifted key in format` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should handle shifted key in format
- L146 `should handle event type in format` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should handle event type in format
- L155 `should handle full format with shifted key, base key, and event type` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should handle full format with shifted key, base key, and event type
- L166 `should prefer codepoint for Latin letters even when base layout differs` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should prefer codepoint for Latin letters even when base layout differs
- L175 `should prefer codepoint for symbol keys even when base layout differs` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should prefer codepoint for symbol keys even when base layout differs
- L184 `should not match wrong key even with base layout` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should not match wrong key even with base layout
- L192 `should not match wrong modifiers even with base layout` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should not match wrong modifiers even with base layout
- L202 `should match xterm modifyOtherKeys Ctrl+c` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Ctrl+c
- L208 `should match xterm modifyOtherKeys Ctrl+d` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Ctrl+d
- L214 `should match xterm modifyOtherKeys Ctrl+z` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Ctrl+z
- L220 `should match xterm modifyOtherKeys Enter variants` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Enter variants
- L230 `should match xterm modifyOtherKeys Tab variants` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Tab variants
- L240 `should match xterm modifyOtherKeys Backspace variants` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Backspace variants
- L250 `should match xterm modifyOtherKeys Escape` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Escape
- L256 `should match xterm modifyOtherKeys Space variants` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys Space variants
- L264 `should match xterm modifyOtherKeys symbol combos` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys symbol combos
- L270 `should match xterm modifyOtherKeys digit combos` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys digit combos
- L278 `should match xterm modifyOtherKeys shifted uppercase letters` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm modifyOtherKeys shifted uppercase letters
- L286 `should match Ctrl+Alt+letter via CSI-u when kitty inactive` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match Ctrl+Alt+letter via CSI-u when kitty inactive
- L292 `should match Ctrl+Alt+letter via xterm modifyOtherKeys` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match Ctrl+Alt+letter via xterm modifyOtherKeys
- L300 `should match legacy Ctrl+c` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match legacy Ctrl+c
- L306 `should match legacy Ctrl+d` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match legacy Ctrl+d
- L312 `should match escape key` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match escape key
- L316 `should match legacy linefeed as enter` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match legacy linefeed as enter
- L322 `should treat linefeed as shift+enter when kitty active` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should treat linefeed as shift+enter when kitty active
- L330 `should parse ctrl+space` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse ctrl+space
- L336 `should match legacy Ctrl+symbol` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match legacy Ctrl+symbol
- L351 `should match legacy Ctrl+Alt+symbol` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match legacy Ctrl+Alt+symbol
- L369 `should treat raw 0x08 as plain backspace outside Windows Terminal` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should treat raw 0x08 as plain backspace outside Windows Terminal
- L382 `should treat raw 0x08 as ctrl+backspace in local Windows Terminal` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should treat raw 0x08 as ctrl+backspace in local Windows Terminal
- L400 `should treat raw 0x08 as plain backspace in Windows Terminal over SSH` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should treat raw 0x08 as plain backspace in Windows Terminal over SSH
- L418 `should parse legacy alt-prefixed sequences when kitty inactive` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse legacy alt-prefixed sequences when kitty inactive
- L467 `should match arrow keys` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match arrow keys
- L474 `should match SS3 arrows and home/end` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match SS3 arrows and home/end
- L483 `should match xterm Ctrl-modified viewport navigation` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match xterm Ctrl-modified viewport navigation
- L494 `should match legacy function keys and clear` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match legacy function keys and clear
- L500 `should match alt+arrows` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match alt+arrows
- L505 `should match rxvt modifier sequences` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should match rxvt modifier sequences
- L516 `should decode Kitty keypad functional keys to printable characters` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should decode Kitty keypad functional keys to printable characters
- L531 `should decode printable xterm modifyOtherKeys sequences` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should decode printable xterm modifyOtherKeys sequences
- L542 `should return Latin key name when base layout key is present` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should return Latin key name when base layout key is present
- L550 `should prefer codepoint for Latin letters when base layout differs` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should prefer codepoint for Latin letters when base layout differs
- L558 `should prefer codepoint for symbol keys when base layout differs` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should prefer codepoint for symbol keys when base layout differs
- L566 `should return key name from codepoint when no base layout` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should return key name from codepoint when no base layout
- L573 `should parse shifted uppercase CSI-u letters as shift+letter` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse shifted uppercase CSI-u letters as shift+letter
- L580 `should ignore Kitty CSI-u with unsupported modifiers` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should ignore Kitty CSI-u with unsupported modifiers
- L588 `should parse legacy Ctrl+letter` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse legacy Ctrl+letter
- L594 `should parse special keys` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse special keys
- L605 `should parse arrow keys` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse arrow keys
- L612 `should parse SS3 arrows and home/end` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse SS3 arrows and home/end
- L621 `should parse legacy function and modifier sequences` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse legacy function and modifier sequences
- L629 `should parse double bracket pageUp` → **REVIEWED** tests/reference/upstream-suites/keys-suite.py::should parse double bracket pageUp

| `latex.test.ts` | 20 | PARTIAL | 20/0/0/0/0 |

Cases in `packages/tui/test/latex.test.ts`:

- L9 `renders ${JSON.stringify(source)}` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L295 `renders common symbols, roots, sums, and integrals` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L302 `renders common accents and binomial notation` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L309 `renders extended symbols and negated relations` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L317 `renders relational algebra join operators` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L326 `renders delimiter commands and invisible delimiters` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L334 `renders named, modular, overlaid, and underlaid operators` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L340 `renders indexed roots and additional accents and wrappers` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L357 `renders additional display environments` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L368 `uses natural case conditions and aligns matrix columns` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L379 `composes matrices with fractions and adjacent matrices` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L417 `normalizes relation, multiplication, and named-operator spacing` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L432 `treats a backslash followed by a line ending as control space` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L444 `stacks operator limits in display mode` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L457 `centers even case rows around a middle brace` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L464 `stacks fractions in display mode` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L475 `keeps nested display fractions linear` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L495 `lays out unsupported and nested scripts while keeping script fractions linear` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L505 `returns undefined for unsupported commands` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex
- L509 `returns undefined for malformed groups and environments` → **REVIEWED** vendor/pi-tui/latex.mjs::renderLatex

| `layout.test.ts` | 15 | PARTIAL | 0/0/0/0/15 |
| `markdown.test.ts` | 81 | PARTIAL | 80/0/0/0/1 |

Cases in `packages/tui/test/markdown.test.ts`:

- L31 `caches transformed Markdown by source and available width` → **UNVERIFIED** —
- L69 `should render simple nested list` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L95 `should render deeply nested list` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L116 `should render ordered nested list` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L136 `should normalize ordered list markers by default` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L144 `should preserve source list markers when configured` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L172 `should render mixed ordered and unordered nested lists` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L192 `should render blank lines between loose list items` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L223 `should render task list markers` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L231 `should maintain numbering when code blocks are not indented (LLM output)` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L268 `should indent wrapped unordered list lines` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L276 `should indent wrapped ordered list lines` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L284 `should indent wrapped ordered list lines with multi-digit markers` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L292 `should indent wrapped nested list lines` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L300 `should indent wrapped nested list lines under ordered parents` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L308 `should render and wrap blockquotes inside list items` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L316 `should render and wrap code blocks inside list items` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L331 `should render simple table` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L355 `should render row dividers between data rows` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L373 `should keep column width at least the longest word` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L401 `should render table with alignment` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L423 `should handle tables with varying column widths` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L444 `should wrap table cells when table exceeds available width` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L472 `should not leak wrapped link styles into table borders or plain cells` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L523 `should restore the enclosing style after a wrapped table link` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L571 `should wrap long cell content to multiple lines` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L596 `should wrap long unbroken tokens inside table cells (not only at line start)` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L633 `should wrap styled inline code inside table cells without breaking borders` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L660 `should handle extremely narrow width gracefully` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L683 `should render table correctly when it fits naturally` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L709 `should respect paddingX when calculating table width` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L733 `should not add a trailing blank line when table is the last rendered block` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L755 `should render lists and tables together` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L786 `renders inline dollar and parenthesis delimiters` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L799 `renders display dollar delimiters without Markdown escape corruption` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L816 `renders display bracket delimiters` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L835 `aligns matrix rows with the opening delimiter` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L856 `renders lower limits beneath display operators` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L871 `renders math inside lists and tables` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L890 `does not treat currency, shell variables, or code spans as math` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L905 `preserves unsupported and incomplete LaTeX exactly` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L915 `preserves incomplete backslash delimiters while streaming` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L929 `does not render LaTeX inside escaped delimiters or code fences` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L937 `allows LaTeX rendering to be disabled` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L969 `switches from raw to rendered math when a streamed delimiter closes` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L986 `should normalize escaped punctuation by default` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L994 `should preserve source backslash escapes when configured` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1006 `should preserve gray italic styling after inline code` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1034 `should preserve gray italic styling after bold text` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1060 `should not leak styles into following lines when rendered in TUI` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1100 `should have only one blank line between code block and following paragraph` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1130 `should normalize paragraph and code block spacing to one blank line` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1160 `should not add a trailing blank line when code block is the last rendered block` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1178 `should have only one blank line between divider and following paragraph` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1206 `should not add a trailing blank line when divider is the last rendered block` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1220 `should have only one blank line between heading and following paragraph` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1246 `should not add a trailing blank line when heading is the last rendered block` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1260 `should have only one blank line between blockquote and following paragraph` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1288 `should not add a trailing blank line when blockquote is the last rendered block` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1302 `should apply consistent styling to all lines in lazy continuation blockquote` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1337 `should apply consistent styling to explicit multiline blockquote` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1367 `should render list content inside blockquotes` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1390 `should wrap long blockquote lines and add border to each wrapped line` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1416 `should properly indent wrapped blockquote lines with styling` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1447 `should render inline formatting inside blockquotes and reapply quote styling after` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1479 `should preserve heading styling after inline code` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1508 `should preserve heading styling after inline code for h1` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1524 `should not leak h1 underline into padding when inline code is the last token` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1548 `should preserve heading styling after bold text` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1564 `should render ~~text~~ as strikethrough` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1576 `should keep ~text~ as plain text` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1593 `should not duplicate URL for autolinked emails` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1607 `should not duplicate URL for bare URLs` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1620 `should show URL in parentheses when hyperlinks are not supported` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1632 `should show mailto URL in parentheses when hyperlinks are not supported` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1644 `should emit OSC 8 hyperlink sequence when terminal supports hyperlinks` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1665 `should use OSC 8 for mailto links when terminal supports hyperlinks` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1679 `should use OSC 8 for bare URLs when terminal supports hyperlinks` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1696 `should render content with HTML-like tags as text` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1717 `should render HTML tags in code blocks correctly` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter
- L1733 `stabilizes partial closing fence rendering` → **REVIEWED** src/interactive/markdown/upstream.rs::upstream_suite_adapter

| `mouse-components.test.ts` | 9 | PARTIAL | 0/0/0/0/9 |

Cases in `packages/tui/test/mouse-components.test.ts`:

- L86 `positions a single-line input cursor on press` → **UNVERIFIED** —
- L96 `selects and activates list rows` → **UNVERIFIED** —
- L119 `activates settings rows` → **UNVERIFIED** —
- L140 `ignores hover and clicks visible select-list row ${row} after scrolling` → **UNVERIFIED** —
- L174 `ignores hover and clicks visible settings row ${row} after scrolling` → **UNVERIFIED** —
- L209 `keeps a delegating overlay focused when its nested input is clicked` → **UNVERIFIED** —
- L228 `keeps a settings list focused when a click in its submenu closes the submenu` → **UNVERIFIED** —
- L267 `positions and focuses the multiline editor through alternate-screen dispatch` → **UNVERIFIED** —
- L286 `selects and copies editor text on drag instead of moving the cursor` → **UNVERIFIED** —

| `native-clipboard-linux.test.ts` | 10 | PARTIAL | 5/0/0/0/5 |

Cases in `packages/tui/test/native-clipboard-linux.test.ts`:

- L113 `validates X11 incremental property metadata before accumulating bytes` → **REVIEWED** src/clipboard_native_linux.rs::tests::validates_incremental_property_metadata_before_accumulating
- L118 `bounds private clipboard work and preserves cleanup: ${mode}` → **UNVERIFIED** —
- L129 `keeps JS responsive during stalled X11 connection setup: ${method}` → **UNVERIFIED** —
- L159 `decodes X11 STRING as Latin-1` → **REVIEWED** tests/clipboard_native_linux.rs::reads_utf8_latin1_and_large_incremental_text_and_images
- L172 `reads UTF8_STRING when X11 TARGETS is refused` → **REVIEWED** tests/clipboard_native_linux.rs::reads_utf8_string_when_targets_is_refused
- L180 `returns null for empty X11 clipboards and text-only selections` → **REVIEWED** tests/clipboard_native_linux.rs::empty_selections_and_text_only_selections_have_no_image
- L193 `preserves X11 Unicode and incremental text/image transfers` → **REVIEWED** tests/clipboard_native_linux.rs::reads_utf8_latin1_and_large_incremental_text_and_images
- L214 `reports X11 transfer ${mode} as an exception, not an unavailable display` → **UNVERIFIED** —
- L230 `frees partially received X11 ${content} after invalid metadata` → **UNVERIFIED** —
- L237 `times out stalled X11 ${content} after a partial transfer without blocking JS` → **UNVERIFIED** —

| `native-module-path.test.ts` | 2 | RUST | 0/0/0/0/2 |

Cases in `packages/tui/test/native-module-path.test.ts`:

- L8 `resolves native helpers from the installed TUI package when the module is bundled elsewhere` → **UNVERIFIED** —
- L26 `keeps standalone binary fallbacks when the TUI package is unavailable` → **UNVERIFIED** —

| `native-platform.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/tui/test/native-platform.test.ts`:

- L8 `Linux ARM64 prebuild supports 64 KB system pages` → **UNVERIFIED** —
- L30 `writes Windows clipboard text through the native helper without command fallbacks` → **UNVERIFIED** —
- L44 `uses the native platform helper directly as the clipboard API` → **UNVERIFIED** —
- L58 `Linux loads X11 lazily and rechecks DISPLAY` → **UNVERIFIED** —

| `overlay-non-capturing.test.ts` | 44 | PARTIAL | 0/0/0/0/44 |
| `overlay-options.test.ts` | 26 | PARTIAL | 22/0/0/0/4 |

Cases in `packages/tui/test/overlay-options.test.ts`:

- L54 `should truncate overlay lines that exceed declared width` → **REVIEWED** src/extensions/custom-ui.mjs::show (truncateToWidth to the resolved width) and src/extensions/custom_ui.rs::Views::paint
- L75 `should handle overlay with complex ANSI sequences without crashing` → **REVIEWED** src/extensions/host.cjs::safeRendererLine and src/extensions/custom-ui.mjs::show
- L96 `should handle overlay composited on styled base content` → **UNVERIFIED** —
- L123 `should handle wide characters at overlay boundary` → **REVIEWED** src/extensions/custom-ui.mjs::show (truncateToWidth wide-character path)
- L141 `should handle overlay positioned at terminal edge` → **REVIEWED** src/extensions/custom-ui.mjs::show (width and col clamping)
- L159 `should handle overlay on base content with OSC sequences` → **UNVERIFIED** —
- L188 `should render overlay at percentage of terminal width` → **REVIEWED** src/extensions/custom-ui.mjs::show (size percentage of terminal columns)
- L202 `should respect minWidth when widthPercent results in smaller width` → **REVIEWED** src/extensions/custom-ui.mjs::show (minWidth applied before clamping)
- L218 `should position overlay at top-left` → **REVIEWED** src/extensions/custom-ui.mjs::show (position anchor top/left)
- L233 `should position overlay at bottom-right` → **REVIEWED** src/extensions/custom-ui.mjs::show (position anchor bottom/right)
- L251 `should position overlay at top-center` → **REVIEWED** src/extensions/custom-ui.mjs::show (position anchor top/center)
- L273 `should clamp negative margins to zero` → **REVIEWED** src/extensions/custom-ui.mjs::show (margin clamp)
- L294 `should respect margin as number` → **REVIEWED** src/extensions/custom-ui.mjs::show (scalar margin expansion)
- L315 `should respect margin object` → **REVIEWED** src/extensions/custom-ui.mjs::show (per-side margin object)
- L338 `should apply offsetX and offsetY from anchor position` → **REVIEWED** src/extensions/custom-ui.mjs::show (offsetX/offsetY applied in locate)
- L357 `should position with rowPercent and colPercent` → **REVIEWED** src/extensions/custom-ui.mjs::show (row/col percentage of available space)
- L382 `rowPercent 0 should position at top` → **REVIEWED** src/extensions/custom-ui.mjs::show (row percentage 0)
- L397 `rowPercent 100 should position at bottom` → **REVIEWED** src/extensions/custom-ui.mjs::show (row percentage 100)
- L414 `should truncate overlay to maxHeight` → **REVIEWED** src/extensions/custom-ui.mjs::show (maxHeight slice)
- L434 `should truncate overlay to maxHeightPercent` → **REVIEWED** src/extensions/custom-ui.mjs::show (maxHeight percentage of terminal rows)
- L455 `row and col should override anchor` → **REVIEWED** src/extensions/custom-ui.mjs::show (explicit row/col in locate)
- L475 `should render multiple overlays with later ones on top` → **REVIEWED** src/extensions/custom_ui.rs::Views::apply (layers repainted in creation order)
- L500 `should handle overlays at different positions without interference` → **REVIEWED** src/extensions/custom_ui.rs::Views::apply (independent layer bounds)
- L524 `should properly hide overlays in stack order` → **REVIEWED** src/extensions/custom-ui.mjs::show (handle.hide) and src/extensions/custom_ui.rs::Views::apply
- L558 `hideOverlay() leaves the cursor visible` → **UNVERIFIED** —
- L570 `overlay handle hide() leaves the cursor visible` → **UNVERIFIED** —

| `overlay-short-content.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/tui/test/overlay-short-content.test.ts`:

- L28 `should render overlay when content is shorter than terminal height` → **UNVERIFIED** —

| `regression-overlay-cjk-boundary.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/tui/test/regression-overlay-cjk-boundary.test.ts`:

- L7 `excludes a wide grapheme from before when overlay starts inside it` → **UNVERIFIED** —
- L17 `keeps ASCII before-segment behavior at the same boundary` → **UNVERIFIED** —
- L25 `composites an overlay at the requested column when it starts inside a wide grapheme` → **UNVERIFIED** —
- L37 `composites an overlay when it starts at a wide grapheme boundary` → **UNVERIFIED** —

| `regression-regional-indicator-width.test.ts` | 5 | PARTIAL | 5/0/0/0/0 |

Cases in `packages/tui/test/regression-regional-indicator-width.test.ts`:

- L6 `treats partial flag grapheme as full-width to avoid streaming render drift` → **REVIEWED** src/width.rs::upstream_suite_adapter
- L18 `wraps intermediate partial-flag list line before overflow` → **REVIEWED** src/width.rs::upstream_suite_adapter
- L28 `treats all regional-indicator singleton graphemes as width 2` → **REVIEWED** src/width.rs::upstream_suite_adapter
- L39 `keeps full flag pairs at width 2` → **REVIEWED** src/width.rs::upstream_suite_adapter
- L46 `keeps common streaming emoji intermediates at stable width` → **REVIEWED** src/width.rs::upstream_suite_adapter

| `regression-sigwinch-kill-eacces.test.ts` | 3 | PARTIAL | 0/0/0/0/3 |

Cases in `packages/tui/test/regression-sigwinch-kill-eacces.test.ts`:

- L9 `does not throw when kill(2) returns EACCES for self-signal` → **UNVERIFIED** —
- L27 `does not call kill on win32` → **UNVERIFIED** —
- L42 `preserves other error codes` → **UNVERIFIED** —

| `regression-slice-by-column-ansi-order.test.ts` | 2 | PARTIAL | 2/0/0/0/0 |

Cases in `packages/tui/test/regression-slice-by-column-ansi-order.test.ts`:

- L7 `keeps a reset at the slice start after earlier style codes` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L12 `does not leak color into text after a highlighted token` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py

| `select-list.test.ts` | 5 | PARTIAL | 5/0/0/0/0 |

Cases in `packages/tui/test/select-list.test.ts`:

- L21 `normalizes multiline descriptions to single line` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L38 `keeps descriptions aligned when the primary text is truncated` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L54 `uses the configured minimum primary column width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L70 `uses the configured maximum primary column width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L90 `allows overriding primary truncation while preserving description alignment` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py

| `settings-list.test.ts` | 2 | PARTIAL | 2/0/0/0/0 |

Cases in `packages/tui/test/settings-list.test.ts`:

- L23 `includes spaces in an active search instead of changing the selected setting` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L43 `keeps Space as a change shortcut before a search query is entered` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py

| `stdin-buffer.test.ts` | 59 | DIFF | 59/0/0/0/0 |

Cases in `packages/tui/test/stdin-buffer.test.ts`:

- L38 `should pass through regular characters immediately` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L43 `should pass through multiple regular characters` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L48 `should handle unicode characters` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L55 `should pass through complete mouse SGR sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L61 `should pass through complete arrow key sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L67 `should pass through complete function key sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L73 `should pass through meta key sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L79 `should pass through SS3 sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L87 `should buffer incomplete mouse SGR sequence` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L101 `should buffer incomplete CSI sequence` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L112 `should buffer split across many chunks` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L128 `should flush incomplete sequence after timeout` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L138 `should flush a lone ESC as Escape when CR arrives after the timeout` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L151 `should merge ESC + CR split across chunks within a larger timeout` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L166 `does not apply the sequence timeout to a lone ESC` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L181 `keeps fragmented mouse sequences buffered across delayed chunks by default` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L196 `should handle characters followed by escape sequence` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L201 `should handle escape sequence followed by characters` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L206 `should handle multiple complete sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L211 `should handle partial sequence with preceding characters` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L222 `should handle Kitty CSI u press events` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L228 `should handle Kitty CSI u release events` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L234 `should handle batched Kitty press and release` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L240 `should handle multiple batched Kitty events` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L246 `should handle Kitty arrow keys with event type` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L252 `should handle Kitty functional keys with event type` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L258 `should split ESC+ESC+CSI into standalone ESC and the CSI sequence (WezTerm Escape key regression)` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L267 `should split ESC+ESC+CSI with no modifier (no num_lock)` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L272 `should still emit ESC+ESC as a single sequence when not followed by a new escape` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L278 `should handle plain characters mixed with Kitty sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L284 `should drop raw duplicate character after matching Kitty printable sequence` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L289 `should drop raw duplicate character after matching Kitty printable sequence across chunks` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L295 `should keep non-matching plain character after Kitty printable sequence` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L300 `should keep raw character after modified Kitty printable sequence` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L305 `should handle rapid typing simulation with Kitty protocol` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L313 `should handle mouse press event` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L318 `should handle mouse release event` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L323 `should handle mouse move event` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L328 `should handle split mouse events` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L336 `should handle multiple mouse events` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L341 `should handle old-style mouse sequence (ESC[M + 3 bytes)` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L346 `should buffer incomplete old-style mouse sequence` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L359 `should handle empty input` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L365 `should handle lone escape character with timeout` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L374 `flushes a lone escape promptly with the longer default sequence timeout` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L385 `should handle lone escape character with explicit flush` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L393 `should handle buffer input` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L398 `should handle very long sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L406 `should flush incomplete sequences` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L413 `should return empty array if nothing to flush` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L418 `should emit flushed data via timeout` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L430 `should clear buffered content without emitting` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L459 `should emit paste event for complete bracketed paste` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L470 `should handle paste arriving in chunks` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L482 `should handle paste with input before and after` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L491 `should handle paste with newlines` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L498 `should handle paste with unicode` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L507 `should clear buffer on destroy` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter
- L515 `should clear pending timeouts on destroy` → **REVIEWED** src/stdin_buffer_cases.rs::stdin_buffer_cases::upstream_suite_adapter

| `tab-width.test.ts` | 4 | PARTIAL | 0/0/0/0/4 |

Cases in `packages/tui/test/tab-width.test.ts`:

- L38 `keeps slice helper widths consistent with visible width` → **UNVERIFIED** —
- L47 `keeps overlay segment widths consistent with visible width` → **UNVERIFIED** —
- L61 `keeps tabs inside terminal control sequences byte-identical` → **UNVERIFIED** —
- L73 `keeps tab-containing overlays on one physical terminal row` → **UNVERIFIED** —

| `terminal-colors.test.ts` | 5 | PARTIAL | 0/1/0/0/4 |

Cases in `packages/tui/test/terminal-colors.test.ts`:

- L95 `parses color scheme reports` → **RUST** src/terminal_palette.rs::parses_color_scheme_reports
- L107 `parses OSC 10, 11, and 4 replies` → **UNVERIFIED** —
- L137 `queries all colors in one write and consumes the replies` → **UNVERIFIED** —
- L161 `resolves on DA1 with the replies that arrived, in query order` → **UNVERIFIED** —
- L179 `reports late replies after a timeout and consumes them until DA1` → **UNVERIFIED** —

| `terminal-image.test.ts` | 73 | PARTIAL | 73/0/0/0/0 |

Cases in `packages/tui/test/terminal-image.test.ts`:

- L74 `should detect iTerm2 image escape sequence at start of line` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L80 `should detect iTerm2 image escape sequence with text before it` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L86 `should detect iTerm2 image escape sequence in middle of long line` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L93 `should detect iTerm2 image escape sequence at end of line` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L98 `should detect minimal iTerm2 image escape sequence` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L105 `should detect Kitty image escape sequence at start of line` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L111 `should detect Kitty image escape sequence with text before it` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L117 `should detect Kitty image escape sequence with padding` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L125 `should detect image sequences in very long lines (304k+ chars)` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L142 `should detect image sequences when terminal doesn't support images` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L149 `should detect image sequences with ANSI codes before them` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L155 `should detect image sequences with ANSI codes after them` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L162 `should not detect images in plain text lines` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L167 `should not detect images in lines with only ANSI codes` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L172 `should not detect images in lines with cursor movement codes` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L177 `should not detect images in lines with partial iTerm2 sequences` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L183 `should not detect images in lines with partial Kitty sequences` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L189 `should not detect images in empty lines` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L193 `should not detect images in lines with newlines only` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L200 `should detect images when line has both Kitty and iTerm2 sequences` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L205 `should detect image in line with multiple text and image segments` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L210 `should not falsely detect image in line with file path containing keywords` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L219 `defaults to hyperlinks: false for unknown terminals` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L227 `applies environment overrides` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L240 `preserves auto-detection for auto environment overrides` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L255 `applies and clears programmatic overrides` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L269 `bypasses the tmux probe when hyperlinks are overridden` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L284 `enables hyperlinks under tmux when the client forwards them` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L292 `disables hyperlinks under tmux when the client does not forward them` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L300 `checks tmux capability when TERM starts with 'tmux'` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L311 `forces hyperlinks: false when TERM starts with 'screen'` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L319 `enables hyperlinks for Ghostty` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L326 `does not disable Ghostty images solely because cmux is present` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L334 `enables hyperlinks for Kitty` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L341 `enables hyperlinks for WezTerm` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L348 `enables images and hyperlinks for Warp via TERM_PROGRAM` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L357 `enables images and hyperlinks for Warp via WARP_SESSION_ID` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L366 `enables images and hyperlinks for Warp via WARP_TERMINAL_SESSION_UUID` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L375 `disables images for Warp inside tmux` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L390 `enables hyperlinks for iTerm2` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L397 `enables hyperlinks for VSCode` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L404 `enables Alacritty capabilities for Zed` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L410 `enables truecolor and hyperlinks for Windows Terminal outside multiplexers` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L419 `enables truecolor without hyperlinks for JetBrains terminal` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L428 `does not inherit Windows Terminal truecolor through tmux` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L437 `trusts explicit truecolor hints through tmux` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L446 `detects truecolor from direct-color TERM values` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L454 `includes the decoded payload size in OSC 1337 metadata` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L461 `can request no terminal-side cursor movement` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L466 `suppresses Kitty replies for delete commands` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L472 `preserves renderImage's default terminal-side cursor movement` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L486 `can opt renderImage into no terminal-side cursor movement` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L500 `registers metadata and crops a partially visible placement` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L524 `creates placement-only commands for uploaded and cropped images` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L542 `honors maxHeightCells by reducing rendered width` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L556 `caps Image component height to a square pixel box by default` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L576 `places image sequence on first line with empty padding rows` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L601 `truncates long image fallback lines to render width` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L643 `reserves at least one Kitty row for thin images` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L651 `keeps Kitty placement, reserved lines, and cropping metadata consistent across width changes` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L683 `keeps the ceiling placement when rounding down would increase distortion` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L691 `keeps height-limited Kitty columns, reservations, and crop metadata consistent` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L719 `chooses thin Kitty widths by proportions while keeping at least one column` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L740 `keeps iTerm2's ceiling width when height-limited` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L749 `keeps iTerm2's ceiling-based reserved lines and cursor offset` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L770 `shortens home-prefixed absolute paths without hyperlinks` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L781 `wraps shortened absolute paths in OSC 8 file links when hyperlinks are enabled` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L799 `leaves bare basenames unchanged and does not hyperlink them` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L810 `omits filename segment when not provided` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L821 `wraps text in OSC 8 open and close sequences` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L826 `preserves ANSI styling inside the hyperlink` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L834 `works with empty text` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter
- L839 `works with file:// URIs` → **REVIEWED** src/terminal_image.rs::upstream_suite_adapter

| `terminal.test.ts` | 22 | PARTIAL | 0/1/0/0/21 |

Cases in `packages/tui/test/terminal.test.ts`:

- L12 `uses PI_TUI_ESC_TIMEOUT when configured` → **UNVERIFIED** —
- L17 `ignores invalid PI_TUI_ESC_TIMEOUT values` → **UNVERIFIED** —
- L24 `defaults to 100ms over SSH` → **UNVERIFIED** —
- L29 `defaults to 10ms otherwise` → **UNVERIFIED** —
- L35 `rewrites Return to CSI-u Shift+Enter when native Shift detection is enabled and Shift is pressed` → **UNVERIFIED** —
- L39 `leaves Return unchanged when native Shift detection is disabled` → **UNVERIFIED** —
- L43 `leaves Return unchanged when Shift is not pressed` → **UNVERIFIED** —
- L47 `leaves non-Return input unchanged` → **UNVERIFIED** —
- L54 `rewrites Apple Terminal Return to CSI-u Shift+Enter when Shift is pressed` → **UNVERIFIED** —
- L58 `leaves Apple Terminal Return unchanged when Shift is not pressed` → **UNVERIFIED** —
- L62 `leaves non-Apple Terminal Return unchanged when Shift is pressed` → **UNVERIFIED** —
- L66 `leaves non-Return input unchanged` → **UNVERIFIED** —
- L132 `queries Kitty mode before enabling modifyOtherKeys fallback` → **UNVERIFIED** —
- L143 `activates Kitty mode for non-zero negotiated flags` → **UNVERIFIED** —
- L161 `falls back to modifyOtherKeys for zero Kitty flags` → **UNVERIFIED** —
- L177 `falls back to modifyOtherKeys for device attributes without Kitty flags` → **UNVERIFIED** —
- L190 `forwards device attributes replies that answer other queries` → **UNVERIFIED** —
- L205 `forwards normal input while waiting for Kitty response` → **UNVERIFIED** —
- L217 `tracks split Kitty confirmation` → **RUST** src/keyboard_protocol.rs::tracks_split_kitty_confirmation
- L236 `replays buffered CSI-prefix input when it is not a Kitty response` → **UNVERIFIED** —
- L256 `writes a valid OSC 9;4 clear sequence` → **UNVERIFIED** —
- L276 `falls back to COLUMNS and LINES before default dimensions` → **UNVERIFIED** —

| `truncate-to-width.test.ts` | 16 | PARTIAL | 15/0/0/0/1 |

Cases in `packages/tui/test/truncate-to-width.test.ts`:

- L6 `keeps output within width for very large unicode input` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L14 `preserves ANSI styling for kept text and resets before and after ellipsis` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L23 `closes a BEL-terminated OSC 8 link when truncating its label` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L31 `handles malformed ANSI escape prefixes without hanging` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L38 `clips wide ellipsis safely and brackets it with resets` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L44 `returns the original text when it already fits even if ellipsis is too wide` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L49 `pads truncated output to requested width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L54 `adds a trailing reset when truncating without an ellipsis` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L60 `keeps a contiguous prefix instead of skipping a wide grapheme and resuming later` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L67 `counts tabs inline and skips ANSI inline` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L71 `counts Indic conjunct spacing code points within grapheme clusters` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L82 `keeps ordinary combining marks zero-width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L93 `keeps CJK and Japanese width accounting unchanged` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L100 `counts Myanmar marks that terminals allocate cells for` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L114 `keeps Thai and Lao AM clusters at their normal cell width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L121 `normalizes Thai and Lao AM vowels only for terminal output` → **UNVERIFIED** —

| `truncated-text.test.ts` | 9 | PARTIAL | 9/0/0/0/0 |

Cases in `packages/tui/test/truncated-text.test.ts`:

- L11 `pads output lines to exactly match width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L23 `pads output with vertical padding lines to width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L36 `truncates long text and pads to width` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L51 `preserves ANSI codes in output and pads correctly` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L65 `truncates styled text and adds reset code before ellipsis` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L79 `handles text that fits exactly` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L93 `handles empty text` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L101 `stops at newline and only shows first line` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py
- L116 `truncates first line even with newlines in text` → **REVIEWED** [js-sdk-only] tests/reference/tui-text-sdk.py

| `tui-alt-screen.test.ts` | 63 | PARTIAL | 0/0/0/0/63 |
| `tui-cell-size-input.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/tui/test/tui-cell-size-input.test.ts`:

- L46 `forwards bare escape even when a cell size query was sent at startup` → **UNVERIFIED** —
- L62 `consumes cell size responses and still forwards later user input` → **UNVERIFIED** —

| `tui-overlay-style-leak.test.ts` | 2 | PARTIAL | 0/0/0/0/2 |

Cases in `packages/tui/test/tui-overlay-style-leak.test.ts`:

- L53 `should not leak styles when a trailing reset sits beyond the last visible column (no overlay)` → **UNVERIFIED** —
- L66 `should not leak styles when overlay slicing drops trailing SGR resets` → **UNVERIFIED** —

| `tui-render.test.ts` | 28 | PARTIAL | 0/0/0/0/28 |
| `tui-shrink.test.ts` | 1 | PARTIAL | 0/0/0/0/1 |

Cases in `packages/tui/test/tui-shrink.test.ts`:

- L22 `clears all rendered lines when content shrinks to zero` → **UNVERIFIED** —

| `visible-width.test.ts` | 4 | PARTIAL | 4/0/0/0/0 |

Cases in `packages/tui/test/visible-width.test.ts`:

- L6 `measures styled ASCII without counting escape sequences` → **REVIEWED** src/width.rs::upstream_suite_adapter
- L13 `counts tabs as three columns in styled text` → **REVIEWED** src/width.rs::upstream_suite_adapter
- L17 `measures styled non-ASCII text` → **REVIEWED** src/width.rs::upstream_suite_adapter
- L22 `treats unterminated escape sequences as zero-width control characters` → **REVIEWED** src/width.rs::upstream_suite_adapter

| `wheel-scroll.test.ts` | 6 | PARTIAL | 6/0/0/0/0 |

Cases in `packages/tui/test/wheel-scroll.test.ts`:

- L11 `uses fixed line counts regardless of timing` → **REVIEWED** src/wheel_scroll.rs::upstream_suite_adapter
- L18 `keeps one line per event in auto mode when the terminal already accelerates` → **REVIEWED** src/wheel_scroll.rs::upstream_suite_adapter
- L23 `scales auto mode with wheel velocity` → **REVIEWED** src/wheel_scroll.rs::upstream_suite_adapter
- L31 `does not accelerate bursts of events for a single notch` → **REVIEWED** src/wheel_scroll.rs::upstream_suite_adapter
- L36 `resets acceleration on direction changes and pauses` → **REVIEWED** src/wheel_scroll.rs::upstream_suite_adapter
- L43 `carries fractional lines between events` → **REVIEWED** src/wheel_scroll.rs::upstream_suite_adapter

| `word-navigation.test.ts` | 19 | RUST | 19/0/0/0/0 |

Cases in `packages/tui/test/word-navigation.test.ts`:

- L6 `basic words: hello world` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L12 `dotted: foo.bar` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L19 `colon: foo:bar` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L26 `path: path/to/file` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L36 `CJK mixed` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L44 `whitespace at boundaries` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L50 `punctuation run: foo...bar` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L57 `cursor at 0 returns 0` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L63 `basic words: hello world` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L69 `dotted: foo.bar` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L76 `colon: foo:bar` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L83 `path: path/to/file` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L92 `CJK mixed` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L107 `whitespace at boundaries` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L113 `punctuation run: foo...bar` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L120 `cursor at end returns end` → **REVIEWED** src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace
- L180 `backward skips word then stops before atomic marker` → **REVIEWED** src/editor.rs::word_navigation_treats_paste_markers_as_atomic_segments
- L184 `backward skips whitespace then atomic marker as one unit` → **REVIEWED** src/editor.rs::word_navigation_treats_paste_markers_as_atomic_segments
- L188 `forward skips atomic marker as one unit` → **REVIEWED** src/editor.rs::word_navigation_treats_paste_markers_as_atomic_segments

| `wrap-ansi.test.ts` | 19 | DIFF | 19/0/0/0/0 |

Cases in `packages/tui/test/wrap-ansi.test.ts`:

- L7 `should not apply underline style before the styled text` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_underline_is_not_applied_before_the_styled_text
- L23 `should not have whitespace before underline reset code` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_no_whitespace_before_underline_reset
- L33 `should not bleed underline to padding - each line should end with reset for underline only` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_underline_reset_does_not_reach_padding
- L55 `should preserve background color across wrapped lines without full reset` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_background_survives_wraps_without_full_reset
- L73 `should reset underline but preserve background when wrapping underlined text inside background` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_underline_reset_keeps_background
- L104 `should handle LF, CRLF, and CR line endings` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_splits_lf_crlf_and_cr
- L113 `should preserve ANSI state across CRLF and CR line endings` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_state_survives_crlf_and_cr
- L124 `should wrap plain text correctly` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_wraps_plain_text
- L134 `should break CJK runs at grapheme boundaries after Latin text` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_breaks_cjk_after_latin
- L144 `should preserve color codes when wrapping CJK runs` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_keeps_color_across_cjk_runs
- L158 `should ignore OSC 133 semantic markers in visible width` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_osc133_markers_have_no_width
- L163 `should ignore OSC sequences terminated with ST in visible width` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_osc_st_markers_have_no_width
- L168 `should treat isolated regional indicators as width 2` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_isolated_regional_indicator_is_two_cells
- L173 `should truncate trailing whitespace that exceeds width` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_truncates_trailing_whitespace
- L178 `should preserve color codes across wraps` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_keeps_color_across_wraps
- L199 `re-emits OSC 8 open at the start of continuation lines` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_reopens_hyperlink_on_continuation
- L221 `closes OSC 8 before each line break` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_closes_hyperlink_before_breaks
- L238 `preserves BEL terminators when wrapping OAuth-style hyperlinks` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_preserves_bel_terminator
- L253 `does not emit OSC 8 sequences on lines that are outside the hyperlink` → **REVIEWED** src/wrap.rs::upstream_wrap_ansi_no_hyperlink_codes_outside_link


## Inventory entries with no file in this tree

- None.

## Summary

- Upstream test files walked: 519
- Upstream cases extracted: 5044
- REVIEWED: 2678
  - Native Rust verified: 2319
  - Extension-host / vendored JS only: 359
- RUST: 3
- DIFF: 198
- TS-ONLY: 29
- UNVERIFIED: 2136
- Auditable unverified list: `docs/unverified-upstream-cases.txt` (2366 entries)


#![cfg(unix)]
use std::process::Command;

#[test]
fn extension_commands_run_during_a_live_turn_and_builtins_queue_with_alt_enter() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/turn_commands.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn interactive_debug_stays_local_and_preserves_the_draft() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/reference/interactive-debug.py"),
            env!("CARGO_BIN_EXE_typo"),
            "--check-write-error",
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn mcp_sign_in_accepts_loopback_and_pasted_redirects_in_the_terminal() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_terminal_oauth.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn mcp_manager_enables_servers_and_saves_tool_exposure() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_manager.py"),
            env!("CARGO_BIN_EXE_typo"),
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn terminal_signals_restore_the_terminal_and_reap_shell_children() {
    let status = Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/terminal_signals.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn interactive_conversation_on_a_pseudoterminal() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/terminal.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn session_selection_on_a_pseudoterminal() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/session_picker.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn resume_does_not_delete_a_session_another_typo_is_working_in() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/session_delete_busy.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn names_from_settings_and_files_cannot_drive_the_terminal() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/terminal_escapes.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn a_broken_keybindings_file_is_named() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/broken_keybindings.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn reopened_calls_keep_their_order_and_their_results() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/history_order.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn renaming_a_searched_session_keeps_it_selected() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/session_picker_rename.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn clipboard_image_paste_through_the_terminal() {
    let fixture = if cfg!(target_os = "macos") {
        "clipboard_image.py"
    } else {
        "clipboard_wayland.py"
    };
    let status = Command::new("python3")
        .arg(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(fixture),
        )
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn terminal_modes_editing_and_exit_output() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/editor.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn rxvt_key_sequences_are_consumed_instead_of_typed() {
    let status = Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/key_sequences.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn modify_other_keys_printable_decoding_reaches_the_prompt() {
    let status = Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/key_decoding.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn fork_selects_a_message_and_opens_an_editable_draft() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fork.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_dialogs_accept_keys_timeout_and_abort() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extension_dialog.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn navigates_session_tree_without_forking() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tree.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn branch_summary_rejects_tool_calls_and_length_limited_replies() {
    let status = Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/tree_summary_errors.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn shell_hooks_render_and_persist_in_both_editor_modes() {
    let status = Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/user_bash.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn fullscreen_scrolls_the_session_transcript_and_preserves_the_draft() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/viewport.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn renders_streaming_and_saved_tool_and_assistant_messages() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/transcript.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_oauth_login_cancellation_and_concurrent_refresh() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extension_oauth.py"),
            env!("CARGO_BIN_EXE_typo"),
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extension-oauth.mjs"
            ),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn an_address_is_tried_before_a_key_is_asked_for_and_a_provider_can_be_renamed() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/provider_address.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn connecting_a_provider_keeps_the_default_and_leaving_or_removing_does_as_asked() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/provider_default.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn provider_login_rotates_credentials_and_logout_removes_them_live() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/provider_auth.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn chatgpt_sign_in_keeps_the_full_callback_url_and_retries_invalid_input() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/provider_setup.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn approval_dialog_names_esc_as_deny_and_the_model_is_told_to_stop() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/approval_dialog.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn concurrent_extension_tools_render_updates_in_fullscreen() {
    let status = Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/parallel_render.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_tool_renderers_update_live_and_replay_at_both_detail_levels() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/transcript.py"),
            env!("CARGO_BIN_EXE_typo"),
            "--custom",
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn xai_oauth_device_flow_refresh_and_inference() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/xai_oauth.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn kimi_oauth_device_refresh_and_model_bearer_header_on_a_pseudoterminal() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/kimi_oauth.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn radius_oauth_account_login_and_refresh_on_a_pseudoterminal() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/radius_oauth.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn codex_oauth_browser_device_and_refresh_on_a_pseudoterminal() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/codex_oauth.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn transport_setting_reaches_next_and_restarted_provider_requests() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/transport_settings.py"),
            env!("CARGO_BIN_EXE_typo"),
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/provider-stream.mjs"
            ),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_widgets_follow_the_editor_and_dispose_replaced_components() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/widgets.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn scoped_models_edits_persistence_and_cycling() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/scoped_models.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn shares_session_via_gist_or_radius_and_can_cancel() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/share.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn native_path_attachments_and_command_arguments_complete_without_extensions() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/path_completion.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn timp_is_hidden_without_its_flag() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/timp_hidden.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn timp_proxy_is_started_shared_repaired_and_stopped() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/timp_proxy.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn completes_discovered_slash_commands_without_losing_the_draft() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/editor_completion.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn bug_reports_export_consented_session_and_upload_metadata_without_transcript() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/bug_report.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn bug_report_summary_consent_offline_and_cancellation() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/bug_summary.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn llama_download_searches_selects_and_cancels_with_isolated_credentials() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/llama_download.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn copilot_device_authorization_discovers_models_and_refreshes_account_tokens() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/copilot_oauth.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn openrouter_permanent_keys_and_loopback_login() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/openrouter_oauth.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn chatgpt_sign_in_uses_the_issued_client_and_direct_responses_token() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/chatgpt_oauth.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn meta_oauth_device_login_key_mint_refresh_and_inference() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/meta_oauth.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_terminal_listeners_chain_consume_and_unsubscribe() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extension_terminal_input.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_theme_catalog_named_selection_and_runtime_instance() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/extension_themes.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/themes/dark.json"
        ))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn theme_discovery_keeps_cli_roots_shallow_and_uses_content_names() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/theme_resources.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/themes/dark.json"
        ))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn cross_workspace_session_startup_uses_the_saved_project_and_launcher_files() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/session_startup.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/themes/dark.json"
        ))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_header_replaces_the_document_banner_in_both_terminal_modes() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/extension_header.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn startup_lists_the_loaded_resources_and_scoped_models() {
    assert!(
        Command::new("python3")
            .args([
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/startup_listing.py"),
                env!("CARGO_BIN_EXE_typo"),
            ])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn startup_surfaces_ordered_skill_diagnostics_even_when_quiet() {
    assert!(
        Command::new("python3")
            .args([
                "-c",
                include_str!("fixtures/skill_diagnostics.py"),
                env!("CARGO_BIN_EXE_typo"),
            ])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn extension_custom_components_render_and_process_terminal_input() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/extension_custom_ui.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn working_indicator_updates_in_both_modes_and_yields_to_streams_and_dialogs() {
    assert!(
        Command::new("python3")
            .args([
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/working_indicator.py"),
                env!("CARGO_BIN_EXE_typo")
            ])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn extension_custom_editor_factory_preserves_draft_and_native_keybindings() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/extension_custom_editor.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_public_editor_component_drives_the_native_tui() {
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/extension_public_editor.py"
        ))
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn saved_assistant_markdown_renders_with_the_tui_theme_and_terminal_link_capabilities() {
    assert!(
        Command::new("python3")
            .args([
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/saved_markdown.py"),
                env!("CARGO_BIN_EXE_typo")
            ])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn legacy_extension_warning_requires_one_key_before_startup() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/deprecated_extensions.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn reload_switches_to_a_newer_binary_on_disk() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/reload_binary.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn dev_reload_switches_to_a_rebuilt_binary_but_never_over_a_draft() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dev_reload.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn first_start_remembers_free_mode_or_own_account() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/startup_mode.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn ctrl_c_on_a_first_start_question_leaves_and_saves_nothing() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/first_start_interrupt.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn lists_and_forms_keep_what_they_promise() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/picker_screens.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn pasted_line_breaks_never_confirm_in_a_selector() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/selector_paste.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn escape_and_ctrl_c_cancel_a_running_compaction_and_keep_typed_keys() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/command_cancel.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn slash_commands_and_print_mode_answer_in_words_that_stay() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/command_answers.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn a_shell_command_runs_with_no_provider_connected() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/shell_without_provider.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn custom_headers_are_not_sent_to_a_new_address_without_asking() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/provider_headers.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn document_panel_takes_pastes_and_keeps_the_theme() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/doc_panel.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

// Adapted from Pi v1.0.0 args.test.ts. See reference/LICENSE.
use typo::{normalize_session_name, parse_args};
#[test]
fn parses_version_flag_1() {
    let a = parse_args(["--version"].map(str::to_owned));
    assert!(a.version);
}
#[test]
fn parses_v_shorthand_2() {
    let a = parse_args(["-v"].map(str::to_owned));
    assert!(a.version);
}
#[test]
fn _version_takes_precedence_over_other_args_3() {
    let a = parse_args(["--version", "--help", "some message"].map(str::to_owned));
    assert!(a.version);
    assert!(a.help);
    assert!(a.messages.contains(&"some message".into()));
}
#[test]
fn parses_help_flag_4() {
    let a = parse_args(["--help"].map(str::to_owned));
    assert!(a.help);
}
#[test]
fn parses_h_shorthand_5() {
    let a = parse_args(["-h"].map(str::to_owned));
    assert!(a.help);
}
#[test]
fn parses_print_flag_6() {
    let a = parse_args(["--print"].map(str::to_owned));
    assert!(a.print);
}
#[test]
fn parses_p_shorthand_7() {
    let a = parse_args(["-p"].map(str::to_owned));
    assert!(a.print);
}
#[test]
fn parses_prompt_after_p_even_when_it_starts_with_yaml_frontmatter_8() {
    let a = parse_args(["-p", "---\ntitle: hello\n---\nSay hi."].map(str::to_owned));
    assert!(a.print);
    assert_eq!(
        a.messages,
        vec!["---\ntitle: hello\n---\nSay hi.".to_owned()] as Vec<String>
    );
    assert_eq!(a.unknown_flags.len(), 0);
}
#[test]
fn does_not_consume_options_after_p_as_prompts_9() {
    let a = parse_args(["-p", "--provider", "openai", "Say hi."].map(str::to_owned));
    assert!(a.print);
    assert_eq!(a.provider.as_deref(), Some("openai"));
    assert_eq!(a.messages, vec!["Say hi.".to_owned()] as Vec<String>);
}
#[test]
fn parses_continue_flag_10() {
    let a = parse_args(["--continue"].map(str::to_owned));
    assert!(a.continue_session);
}
#[test]
fn parses_c_shorthand_11() {
    let a = parse_args(["-c"].map(str::to_owned));
    assert!(a.continue_session);
}
#[test]
fn parses_resume_flag_12() {
    let a = parse_args(["--resume"].map(str::to_owned));
    assert!(a.resume);
}
#[test]
fn parses_r_shorthand_13() {
    let a = parse_args(["-r"].map(str::to_owned));
    assert!(a.resume);
}
#[test]
fn parses_provider_14() {
    let a = parse_args(["--provider", "openai"].map(str::to_owned));
    assert_eq!(a.provider.as_deref(), Some("openai"));
}
#[test]
fn parses_model_15() {
    let a = parse_args(["--model", "gpt-4o"].map(str::to_owned));
    assert_eq!(a.model.as_deref(), Some("gpt-4o"));
}
#[test]
fn parses_api_key_16() {
    let a = parse_args(["--api-key", "sk-test-key"].map(str::to_owned));
    assert_eq!(a.api_key.as_deref(), Some("sk-test-key"));
}
#[test]
fn parses_system_prompt_17() {
    let a = parse_args(["--system-prompt", "You are a helpful assistant"].map(str::to_owned));
    assert_eq!(
        a.system_prompt.as_deref(),
        Some("You are a helpful assistant")
    );
}
#[test]
fn parses_append_system_prompt_18() {
    let a = parse_args(["--append-system-prompt", "Additional context"].map(str::to_owned));
    assert_eq!(
        a.append_system_prompt,
        vec!["Additional context".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_multiple_append_system_prompt_flags_19() {
    let a = parse_args(
        [
            "--append-system-prompt",
            "Context A",
            "--append-system-prompt",
            "Context B",
        ]
        .map(str::to_owned),
    );
    assert_eq!(
        a.append_system_prompt,
        vec!["Context A".to_owned(), "Context B".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_session_20() {
    let a = parse_args(["--session", "/path/to/session.jsonl"].map(str::to_owned));
    assert_eq!(a.session.as_deref(), Some("/path/to/session.jsonl"));
}
#[test]
fn parses_session_id_21() {
    let a = parse_args(["--session-id", "orchestrated-session"].map(str::to_owned));
    assert_eq!(a.session_id.as_deref(), Some("orchestrated-session"));
}
#[test]
fn parses_fork_22() {
    let a = parse_args(["--fork", "1234abcd"].map(str::to_owned));
    assert_eq!(a.fork.as_deref(), Some("1234abcd"));
    assert_eq!(a.messages, vec![] as Vec<String>);
}
#[test]
fn parses_export_23() {
    let a = parse_args(["--export", "session.jsonl"].map(str::to_owned));
    assert_eq!(a.export.as_deref(), Some("session.jsonl"));
}
#[test]
fn parses_thinking_24() {
    let a = parse_args(["--thinking", "high"].map(str::to_owned));
    assert_eq!(a.thinking.as_deref(), Some("high"));
}
#[test]
fn parses_models_as_comma_separated_list_25() {
    let a = parse_args(["--models", "gpt-4o,claude-sonnet,gemini-pro"].map(str::to_owned));
    assert_eq!(
        a.models,
        vec![
            "gpt-4o".to_owned(),
            "claude-sonnet".to_owned(),
            "gemini-pro".to_owned()
        ] as Vec<String>
    );
}
#[test]
fn parses_mode_text_26() {
    let a = parse_args(["--mode", "text"].map(str::to_owned));
    assert_eq!(a.mode.as_deref(), Some("text"));
    assert_eq!(a.errors, vec![] as Vec<String>);
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn parses_mode_json_27() {
    let a = parse_args(["--mode", "json"].map(str::to_owned));
    assert_eq!(a.mode.as_deref(), Some("json"));
    assert_eq!(a.errors, vec![] as Vec<String>);
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn parses_mode_rpc_28() {
    let a = parse_args(["--mode", "rpc"].map(str::to_owned));
    assert_eq!(a.mode.as_deref(), Some("rpc"));
    assert_eq!(a.errors, vec![] as Vec<String>);
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn rejects_invalid_mode_value_yaml_29() {
    let a = parse_args(["--mode", "yaml", "--version"].map(str::to_owned));
    assert!(a.mode.is_none());
    assert!(a.version);
    assert_eq!(a.messages, vec![] as Vec<String>);
    assert_eq!(a.unknown_flags.len(), 0);
    assert_eq!(
        a.errors,
        vec!["Invalid mode \"yaml\". Valid values: text, json, rpc".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn rejects_invalid_mode_value_empty_30() {
    let a = parse_args(["--mode", "", "--version"].map(str::to_owned));
    assert!(a.mode.is_none());
    assert!(a.version);
    assert_eq!(a.messages, vec![] as Vec<String>);
    assert_eq!(a.unknown_flags.len(), 0);
    assert_eq!(
        a.errors,
        vec!["Invalid mode \"\". Valid values: text, json, rpc".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn reports_a_missing_mode_value_31() {
    let a = parse_args(["--mode"].map(str::to_owned));
    assert!(a.mode.is_none());
    assert_eq!(a.unknown_flags.len(), 0);
    assert_eq!(
        a.errors,
        vec!["--mode requires text, json, or rpc".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn does_not_consume_another_option_as_a_mode_value_32() {
    let a = parse_args(["--mode", "--version"].map(str::to_owned));
    assert!(a.mode.is_none());
    assert!(a.version);
    assert_eq!(a.unknown_flags.len(), 0);
    assert_eq!(
        a.errors,
        vec!["--mode requires text, json, or rpc".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn reports_an_invalid_mode_value_after_a_valid_one_33() {
    let a = parse_args(["--mode", "json", "--mode", "yaml"].map(str::to_owned));
    assert_eq!(a.mode.as_deref(), Some("json"));
    assert_eq!(
        a.errors,
        vec!["Invalid mode \"yaml\". Valid values: text, json, rpc".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn parses_name_flag_with_value_34() {
    let a = parse_args(["--name", "my-session"].map(str::to_owned));
    assert_eq!(a.name.as_deref(), Some("my-session"));
}
#[test]
fn parses_n_shorthand_35() {
    let a = parse_args(["-n", "quick-session"].map(str::to_owned));
    assert_eq!(a.name.as_deref(), Some("quick-session"));
}
#[test]
fn preserves_empty_values_for_main_validation_36() {
    let a = parse_args(["--name", ""].map(str::to_owned));
    assert_eq!(a.name.as_deref(), Some(""));
}
#[test]
fn normalizes_display_names_and_rejects_whitespace_only_values_37() {
    assert_eq!(
        normalize_session_name("  named session  "),
        Some("named session")
    );
    assert!(normalize_session_name("   ").is_none());
    assert!(normalize_session_name("\u{feff}").is_none());
    assert_eq!(normalize_session_name("\u{85}"), Some("\u{85}"));
}
#[test]
fn reports_missing_value_38() {
    let a = parse_args(["--name"].map(str::to_owned));
    assert!(a.name.is_none());
    assert_eq!(
        a.errors,
        vec!["--name requires a value".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn works_alongside_other_flags_39() {
    let a = parse_args(
        [
            "--name",
            "named-run",
            "--print",
            "--model",
            "gpt-4o",
            "hello",
        ]
        .map(str::to_owned),
    );
    assert_eq!(a.name.as_deref(), Some("named-run"));
    assert!(a.print);
    assert_eq!(a.model.as_deref(), Some("gpt-4o"));
    assert_eq!(a.messages, vec!["hello".to_owned()] as Vec<String>);
}
#[test]
fn parses_no_session_flag_40() {
    let a = parse_args(["--no-session"].map(str::to_owned));
    assert!(a.no_session);
}
#[test]
fn preserves_custom_session_ids_for_non_persisting_commands_41() {
    let a = parse_args(["--session-id", "ephemeral-id", "--help"].map(str::to_owned));
    assert_eq!(a.session_id.as_deref(), Some("ephemeral-id"));
    assert!(a.help);
    let a = parse_args(["--session-id", "ephemeral-id", "--list-models"].map(str::to_owned));
    assert_eq!(a.session_id.as_deref(), Some("ephemeral-id"));
    assert_eq!(a.list_models, Some(None));
    let a = parse_args(["--session-id", "ephemeral-id", "--no-session"].map(str::to_owned));
    assert_eq!(a.session_id.as_deref(), Some("ephemeral-id"));
    assert!(a.no_session);
}
#[test]
fn parses_single_extension_42() {
    let a = parse_args(["--extension", "./my-extension.ts"].map(str::to_owned));
    assert_eq!(
        a.extension,
        vec!["./my-extension.ts".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_e_shorthand_43() {
    let a = parse_args(["-e", "./my-extension.ts"].map(str::to_owned));
    assert_eq!(
        a.extension,
        vec!["./my-extension.ts".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_multiple_extension_flags_44() {
    let a = parse_args(["--extension", "./ext1.ts", "-e", "./ext2.ts"].map(str::to_owned));
    assert_eq!(
        a.extension,
        vec!["./ext1.ts".to_owned(), "./ext2.ts".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_no_extensions_flag_45() {
    let a = parse_args(["--no-extensions"].map(str::to_owned));
    assert!(a.no_extensions);
}
#[test]
fn parses_no_extensions_with_explicit_e_flags_46() {
    let a = parse_args(["--no-extensions", "-e", "foo.ts", "-e", "bar.ts"].map(str::to_owned));
    assert!(a.no_extensions);
    assert_eq!(
        a.extension,
        vec!["foo.ts".to_owned(), "bar.ts".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_single_skill_47() {
    let a = parse_args(["--skill", "./skill-dir"].map(str::to_owned));
    assert_eq!(a.skill, vec!["./skill-dir".to_owned()] as Vec<String>);
}
#[test]
fn parses_multiple_skill_flags_48() {
    let a = parse_args(["--skill", "./skill-a", "--skill", "./skill-b"].map(str::to_owned));
    assert_eq!(
        a.skill,
        vec!["./skill-a".to_owned(), "./skill-b".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_single_prompt_template_49() {
    let a = parse_args(["--prompt-template", "./prompts"].map(str::to_owned));
    assert_eq!(
        a.prompt_template,
        vec!["./prompts".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_multiple_prompt_template_flags_50() {
    let a =
        parse_args(["--prompt-template", "./one", "--prompt-template", "./two"].map(str::to_owned));
    assert_eq!(
        a.prompt_template,
        vec!["./one".to_owned(), "./two".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_single_theme_51() {
    let a = parse_args(["--theme", "./theme.json"].map(str::to_owned));
    assert_eq!(a.theme, vec!["./theme.json".to_owned()] as Vec<String>);
}
#[test]
fn parses_multiple_theme_flags_52() {
    let a = parse_args(["--theme", "./dark.json", "--theme", "./light.json"].map(str::to_owned));
    assert_eq!(
        a.theme,
        vec!["./dark.json".to_owned(), "./light.json".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_use_theme_53() {
    let a = parse_args(["--use-theme", "light"].map(str::to_owned));
    assert_eq!(a.use_theme.as_deref(), Some("light"));
}
#[test]
fn reports_when_the_theme_name_value_is_missing_54() {
    let a = parse_args(["--use-theme", "--print"].map(str::to_owned));
    assert!(a.use_theme.is_none());
    assert!(a.print);
    assert_eq!(
        a.errors,
        vec!["--use-theme requires a theme name".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn parses_no_skills_flag_55() {
    let a = parse_args(["--no-skills"].map(str::to_owned));
    assert!(a.no_skills);
}
#[test]
fn parses_no_prompt_templates_flag_56() {
    let a = parse_args(["--no-prompt-templates"].map(str::to_owned));
    assert!(a.no_prompt_templates);
}
#[test]
fn parses_no_themes_flag_57() {
    let a = parse_args(["--no-themes"].map(str::to_owned));
    assert!(a.no_themes);
}
#[test]
fn parses_no_context_files_flag_58() {
    let a = parse_args(["--no-context-files"].map(str::to_owned));
    assert!(a.no_context_files);
}
#[test]
fn parses_nc_shorthand_59() {
    let a = parse_args(["-nc"].map(str::to_owned));
    assert!(a.no_context_files);
}
#[test]
fn parses_approve_60() {
    let a = parse_args(["--approve"].map(str::to_owned));
    assert_eq!(a.project_trust_override, Some(true));
}
#[test]
fn parses_a_shorthand_61() {
    let a = parse_args(["-a"].map(str::to_owned));
    assert_eq!(a.project_trust_override, Some(true));
}
#[test]
fn parses_no_approve_62() {
    let a = parse_args(["--no-approve"].map(str::to_owned));
    assert_eq!(a.project_trust_override, Some(false));
}
#[test]
fn parses_na_shorthand_63() {
    let a = parse_args(["-na"].map(str::to_owned));
    assert_eq!(a.project_trust_override, Some(false));
}
#[test]
fn parses_verbose_flag_64() {
    let a = parse_args(["--verbose"].map(str::to_owned));
    assert!(a.verbose);
}
#[test]
fn parses_offline_flag_65() {
    let a = parse_args(["--offline"].map(str::to_owned));
    assert!(a.offline);
}
#[test]
fn parses_regular_mode_66() {
    let a = parse_args(["--tui-mode", "regular"].map(str::to_owned));
    assert_eq!(a.tui_mode.as_deref(), Some("regular"));
}
#[test]
fn parses_fullscreen_mode_67() {
    let a = parse_args(["--tui-mode", "fullscreen"].map(str::to_owned));
    assert_eq!(a.tui_mode.as_deref(), Some("fullscreen"));
}
#[test]
fn rejects_invalid_modes_68() {
    let a = parse_args(["--tui-mode", "other"].map(str::to_owned));
    assert!(a.tui_mode.is_none());
    assert_eq!(
        a.errors,
        vec!["Invalid TUI mode \"other\". Valid values: regular, fullscreen".to_owned()]
            as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn requires_a_mode_69() {
    let a = parse_args(["--tui-mode"].map(str::to_owned));
    assert!(a.tui_mode.is_none());
    assert_eq!(
        a.errors,
        vec!["--tui-mode requires regular or fullscreen".to_owned()] as Vec<String>
    );
    assert_eq!(a.warnings, vec![] as Vec<String>);
}
#[test]
fn does_not_recognize_the_old_ui_mode_flag_70() {
    let a = parse_args(["--ui-mode", "fullscreen"].map(str::to_owned));
    assert!(a.tui_mode.is_none());
    assert_eq!(
        a.unknown_flags.get("ui-mode"),
        Some(&Some("fullscreen".to_owned()))
    );
}
#[test]
fn parses_no_tools_flag_71() {
    let a = parse_args(["--no-tools"].map(str::to_owned));
    assert!(a.no_tools);
}
#[test]
fn parses_nt_shorthand_72() {
    let a = parse_args(["-nt"].map(str::to_owned));
    assert!(a.no_tools);
}
#[test]
fn parses_no_builtin_tools_flag_73() {
    let a = parse_args(["--no-builtin-tools"].map(str::to_owned));
    assert!(a.no_builtin_tools);
}
#[test]
fn parses_nbt_shorthand_74() {
    let a = parse_args(["-nbt"].map(str::to_owned));
    assert!(a.no_builtin_tools);
}
#[test]
fn parses_tools_flag_75() {
    let a = parse_args(["--tools", "read,bash"].map(str::to_owned));
    assert_eq!(
        a.tools,
        vec!["read".to_owned(), "bash".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_t_shorthand_76() {
    let a = parse_args(["-t", "read,bash"].map(str::to_owned));
    assert_eq!(
        a.tools,
        vec!["read".to_owned(), "bash".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_exclude_tools_flag_77() {
    let a = parse_args(["--exclude-tools", "read,bash"].map(str::to_owned));
    assert_eq!(
        a.exclude_tools,
        vec!["read".to_owned(), "bash".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_xt_shorthand_78() {
    let a = parse_args(["-xt", "read,bash"].map(str::to_owned));
    assert_eq!(
        a.exclude_tools,
        vec!["read".to_owned(), "bash".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_no_tools_with_explicit_tools_flags_79() {
    let a = parse_args(["--no-tools", "--tools", "read,bash"].map(str::to_owned));
    assert!(a.no_tools);
    assert_eq!(
        a.tools,
        vec!["read".to_owned(), "bash".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_no_builtin_tools_with_explicit_tools_flags_80() {
    let a = parse_args(["--no-builtin-tools", "--tools", "read,bash"].map(str::to_owned));
    assert!(a.no_builtin_tools);
    assert_eq!(
        a.tools,
        vec!["read".to_owned(), "bash".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_plain_text_messages_81() {
    let a = parse_args(["hello", "world"].map(str::to_owned));
    assert_eq!(
        a.messages,
        vec!["hello".to_owned(), "world".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_file_arguments_82() {
    let a = parse_args(["@README.md", "@src/main.ts"].map(str::to_owned));
    assert_eq!(
        a.file_args,
        vec!["README.md".to_owned(), "src/main.ts".to_owned()] as Vec<String>
    );
}
#[test]
fn parses_mixed_messages_and_file_args_83() {
    let a = parse_args(["@file.txt", "explain this", "@image.png"].map(str::to_owned));
    assert_eq!(
        a.file_args,
        vec!["file.txt".to_owned(), "image.png".to_owned()] as Vec<String>
    );
    assert_eq!(a.messages, vec!["explain this".to_owned()] as Vec<String>);
}
#[test]
fn captures_unknown_long_flags_with_string_values_84() {
    let a = parse_args(["--unknown-flag", "message"].map(str::to_owned));
    assert_eq!(a.messages, vec![] as Vec<String>);
    assert_eq!(
        a.unknown_flags.get("unknown-flag"),
        Some(&Some("message".to_owned()))
    );
}
#[test]
fn captures_unknown_boolean_long_flags_85() {
    let a = parse_args(["--unknown-flag"].map(str::to_owned));
    assert_eq!(a.unknown_flags.get("unknown-flag"), Some(&None));
}
#[test]
fn captures_unknown_long_flags_with_equals_syntax_86() {
    let a = parse_args(["--unknown-flag=value"].map(str::to_owned));
    assert_eq!(
        a.unknown_flags.get("unknown-flag"),
        Some(&Some("value".to_owned()))
    );
}
#[test]
fn parses_multiple_flags_together_87() {
    let a = parse_args(
        [
            "--provider",
            "anthropic",
            "--model",
            "claude-sonnet",
            "--print",
            "--thinking",
            "high",
            "@prompt.md",
            "Do the task",
        ]
        .map(str::to_owned),
    );
    assert_eq!(a.provider.as_deref(), Some("anthropic"));
    assert_eq!(a.model.as_deref(), Some("claude-sonnet"));
    assert!(a.print);
    assert_eq!(a.thinking.as_deref(), Some("high"));
    assert_eq!(a.file_args, vec!["prompt.md".to_owned()] as Vec<String>);
    assert_eq!(a.messages, vec!["Do the task".to_owned()] as Vec<String>);
}

#[test]
fn empty_provider_and_model_values_are_treated_as_absent_for_truthiness_parity() {
    // The reference parser keeps an empty string, but every downstream check
    // gates on JS truthiness. Rust represents that same semantic state as None.
    let a = parse_args(["--provider", "", "--model", ""].map(str::to_owned));
    assert!(a.provider.is_none());
    assert!(a.model.is_none());
    assert_eq!(a.errors, vec![] as Vec<String>);
    assert_eq!(a.warnings, vec![] as Vec<String>);

    let a = parse_args(["--provider", "", "--model", "gpt-4o"].map(str::to_owned));
    assert!(a.provider.is_none());
    assert_eq!(a.model.as_deref(), Some("gpt-4o"));

    let a = parse_args(["--provider", "openai", "--model", ""].map(str::to_owned));
    assert_eq!(a.provider.as_deref(), Some("openai"));
    assert!(a.model.is_none());
}

#[test]
fn help_and_version_are_available_without_provider_or_filesystem_setup() {
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(args)
            .env_clear()
            .env("PI_CODING_AGENT_DIR", "/dev/null/unreadable")
            .output()
            .unwrap()
    };
    let help = run(&["-h"]);
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    for flag in [
        "--mode text|json|rpc",
        "--model ID",
        "--resume",
        "--no-session",
        "--tools",
        "--export",
        "@file",
        "--thinking",
    ] {
        assert!(text.contains(flag), "{flag}");
    }
    assert_eq!(
        run(&["--help", "--version"]).stdout,
        format!("{}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
}

#[test]
fn startup_reports_all_argument_diagnostics_in_command_line_order() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--mode", "bogus", "--thinking", "wrong", "--name"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8(out.stderr)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [
            "Error: Invalid mode \"bogus\". Valid values: text, json, rpc",
            "Warning: Invalid thinking level \"wrong\". Valid values: off, minimal, low, medium, high, xhigh, max",
            "Error: --name requires a value",
        ]
    );
}

#[test]
fn end_of_options_treats_dash_prompts_as_messages_88() {
    // Upstream suite/regressions/7269-cli-end-of-options.test.ts.
    for prompt in [
        "- summarize the following points for me",
        "--answer my question briefly",
    ] {
        let a = parse_args(["-ne", "--no-session", "-p", "--", prompt].map(str::to_owned));
        assert_eq!(a.messages, vec![prompt.to_owned()] as Vec<String>);
        assert_eq!(a.unknown_flags.len(), 0);
        assert_eq!(a.errors, vec![] as Vec<String>);
        assert_eq!(a.warnings, vec![] as Vec<String>);
    }
}

#[test]
fn end_of_options_stops_option_parsing_while_retaining_file_handling_89() {
    // Upstream suite/regressions/7269-cli-end-of-options.test.ts.
    let a = parse_args(
        [
            "--unknown-flag",
            "value",
            "--",
            "--provider",
            "openai",
            "-c",
            "@prompt.md",
        ]
        .map(str::to_owned),
    );
    assert_eq!(
        a.unknown_flags.get("unknown-flag"),
        Some(&Some("value".to_owned()))
    );
    assert!(a.provider.is_none());
    assert!(!a.continue_session);
    assert_eq!(
        a.messages,
        vec![
            "--provider".to_owned(),
            "openai".to_owned(),
            "-c".to_owned()
        ] as Vec<String>
    );
    assert_eq!(a.file_args, vec!["prompt.md".to_owned()] as Vec<String>);
    assert_eq!(a.errors, vec![] as Vec<String>);
}

#[test]
fn stable_entrypoint_treats_server_as_a_message_so_version_wins_90() {
    // Upstream experimental-cli-entry.test.ts: stable entry does not
    // dispatch the experimental server/client commands.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["server", "--server-id", "invalid", "--version"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        out.stdout,
        format!("{}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn session_and_export_errors_match_the_reference_messages() {
    // Upstream session-file-invalid.test.ts and the --export CLI path.
    let dir = std::env::temp_dir().join(format!("typo-cli-args-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let invalid = dir.join("not-a-session.log");
    std::fs::write(&invalid, "{\"type\":\"event\",\"data\":\"not a session\"}\n").unwrap();
    let run = |args: &[String]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(args)
            .env("PI_CODING_AGENT_DIR", dir.join("agent"))
            .env("PI_OFFLINE", "1")
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    let invalid_arg = invalid.to_string_lossy().into_owned();

    let out = run(&["--session".into(), invalid_arg.clone(), "-p".into(), "hi".into()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        format!("Error: Session file is not a valid pi session: {invalid_arg}")
    );
    assert_eq!(
        std::fs::read_to_string(&invalid).unwrap(),
        "{\"type\":\"event\",\"data\":\"not a session\"}\n"
    );

    let out = run(&["--fork".into(), invalid_arg.clone(), "-p".into(), "hi".into()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        format!(
            "Error: Cannot fork: source session file is empty or invalid: {invalid_arg}"
        )
    );

    let out = run(&["--export".into(), invalid_arg.clone()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        format!("Error: Session file is not a valid pi session: {invalid_arg}")
    );

    let missing = dir.join("missing.jsonl").to_string_lossy().into_owned();
    let out = run(&["--export".into(), missing.clone()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        format!("Error: File not found: {missing}")
    );

    let out = run(&[
        "--session".into(),
        dir.to_string_lossy().into_owned(),
        "-p".into(),
        "hi".into(),
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "Error: EISDIR: illegal operation on a directory, read"
    );

    let out = run(&["--session".into(), "nonexistent-id".into(), "-p".into(), "hi".into()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "No session found matching 'nonexistent-id'"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rejects_invalid_session_options_before_startup() {
    for (args, message) in [
        (
            &["--mode", "rpc", "@missing.txt"][..],
            "Error: @file arguments are not supported in RPC mode\n",
        ),
        (
            &["--name", "\u{feff}", "--help"][..],
            "Error: --name requires a non-empty value\n",
        ),
        (
            &["--fork", "saved", "--no-session", "--help"][..],
            "Error: --fork cannot be combined with --no-session\n",
        ),
        (
            &["--session-id", "..", "--continue", "--help"][..],
            "Error: --session-id cannot be combined with --continue\n",
        ),
        (
            &["--session-id", "..", "--help"][..],
            "Error: Session id must be non-empty, contain only alphanumeric characters, '-', '_', and '.', and start and end with an alphanumeric character\n",
        ),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert_eq!(out.stderr, message.as_bytes());
    }
}

#[test]
fn describe_cli_schema_is_valid_json_and_matches_parser() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .arg("--describe")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(
        out.stderr.is_empty(),
        "--describe must not write to stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let doc = json::parse(&String::from_utf8(out.stdout).unwrap()).expect("valid JSON schema");
    assert_eq!(doc["name"], "typo");
    assert_eq!(doc["schemaVersion"], 1);
    assert_eq!(doc["modes"]["interactive"]["subagentsEnabledByDefault"], true);
    assert_eq!(doc["modes"]["rpc"]["subagentsEnabledByDefault"], false);
    assert_eq!(doc["modes"]["json"]["subagentsEnabledByDefault"], false);

    // Drift guard: every documented option in `--describe` must be recognized by `parse_args`
    // (never silently landing in `unknown_flags`).
    assert!(doc["options"].len() >= 40, "expected full flag catalog");
    for opt in doc["options"].members() {
        let long = opt["long"].as_str().expect("long flag");
        let mut argv = vec![long.to_owned()];
        if let Some(val) = opt["value"].as_str() {
            let sample = match long {
                "--mode" => "rpc",
                "--tui-mode" => "fullscreen",
                "--thinking" => "medium",
                "--service-tier" => "fast",
                "--max-subagent-depth" => "3",
                "--hot-reload-policy" => "auto",
                "--permission-mode" => "read-only",
                "--spend-limit" => "5",
                _ if val.starts_with('[') => "",
                _ => "sample",
            };
            if !sample.is_empty() {
                argv.push(sample.to_owned());
            }
        }
        let parsed = parse_args(argv);
        assert!(
            parsed.errors.is_empty(),
            "documented flag {long} failed parse_args: {:?}",
            parsed.errors
        );
        assert!(
            parsed.unknown_flags.is_empty(),
            "documented flag {long} landed in unknown_flags: {:?}",
            parsed.unknown_flags
        );
    }

    // All 4 native subagent/bus tool schemas must be exposed live.
    let tool_names: Vec<&str> = doc["subagentTools"]
        .members()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert_eq!(
        tool_names,
        vec!["subagent", "send_message", "list_peers", "wait_subagent"]
    );

    // RPC commands & events must include subagent/bus orchestration primitives.
    let rpc_cmds: Vec<&str> = doc["rpc"]["stdinCommands"]
        .members()
        .filter_map(|c| c["type"].as_str())
        .collect();
    for required in [
        "prompt",
        "abort",
        "abort_subagent",
        "list_subagents",
        "list_peers",
        "send_bus_message",
        "poll_bus_inbox",
    ] {
        assert!(rpc_cmds.contains(&required), "missing RPC command {required}");
    }

    // `--help` must advertise `--describe`, subagent defaults, and RPC commands.
    let help = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .arg("--help")
        .output()
        .unwrap();
    assert_eq!(help.status.code(), Some(0));
    let help_text = String::from_utf8(help.stdout).unwrap();
    for needle in [
        "--describe",
        "--subagents",
        "--max-subagent-depth",
        "--peer-bus",
        "--service-tier",
        "abort_subagent",
        "send_bus_message",
        "Exit codes:",
    ] {
        assert!(help_text.contains(needle), "--help missing {needle}");
    }
}

#[cfg(unix)]
#[test]
fn non_utf8_arguments_report_an_error_instead_of_panicking() {
    use std::os::unix::ffi::OsStrExt;
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .arg(std::ffi::OsStr::from_bytes(b"\xff"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("not valid UTF-8"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}

#[test]
fn list_models_exits_cleanly_when_the_stdout_pipe_closes_early() {
    use std::io::Read;
    let dir = std::env::temp_dir().join(format!("typo-list-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--offline", "--list-models"])
        .env_clear()
        .env("HOME", &dir)
        .env("PI_CODING_AGENT_DIR", &dir)
        .current_dir(&dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut first = [0_u8; 64];
    let _ = stdout.read(&mut first);
    drop(stdout);
    let status = child.wait().unwrap();
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert_eq!(status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_values_on_builtin_value_flags_report_named_errors() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .arg("--provider")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(out.stderr, b"Error: Option --provider requires a value\n");

    for flag in [
        "--api-key",
        "--append-system-prompt",
        "--exclude-tools",
        "-xt",
        "--export",
        "--extension",
        "-e",
        "--fork",
        "--model",
        "--models",
        "--prompt-template",
        "--provider",
        "--redeem",
        "--ref",
        "--session",
        "--session-dir",
        "--session-id",
        "--skill",
        "--src",
        "--system-prompt",
        "--theme",
        "--thinking",
        "--tools",
        "-t",
    ] {
        let a = parse_args([flag.to_owned()]);
        assert_eq!(
            a.errors,
            vec![format!("Option {flag} requires a value")],
            "{flag}"
        );
        assert!(a.unknown_flags.is_empty(), "{flag}");
    }
}

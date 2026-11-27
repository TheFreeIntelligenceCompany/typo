# CLI argument cases: remaining 55 literal assertions

Case-level review of the 55 literal `test(...)` cases in the pinned
`packages/coding-agent/test/args.test.ts` that were still marked `RUST` in
`docs/upstream-case-reconciliation.md`. The source in
`tests/reference/args.test.ts` is byte-identical to the pinned file.

Scope: lines 169-512, from `reports a missing --mode value` through
`parses multiple flags together`. The parameterized `--mode` and
`--tui-mode` `test.each` cases are outside this literal set and were already
covered by Rust tests 26-28 and 66-67.

No parser behavior change was required. Every upstream assertion has an
equivalent Rust assertion. Four Rust tests were strengthened where the pinned
case asserted fewer fields, and one differential regression was added for the
only representation difference found (empty `--provider`/`--model` values).

## Verification run

- Pinned source: `/tmp/pi-v100-tag-current`.
- Official test checkout: `/tmp/pi-v100-upstream-tests.5aFxGZ`.
- `TMPDIR=/tmp ./node_modules/.bin/vitest --run packages/coding-agent/test/args.test.ts`
  passed 87 of 87 tests (80 literal plus 7 generated cases).
- `CARGO_TARGET_DIR=/Users/dennison/develop/pi-morph-queue-AUo9Ig/target cargo test --test arguments`
  passed 95 of 95 tests.
- Direct parser differential: TypeScript `parseArgs` was imported with Node
  24.21.0 and compared field-by-field with Rust `parse_args` over 467 curated
  argument vectors (all 55 inputs plus a per-flag edge matrix) and 17,371
  deterministic random vectors (seed 12012). The only difference was empty
  `--provider`/`--model` values.
- Public CLI differential:
  `python3 tests/reference/cli-argument-parity.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port`
  reported 0 differences across 51 scenarios.

## Title-to-assertion mapping

`Result` is `match` when the assertion set in the Rust test is equivalent to
the upstream case. `match+` means the pinned assertion is present and an
additional field that follows from the same upstream behavior is now also
pinned.

| Upstream | Title | Input | Upstream assertion | Rust assertion | Result |
|---|---|---|---|---|---|
| L169 | reports a missing --mode value | `--mode` | `mode` undefined; no unknown flags; one error `--mode requires text, json, or rpc` | `tests/arguments.rs::reports_a_missing_mode_value_31` | match |
| L176 | does not consume another option as a --mode value | `--mode --version` | `mode` undefined; `version` true; no unknown flags; same missing-value error | `tests/arguments.rs::does_not_consume_another_option_as_a_mode_value_32` | match |
| L184 | reports an invalid --mode value after a valid one | `--mode json --mode yaml` | one error `Invalid mode "yaml". ...` | `tests/arguments.rs::reports_an_invalid_mode_value_after_a_valid_one_33` | match+ (`mode` remains `json`) |
| L193 | parses --name flag with value | `--name my-session` | `name == "my-session"` | `tests/arguments.rs::parses_name_flag_with_value_34` | match |
| L198 | parses -n shorthand | `-n quick-session` | `name == "quick-session"` | `tests/arguments.rs::parses_n_shorthand_35` | match |
| L203 | preserves empty values for main validation | `--name ""` | `name == ""` | `tests/arguments.rs::preserves_empty_values_for_main_validation_36` | match |
| L208 | normalizes display names and rejects whitespace-only values | `normalizeSessionName("  named session  ")`; `"   "` | trimmed name; whitespace-only rejected | `tests/arguments.rs::normalizes_display_names_and_rejects_whitespace_only_values_37` | match (also pins BOM and NEL behavior) |
| L213 | reports missing value | `--name` | one error `--name requires a value` | `tests/arguments.rs::reports_missing_value_38` | match+ (`name` remains unset) |
| L218 | works alongside other flags | `--name named-run --print --model gpt-4o hello` | name, print, model, and one message | `tests/arguments.rs::works_alongside_other_flags_39` | match |
| L228 | parses --no-session flag | `--no-session` | `noSession == true` | `tests/arguments.rs::parses_no_session_flag_40` | match |
| L233 | preserves custom session IDs for non-persisting commands | `--session-id ephemeral-id` with `--help`, `--list-models`, and `--no-session` | session ID preserved; help/list-models/no-session set | `tests/arguments.rs::preserves_custom_session_ids_for_non_persisting_commands_41` | match |
| L250 | parses single --extension | `--extension ./my-extension.ts` | `extensions == ["./my-extension.ts"]` | `tests/arguments.rs::parses_single_extension_42` | match |
| L255 | parses -e shorthand | `-e ./my-extension.ts` | same extension list | `tests/arguments.rs::parses_e_shorthand_43` | match |
| L260 | parses multiple --extension flags | `--extension ./ext1.ts -e ./ext2.ts` | both extensions in order | `tests/arguments.rs::parses_multiple_extension_flags_44` | match |
| L267 | parses --no-extensions flag | `--no-extensions` | `noExtensions == true` | `tests/arguments.rs::parses_no_extensions_flag_45` | match |
| L272 | parses --no-extensions with explicit -e flags | `--no-extensions -e foo.ts -e bar.ts` | `noExtensions` true and both extensions retained | `tests/arguments.rs::parses_no_extensions_with_explicit_e_flags_46` | match |
| L280 | parses single --skill | `--skill ./skill-dir` | `skills == ["./skill-dir"]` | `tests/arguments.rs::parses_single_skill_47` | match |
| L285 | parses multiple --skill flags | `--skill ./skill-a --skill ./skill-b` | both skills in order | `tests/arguments.rs::parses_multiple_skill_flags_48` | match |
| L292 | parses single --prompt-template | `--prompt-template ./prompts` | `promptTemplates == ["./prompts"]` | `tests/arguments.rs::parses_single_prompt_template_49` | match |
| L297 | parses multiple --prompt-template flags | `--prompt-template ./one --prompt-template ./two` | both templates in order | `tests/arguments.rs::parses_multiple_prompt_template_flags_50` | match |
| L304 | parses single --theme | `--theme ./theme.json` | `themes == ["./theme.json"]` | `tests/arguments.rs::parses_single_theme_51` | match |
| L309 | parses multiple --theme flags | `--theme ./dark.json --theme ./light.json` | both themes in order | `tests/arguments.rs::parses_multiple_theme_flags_52` | match |
| L316 | parses --use-theme | `--use-theme light` | `useTheme == "light"` | `tests/arguments.rs::parses_use_theme_53` | match |
| L321 | reports when the theme name value is missing | `--use-theme --print` | `useTheme` undefined; `print` true; one error `--use-theme requires a theme name` | `tests/arguments.rs::reports_when_the_theme_name_value_is_missing_54` | match |
| L330 | parses --no-skills flag | `--no-skills` | `noSkills == true` | `tests/arguments.rs::parses_no_skills_flag_55` | match |
| L337 | parses --no-prompt-templates flag | `--no-prompt-templates` | `noPromptTemplates == true` | `tests/arguments.rs::parses_no_prompt_templates_flag_56` | match |
| L344 | parses --no-themes flag | `--no-themes` | `noThemes == true` | `tests/arguments.rs::parses_no_themes_flag_57` | match |
| L351 | parses --no-context-files flag | `--no-context-files` | `noContextFiles == true` | `tests/arguments.rs::parses_no_context_files_flag_58` | match |
| L356 | parses -nc shorthand | `-nc` | `noContextFiles == true` | `tests/arguments.rs::parses_nc_shorthand_59` | match |
| L363 | parses --approve | `--approve` | `projectTrustOverride == true` | `tests/arguments.rs::parses_approve_60` | match |
| L368 | parses -a shorthand | `-a` | `projectTrustOverride == true` | `tests/arguments.rs::parses_a_shorthand_61` | match |
| L373 | parses --no-approve | `--no-approve` | `projectTrustOverride == false` | `tests/arguments.rs::parses_no_approve_62` | match |
| L378 | parses -na shorthand | `-na` | `projectTrustOverride == false` | `tests/arguments.rs::parses_na_shorthand_63` | match |
| L385 | parses --verbose flag | `--verbose` | `verbose == true` | `tests/arguments.rs::parses_verbose_flag_64` | match |
| L392 | parses --offline flag | `--offline` | `offline == true` | `tests/arguments.rs::parses_offline_flag_65` | match |
| L404 | rejects invalid modes | `--tui-mode other` | one error `Invalid TUI mode "other". ...` | `tests/arguments.rs::rejects_invalid_modes_68` | match+ (`tuiMode` remains unset) |
| L411 | requires a mode | `--tui-mode` | one error `--tui-mode requires regular or fullscreen` | `tests/arguments.rs::requires_a_mode_69` | match+ (`tuiMode` remains unset) |
| L416 | does not recognize the old --ui-mode flag | `--ui-mode fullscreen` | `tuiMode` undefined; unknown flag `ui-mode == "fullscreen"` | `tests/arguments.rs::does_not_recognize_the_old_ui_mode_flag_70` | match |
| L424 | parses --no-tools flag | `--no-tools` | `noTools == true` | `tests/arguments.rs::parses_no_tools_flag_71` | match |
| L429 | parses -nt shorthand | `-nt` | `noTools == true` | `tests/arguments.rs::parses_nt_shorthand_72` | match |
| L434 | parses --no-builtin-tools flag | `--no-builtin-tools` | `noBuiltinTools == true` | `tests/arguments.rs::parses_no_builtin_tools_flag_73` | match |
| L439 | parses -nbt shorthand | `-nbt` | `noBuiltinTools == true` | `tests/arguments.rs::parses_nbt_shorthand_74` | match |
| L444 | parses --tools flag | `--tools read,bash` | `tools == ["read", "bash"]` | `tests/arguments.rs::parses_tools_flag_75` | match |
| L449 | parses -t shorthand | `-t read,bash` | same tool allowlist | `tests/arguments.rs::parses_t_shorthand_76` | match |
| L454 | parses --exclude-tools flag | `--exclude-tools read,bash` | `excludeTools == ["read", "bash"]` | `tests/arguments.rs::parses_exclude_tools_flag_77` | match |
| L459 | parses -xt shorthand | `-xt read,bash` | same exclusion list | `tests/arguments.rs::parses_xt_shorthand_78` | match |
| L464 | parses --no-tools with explicit --tools flags | `--no-tools --tools read,bash` | `noTools` true and tools retained | `tests/arguments.rs::parses_no_tools_with_explicit_tools_flags_79` | match |
| L470 | parses --no-builtin-tools with explicit --tools flags | `--no-builtin-tools --tools read,bash` | `noBuiltinTools` true and tools retained | `tests/arguments.rs::parses_no_builtin_tools_with_explicit_tools_flags_80` | match |
| L478 | parses plain text messages | `hello world` | `messages == ["hello", "world"]` | `tests/arguments.rs::parses_plain_text_messages_81` | match |
| L483 | parses @file arguments | `@README.md @src/main.ts` | `fileArgs == ["README.md", "src/main.ts"]` | `tests/arguments.rs::parses_file_arguments_82` | match |
| L488 | parses mixed messages and file args | `@file.txt "explain this" @image.png` | file args and messages separated in order | `tests/arguments.rs::parses_mixed_messages_and_file_args_83` | match |
| L494 | captures unknown long flags with string values | `--unknown-flag message` | no messages; unknown flag value `"message"` | `tests/arguments.rs::captures_unknown_long_flags_with_string_values_84` | match |
| L500 | captures unknown boolean long flags | `--unknown-flag` | unknown flag value `true` | `tests/arguments.rs::captures_unknown_boolean_long_flags_85` | match (Rust `None` is the boolean representation) |
| L505 | captures unknown long flags with equals syntax | `--unknown-flag=value` | unknown flag value `"value"` | `tests/arguments.rs::captures_unknown_long_flags_with_equals_syntax_86` | match |
| L512 | parses multiple flags together | provider/model/print/thinking/@file/message | all six fields preserved | `tests/arguments.rs::parses_multiple_flags_together_87` | match |

## Strengthened and added assertions

- `reports_an_invalid_mode_value_after_a_valid_one_33` now asserts the earlier
  valid `--mode json` value remains in `Args::mode` after the later invalid
  value. The upstream parser leaves it intact; the test previously checked only
  the diagnostic.
- `reports_missing_value_38` now asserts `name` remains unset.
- `rejects_invalid_modes_68` and `requires_a_mode_69` now assert `tui_mode`
  remains unset.
- New
  `empty_provider_and_model_values_are_treated_as_absent_for_truthiness_parity`
  pins the only differential representation choice found.

## Representation differences that are not CLI behavior gaps

The reference parser keeps `""` for `--provider ""` and `--model ""`. Rust
stores `None`. Every reference use site gates on JS truthiness
(`parsed.provider`, `parsed.model`), so an empty string behaves as absent; Rust
`Option` checks are the equivalent state. A public CLI comparison, including
`--provider "" --model <value>` and `--provider <value> --model ""`, showed no
observable difference. Changing Rust to keep `Some("")` would make its
downstream `is_none()` routing diverge from the reference, so the current
normalization is intentional and is now covered by the new regression test.

Other representational differences are internal and do not change parser
semantics:

- Unknown boolean flags are `true` in the reference map and `None` in the Rust
  `BTreeMap`; the extension-flag bridge treats both as a present boolean.
- `--list-models` without a pattern is `true` in TypeScript and
  `Some(None)` in Rust.
- Rust carries `flag_order`, `tool_allowlist`, and `relative_session_dir`
  metadata that the reference `Args` shape does not contain.

The [upstream case ledger](upstream-case-reconciliation.md) includes these 55 cases and the 25 previously reviewed literal cases.

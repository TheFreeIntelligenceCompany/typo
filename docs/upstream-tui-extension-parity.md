# Upstream TUI/editor + extension parity — Pi 1.0.0

Focused lane for `packages/tui` plus the coding-agent TUI/editor, extension
hook, and rendering surface. It complements the full index in
[upstream-compatibility-inventory.md](upstream-compatibility-inventory.md)
(item 6 in [HANDOFF.md](../HANDOFF.md)) and does not edit that file, so
parallel inventory lanes do not collide. Rows here either name a concrete
Rust test, a true PTY comparison, or say plainly that there is none.

Upstream credit: Pi is by Mario Zechner and the Pi contributors; this is an
independent Rust CLI owned by dennisonbertram (see [README.md](../README.md)).

## Pin and scope

| Item | Value |
| --- | --- |
| Target | Pi **1.0.0**, pinned tree `/tmp/pi-v100-tag-current` |
| Official binary | `/tmp/pi-v100-darwin-reference/pi/pi` (`--version` → `1.0.0`, re-verified) |
| Base commit | `d7255f7803da8ff4879358257d65eb878f119469` |
| In scope | `packages/tui/test` (42 `*.test.ts`); coding-agent interactive/editor, extension, and rendering suites listed below |
| Out of scope | Provider wire shapes, MCP transport, sessions/compaction internals (other lanes; only their TUI/hook surface is mapped here) |

## Evidence classes (read every status through these)

| Class | Meaning |
| --- | --- |
| `PTY` | True pseudoterminal run of a real executable (`tests/terminal.rs` fixtures, or a `tests/reference/` differential). Strongest TUI evidence. |
| `PTY-NEW` | The differential in this lane ([tui-editor-parity.py](../tests/reference/tui-editor-parity.py)); executed on macOS for the C11 editor pass (editing batteries, history, terminal state, and cell-level render parity). |
| `PTY-EXT` | The extension-rendering differential ([extension-render-parity.py](../tests/reference/extension-render-parity.py)); executed here against Pi 1.0.0 and the Rust binary in regular, fullscreen, replay, resize, truecolor, and indexed-color runs. |
| `UNIT` | Rust unit test on the same pure logic (editor, layout, fuzzy, width). No terminal involved. |
| `RPC/JSON` | Extension hook exercised over RPC/JSON events, no TUI rendering claimed. |
| `NATIVE` | Platform-specific native evidence (`.node` helper, clipboard, console). Never generalize it to other platforms. |
| `TS-UNIT` | Upstream tests the TS class directly (e.g. `new Editor(...)`). Observable Rust equivalent must come from `PTY`/`UNIT`; the TS run itself proves nothing about Rust. |
| `TS-ONLY` | No observable CLI surface exists (harness, demo, bench, type-only). Justified per row. |
| `GAP` | Observable behavior with no named Rust/PTY evidence. Not parity. |

Status words: `COVERED` = named evidence exists (run it; this lane did not
cold-build Rust). `PARTIAL` = topic-level evidence only, no 1:1 case map.
`GAP` = nothing named. A `COVERED` row is a pointer, not a fresh pass.

## Verified in this pass (exact commands)

| # | Command | Result |
| --- | --- | --- |
| V1 | `/tmp/pi-v100-darwin-reference/pi/pi --version` and `--help` | `1.0.0`; flags `--tui-mode`, `--offline`, `-e` confirmed as the differential uses them |
| V2 | `node --test …/packages/tui/test/fuzzy.test.ts` (pinned tree) | **14 passed** (`fuzzyMatch` + `fuzzyFilter`) |
| V3 | `node --test …/packages/tui/test/wrap-ansi.test.ts` (same tree) | **Failed to load**: `Cannot find package 'get-east-asian-width'` — this tree has no `node_modules`; env gap, not a product failure |
| V4 | `python3 -m py_compile tests/reference/tui-editor-parity.py` + case-battery decode | Syntax OK; all 10 key batteries decode to the expected upstream texts |
| V5 | `python3 -c "import pty; pty.openpty()"` in this sandbox | `OSError: out of pty devices` — no PTY run (Pi, Rust, or upstream virtual-terminal PTY) was executed in this pass |
| V6 | Rust test-name audit (`grep` over `tests/terminal.rs`, `src/editor.rs`, `src/fuzzy.rs`, `src/editor_layout.rs`, `src/display_rows.rs`) | Every Rust test named below exists at the cited file; none was re-run (no cold build per lane instructions) |
| V7 | C11 editor pass: `cargo test --locked --test terminal -- --test-threads=1`, `cargo test --locked --bin pi-port editor`, then the differential below | 46 terminal tests and 9 editor unit tests passed; the differential printed `ALL TUI EDITOR PARITY CASES MATCH` |

## Observed mismatches and limits

| # | Observation | Class |
| --- | --- | --- |
| M1 | The initial inventory sandbox denied PTY allocation and loopback binds. The C11 pass later ran the editor PTY suite and differential on macOS (V7); other `PTY` rows still rest on the committed fixtures plus HANDOFF's prior passes and need a reconciler re-run. | Env |
| M2 | The pinned source tree alone cannot run most upstream TUI suites (missing `node_modules`, V3). Upstream oracle runs need the built test tree (`/tmp/pi-v100-upstream-tests.5aFxGZ`, per the inventory) — a prerequisite gap, not a Pi failure. | Env |
| M3 | On macOS, the reconciler ran the new PTY differential against official Pi and the integrated executable. Both modes matched on all ten editing sequences, history recall, and Ctrl+D exit. Pressing Up recalled the last submission with the cursor at its start. | Verified |
| M4 | Rust `--version` prints the crate version (`0.1.0` lineage), not `1.0.0` (already recorded in the inventory). Unchanged here; observable difference to keep visible. | Known diff |
| M5 | HANDOFF's known-failing `preprompt-compaction-followup.py` touches extension `before_agent_start` prompt ordering. It is a compaction/RPC lane item, listed under Remaining gaps so the hook surface here does not silently claim it. | Known fail |
| M6 | A later run in this branch did allocate real PTYs and executed the extension-rendering differential (new section below) against official Pi and the Rust binary. M1/M3 still describe the first-pass editor differential, which remains for the reconciler. | Verified |

## `packages/tui/test` — editor core

Upstream editor suites are `TS-UNIT` (they drive the TS `Editor` class).
The Rust claim must come from the PTY battery plus unit tests below.

| Upstream file (cases) | Evidence | Rust / PTY pointer | Status |
| --- | --- | --- | --- |
| `editor.test.ts` (192) | `TS-UNIT` → public `Editor` import at the extension boundary + `PTY`+`UNIT` | [terminal.rs::terminal_modes_editing_and_exit_output](../tests/terminal.rs) via [editor.py](../tests/fixtures/editor.py) (~40 provider-visible cases); `PTY-NEW` 10-case battery; [terminal.rs::extension_public_editor_component_drives_the_native_tui](../tests/terminal.rs) via [extension_public_editor.py](../tests/fixtures/extension_public_editor.py); [editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace](../src/editor.rs), `vertical_navigation_preserves_column_through_wrapped_paste_markers`, `valid_paste_markers_are_atomic_in_both_directions`, `paste_size_uses_utf16_and_counts_trailing_lines` | PARTIAL — public `Editor` has a 192/192 case-for-case receipt (`S7540b12cfe.json`); native Rust names for kill-ring, undo, sticky-column, and character-jump sub-suites remain incomplete |
| `word-navigation.test.ts` (19) | `TS-UNIT` → `UNIT` | [editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace](../src/editor.rs) (includes fullwidth-punctuation stops) | COVERED (unit level) |
| `editor-history-keybindings.test.ts` (1) | `TS-UNIT` → `PTY` | [terminal.rs::extension_custom_editor_factory_preserves_draft_and_native_keybindings](../tests/terminal.rs) | COVERED (PTY fixture exists; not re-run, M1) |
| `autocomplete.test.ts` (41), `autocomplete-skill-slash.test.ts` (7) | `TS-UNIT` → `PTY` | [terminal.rs::completes_discovered_slash_commands_without_losing_the_draft](../tests/terminal.rs), `native_path_attachments_and_command_arguments_complete_without_extensions`; [editor_completion.rs](../src/editor_completion.rs) | PARTIAL — CJK-trigger, debounce-abort, and async slash-argument cases have no named Rust case |
| `fuzzy.test.ts` (14) | `TS-UNIT` → `UNIT` | [fuzzy.rs::upstream_matching_and_ranking_cases](../src/fuzzy.rs), `scores_positions_and_consecutive_matches_in_utf16_units`; upstream side re-run in V2 (14 passed) | COVERED (unit level, both sides named) |
| `input.test.ts` (36), `stdin-buffer.test.ts` (69) | `TS-UNIT` → `PTY` | [terminal.rs::extension_custom_components_render_and_process_terminal_input](../tests/terminal.rs), `extension_terminal_listeners_chain_consume_and_unsubscribe` | PARTIAL — bracketed-paste chunking and CSI-u split-sequence cases are not individually named |
| `keys.test.ts` (60), `keybindings.test.ts` (7) | `TS-UNIT` → `PTY` | [keybinding_config.rs::migration_keeps_explicit_names_and_orders_custom_bindings_last](../src/keybinding_config.rs); key batteries inside [editor.py](../tests/fixtures/editor.py) (Kitty CSI-u, modifyOtherKeys) | PARTIAL — non-Latin alternate-key and `parseKey` tables have no Rust unit map |

**Public editor boundary (this branch).** `new Editor()` from
`@earendil-works/pi-tui` is now the real Pi 1.0.0 component in the extension
host: [vendor/pi-tui/editor.mjs](../vendor/pi-tui/editor.mjs) concatenates
`components/editor.ts`, `autocomplete.ts`, and `components/select-list.ts`
with types stripped, and reuses `vendor/pi-tui/text.mjs`,
`vendor/pi-tui/keys.mjs` and the host keybinding table.
[tui-editor-sdk.py](../tests/reference/tui-editor-sdk.py) replays all 192
literal upstream cases on both extension hosts. Tests that directly import the
private wrapping helper use the pinned module on Pi and a test-only export
of the bundled helper on Rust. Five supplemental probes also run. (See
[S7540b12cfe.json](../tests/reference/upstream-suites/S7540b12cfe.json)).
[tests/fixtures/extension_public_editor.py](../tests/fixtures/extension_public_editor.py)
drives the real Rust CLI with a subclass of the public `Editor`, proving the
Rust loop feeds keystrokes to the JavaScript component and renders its lines.
This is additive: [S7c1a0a9c6f.json](../tests/reference/upstream-suites/S7c1a0a9c6f.json)
still records the native editor replay, and `CustomEditor` still delegates
ordinary editing keys to the native editor.

## `packages/tui/test` — layout, width, rendering

| Upstream file (cases) | Evidence | Rust / PTY pointer | Status |
| --- | --- | --- | --- |
| `wrap-ansi.test.ts` (19), `visible-width.test.ts` (4), `truncate-to-width.test.ts` (16), `truncated-text.test.ts` (9), `tab-width.test.ts` (4) | `TS-UNIT` → `UNIT` | [display_rows.rs::plugin_colors_wrap_at_visible_columns_and_resume_on_scrolled_rows](../src/display_rows.rs), `each_wrapped_link_row_has_a_complete_hyperlink`, `bel_hyperlink_reopens_and_closes_with_bel_on_each_row`, `osc_and_apc_sequences_do_not_count_toward_row_width`, `raw_tab_counts_three_cells_when_wrapping`; [width.rs::pi_visible_width_cases](../src/width.rs) (Pi oracle values incl. tab=3, Indic/Myanmar spacing); [editor_layout.rs::wraps_at_word_boundaries_and_counts_display_cells](../src/editor_layout.rs) | PARTIAL — ANSI-order slice regression still has no Rust slice helper to name |
| `layout.test.ts` (17) | `TS-UNIT` → `UNIT` | [editor_layout.rs::vertical_column_tracks_clamping_across_resizes](../src/editor_layout.rs), `moves_through_every_wrapped_row_and_clamps_across_empty_rows`, `extension_footer_truncates_one_line_at_grapheme_boundaries` | PARTIAL |
| `markdown.test.ts` (85), `latex.test.ts` (20) | `TS-UNIT` → `PTY` | [terminal.rs::saved_assistant_markdown_renders_with_the_tui_theme_and_terminal_link_capabilities](../tests/terminal.rs) | PARTIAL — LaTeX rendering has no named Rust case; markdown is screen-level, not block-for-block |
| `tui-render.test.ts` (28), `tui-alt-screen.test.ts` (64), `tui-shrink.test.ts` (1) | `TS-UNIT` (virtual terminal) → `PTY` | [terminal.rs::fullscreen_scrolls_the_session_transcript_and_preserves_the_draft](../tests/terminal.rs), `terminal_modes_editing_and_exit_output` (alt-screen enter/leave + resize assertions in [editor.py](../tests/fixtures/editor.py)) | PARTIAL — render-churn and shrink-to-fit diffs are TS-harness only today |
| `regression-overlay-cjk-boundary.test.ts` (4), `regression-regional-indicator-width.test.ts` (5), `regression-slice-by-column-ansi-order.test.ts` (2), `bug-regression-isimageline-startswith-bug.test.ts` (11) | `TS-UNIT` → `UNIT`/— | [display_rows.rs::isolated_regional_indicator_wraps_as_two_cells](../src/display_rows.rs) + [width.rs::pi_visible_width_cases](../src/width.rs) cover the regional-indicator cases; CJK-boundary overlay compositing and slice-order have no Rust slice/composite helper to name; `isImageLine` asserts a TS image-protocol helper with no Rust equivalent surface | PARTIAL (regional) / GAP (CJK composite, slice order, isImageLine) |
| `colors.test.ts` (4), `terminal-colors.test.ts` (6) | `TS-UNIT` → `PTY` | Theme/PTY coverage via `saved_assistant_markdown…` and `extension_theme_catalog_named_selection_and_runtime_instance` | PARTIAL |
| `terminal-image.test.ts` (73) | `TS-UNIT` → `PTY` | Image cases ride the transcript PTY fixtures; no image-protocol-named Rust test | PARTIAL — Kitty/iTerm cell-size cases unnamed |
| `terminal.test.ts` (22) | `TS-UNIT`+`NATIVE` → `PTY` | [terminal.rs::terminal_modes_editing_and_exit_output](../tests/terminal.rs) incl. termios restore assertion in [editor.py](../tests/fixtures/editor.py) | PARTIAL; SIGWINCH/EACCES case is platform-specific (below) |

## `packages/tui/test` — overlays, lists, mouse

| Upstream file (cases) | Evidence | Rust / PTY pointer | Status |
| --- | --- | --- | --- |
| `overlay-non-capturing.test.ts` (44), `overlay-options.test.ts` (26), `overlay-short-content.test.ts` (1), `tui-overlay-style-leak.test.ts` (2), `tui-cell-size-input.test.ts` (2) | `TS-UNIT` → `PTY` | Dialog/overlay behavior rides [terminal.rs::extension_dialogs_accept_keys_timeout_and_abort](../tests/terminal.rs) and the picker flows in [editor.py](../tests/fixtures/editor.py) | PARTIAL — non-capturing focus and style-leak cases have no named Rust case; GAP for those two sub-behaviors |
| `select-list.test.ts` (5), `settings-list.test.ts` (2) | `TS-UNIT` → `PTY` | Picker PTY flows ([terminal.rs::scoped_models_edits_persistence_and_cycling](../tests/terminal.rs), model/thinking pickers in [editor.py](../tests/fixtures/editor.py)) | PARTIAL |
| `mouse-components.test.ts` (9), `wheel-scroll.test.ts` (6) | `TS-UNIT` → `PTY` | [terminal.rs::extension_widgets_follow_the_editor_and_dispose_replaced_components](../tests/terminal.rs), `fullscreen_scrolls_the_session_transcript_and_preserves_the_draft` | All six pinned wheel-scroll cases run against the production accelerator, covering fixed lines, velocity, direction changes, pauses, bursts and fractional carry. Mouse-component coverage is partial. [Wheel suite](../tests/reference/upstream-suites/Seae092c96a.json) |
| `select-list`/`settings-list` rendering at narrow widths | `TS-UNIT` → `UNIT` | [editor_layout.rs](../src/editor_layout.rs) width tests above | PARTIAL (shared with layout rows) |

## Platform-specific native evidence (never generalize)

These files assert behavior of Pi's bundled native helper
(`packages/tui/native/{darwin,linux,win32}`) or OS console behavior. A pass
on one OS/arch proves nothing elsewhere; the Rust port has its own native
paths ([terminal.rs](../src/terminal.rs), [windows_console.rs](../src/windows_console.rs),
[clipboard.rs](../src/clipboard.rs)).

| Upstream file (cases) | Native surface | Rust pointer | Status |
| --- | --- | --- | --- |
| `native-platform.test.ts` (4) | Linux ARM64 `.node` ELF page size; Windows clipboard round-trip (opt-in `PI_TEST_NATIVE_CLIPBOARD=1`); darwin/win32 helper identity; Linux X11 lazy load vs Wayland | None named — Rust clipboard falls back to platform helpers exercised only inside PTY fixtures | GAP for the ELF/helper-identity assertions (they test Pi's prebuild artifact, arguably `TS-ONLY` for the port); clipboard behavior PARTIAL via PTY |
| `native-clipboard-linux.test.ts` (10) | Linux X11/Wayland clipboard worker | No Linux-native Rust run in this lane | GAP (needs a Linux host; do not substitute the macOS PTY clipboard fixture) |
| `native-module-path.test.ts` (2) | Candidate paths for the `.node` helper | [terminal.rs::native_path_attachments_and_command_arguments_complete_without_extensions](../tests/terminal.rs) is filename-similar only — it does **not** test module paths | GAP; inventory's COVERED mark for this row is not repeated here |
| `regression-sigwinch-kill-eacces.test.ts` (3) | `SIGWINCH` handler surviving `kill(2)` EACCES | PTY resize is covered in [editor.py](../tests/fixtures/editor.py); the EACCES signal case is unnamed | PARTIAL (resize) / GAP (EACCES) |
| Coding-agent `bash-close-hang-windows.test.ts`, `powershell-tool.test.ts` | Windows console/process behavior | HANDOFF: Windows checked under Wine for individual behaviors; native Windows still outstanding | GAP (native Windows) |

## TypeScript-only (justified, no Rust execution exists)

| File | Why TS-only |
| --- | --- |
| `virtual-terminal.ts`, `test-themes.ts` | Upstream test harness/fixtures, not suites |
| `key-tester.ts`, `chat-simple.ts`, `image-test.ts` | Manual interactive demos |
| `alt-screen-large-transcript-bench.ts`, `render-churn-bench.ts`, `viewport-overwrite-repro.ts` | Benchmarks/manual repros; Rust performance evidence lives in `benchmarks/cli.py`, not here |
| `fixtures/clipboard-*.c/cjs` | C fixtures for Pi's native clipboard worker tests; the port has no equivalent worker to feed them to |
| Editor/`Editor`-class internals asserted only via `editor.getText()` with no submitted-prompt equivalent (e.g. intermediate cursor getters mid-sequence) | The TS object API itself; only the final submitted text, history, and exit are observable across both executables (`PTY-NEW` covers those) |

## Coding-agent interactive / editor suites

| Upstream file (cases) | Evidence | Rust / PTY pointer | Status |
| --- | --- | --- | --- |
| `interactive-tui.test.ts` (9) | `TS-UNIT` → `PTY` | [terminal.rs::interactive_conversation_on_a_pseudoterminal](../tests/terminal.rs) | PARTIAL |
| `interactive-mode-status.test.ts` (36) | `TS-UNIT` → `PTY` | Topic-level PTY only; inventory marks UNRESOLVED and this lane found no status-specific Rust name | GAP (explicit; high value — 36 cases) |
| `interactive-mode-tree-navigation.test.ts` (3), `tree-selector.test.ts` (18) | `TS-UNIT` → `PTY` | [terminal.rs::navigates_session_tree_without_forking](../tests/terminal.rs) | PARTIAL — selector search/filter cases unnamed |
| `thinking-selector.test.ts` (2) | `TS-UNIT` → `PTY` | Thinking picker flows inside [editor.py](../tests/fixtures/editor.py) (fullscreen case) | PARTIAL |
| `chat-viewport.test.ts` (1), `status-indicator.test.ts` (6) | `TS-UNIT` → `PTY` | [terminal.rs::fullscreen_scrolls_the_session_transcript_and_preserves_the_draft](../tests/terminal.rs), `working_indicator_updates_in_both_modes_and_yields_to_streams_and_dialogs` | PARTIAL |
| `footer-width.test.ts` (11), `footer-data-provider.test.ts` | `TS-UNIT` → `UNIT`+`PTY` | [editor_layout.rs::extension_footer_truncates_one_line_at_grapheme_boundaries](../src/editor_layout.rs); footer replacement in [widgets.py](../tests/fixtures/widgets.py) | PARTIAL |
| `custom-editor-history-keybindings.test.ts` (1) | `TS-UNIT` → `PTY` | [terminal.rs::extension_custom_editor_factory_preserves_draft_and_native_keybindings](../tests/terminal.rs) via [extension_custom_editor.py](../tests/fixtures/extension_custom_editor.py) (both modes, factory identity, plain-component submit/close) | COVERED (fixture exists; M1) |
| `collapsible-message-components.test.ts` (3) | `TS-UNIT` → `PTY` | [terminal.rs::renders_streaming_and_saved_tool_and_assistant_messages](../tests/terminal.rs) | PARTIAL |
| `edit-tool-no-full-redraw.test.ts` (3) | `TS-UNIT` → — | No redraw-count Rust evidence named | GAP |

## Extension hooks and rendering

Hook logic without rendering is mostly `RPC/JSON`; anything an extension
paints (tool renderers, editors, headers, widgets, dialogs) is `PTY`-only.

| Upstream file (cases) | Evidence | Rust pointer | Status |
| --- | --- | --- | --- |
| `extensions-runner.test.ts` (59) | `TS-UNIT` → `RPC/JSON` | [events.rs::extension_hooks_control_direct_and_nested_tools_and_terminate_a_turn](../tests/events.rs), `before_agent_start_chains_prompt_overrides_and_injects_custom_messages`, `lifecycle_hooks_replace_messages_before_tools_history_and_public_events`, `input_hook_transforms_before_template_expansion_and_preserves_extension_images`; [resources.rs](../tests/resources.rs) extension hook family | PARTIAL — runner describe-blocks (shortcut conflicts, boundary/`tool_result` chaining, provider registration) have no 1:1 Rust map |
| `extensions-discovery.test.ts` (31), `extensions-input-event.test.ts` (9) | `TS-UNIT` → `RPC/JSON`+`PTY` | [resources.rs](../tests/resources.rs) discovery cases; `input` hook also exercised at the PTY by `PTY-NEW`'s capture extension | PARTIAL |
| `tool-execution-component.test.ts` (25), `tool-renderer-examples.test.ts` (1) | `TS-UNIT` → `PTY` | [terminal.rs::extension_tool_renderers_update_live_and_replay_at_both_detail_levels](../tests/terminal.rs) (`renderCall`/`renderResult` in [transcript.py](../tests/fixtures/transcript.py)), `concurrent_extension_tools_render_updates_in_fullscreen` ([parallel_render.py](../tests/fixtures/parallel_render.py)); [transcript.rs::fullscreen_replaces_tool_renderer_rows_as_progress_arrives](../src/interactive/transcript.rs) | PARTIAL — component-level expansion/collapse states beyond the two detail levels are unnamed |
| `codemode-renderer.test.ts` (6) | `TS-UNIT` → `PTY`/`RPC` | Code Mode nested rendering rides the transcript PTY fixture; hook logic in [events.rs::codemode_reports_nested_calls_and_keeps_completed_file_writes_on_failure](../tests/events.rs) | PARTIAL |
| `compaction-extensions.test.ts` (8), `compaction-extensions-example.test.ts`, `trigger-compact-extension.test.ts` | `TS-UNIT` → `RPC/JSON` | [rpc.rs::extension_custom_messages_trigger_and_queue_real_turns](../tests/rpc.rs) and compaction differentials owned by the compaction lane | PARTIAL here; ordering failure M5 stays with that lane |
| `suite/regressions/8423-extension-factory-failure.test.ts`, `extension-factory-cache.test.ts`, `9540-extension-loader-lazy.test.ts`, `8237-node-sea-extension-loading.test.ts` | `TS-UNIT` → `PTY`/`RPC` | Factory failure/cache surface via `extension_custom_editor_factory…`; lazy/SEA loading has no Rust-named case | PARTIAL / GAP (lazy, SEA) |
| `suite/regressions/6162-extension-active-tools-next-turn.test.ts`, `2835-tools-allowlist-filters-extension-tools.test.ts`, `3592-no-builtin-tools-keeps-extension-tools.test.ts` | `TS-UNIT` → `RPC/JSON` | [events.rs::explicitly_loaded_extension_tools_respect_model_and_script_exposure](../tests/events.rs), `extension_loadout_controls_provider_tool_declarations` | PARTIAL |
| `suite/regressions/5433-extension-oauth-prompt-input.test.ts`, `5080-signal-shutdown-extension-cleanup.test.ts` | `TS-UNIT` → `PTY`/`RPC` | [terminal.rs::extension_oauth_login_cancellation_and_concurrent_refresh](../tests/terminal.rs); [rpc.rs::extension_shutdown_flushes_command_or_turn_and_runs_quit_hook_with_stdin_open](../tests/rpc.rs) | PARTIAL |
| Header/footer/widget/custom-UI hooks (no single upstream file; coding-agent extension API surface) | `PTY` | [terminal.rs::extension_header_replaces_the_document_banner_in_both_terminal_modes](../tests/terminal.rs), `extension_widgets_follow_the_editor_and_dispose_replaced_components`, `extension_custom_components_render_and_process_terminal_input`, `extension_dialogs_accept_keys_timeout_and_abort`, `extension_theme_catalog_named_selection_and_runtime_instance` | COVERED at fixture level (M1); upstream has no 1:1 suite to map against, so this is Rust-PTY evidence awaiting the Pi-side differential treatment `PTY-NEW` gives the editor |

## New deterministic comparison (this lane)

[tui-editor-parity.py](../tests/reference/tui-editor-parity.py) — why this
gap first: `editor.test.ts` is the largest TUI suite (194 cases) and had
only `TS-UNIT` + Rust-only PTY evidence, i.e. no Pi-vs-Rust editor
comparison at all. The script:

- drives **both** executables through a real PTY, 80x24, in `fullscreen`
  and `regular` modes (`--offline --no-session --tui-mode <mode> -e <capture>`);
- loads a synthetic capture extension whose `input` handler appends
  `event.text` as JSON lines and returns `{action:"handled"}` — no provider,
  no network, no credential (synthetic loopback not even needed), so the
  `input` extension hook is itself part of what is compared;
- sends 12 key batteries (plain, Unicode, Ctrl+W, kill-ring yank,
  backslash+Enter, Ctrl+A/E, Ctrl+Left word jump, bracketed paste,
  grapheme backspace, undo, kill-ring yank-pop cycle, CSI-u paste decode)
  plus history-recall (Up at start) and history-Down (at end) cases, and
  compares the captured texts across binaries **and** against the expected
  texts taken from the pinned `editor.test.ts` cases named in the script;
- compares rendered output cell-by-cell (an isolated-flag prompt that only
  wraps when the flag counts as 2 cells) at widths 80, 40, and 13 with
  `editorPaddingX` 0–3, plus terminal state (termios flags restored,
  alt-screen entered/left exactly in fullscreen mode);
- requires a clean Ctrl+D exit (code 0) from both.

C11 fixed the 80-column mismatch this differential originally exposed. The
Rust editor had reserved three columns for a `"> "` prompt prefix that Pi
1.0.0 does not draw. It now uses Pi's geometry
(`contentWidth = max(1, width - paddingX*2)`,
`layoutWidth = max(1, contentWidth - (paddingX == 0))`), draws top/bottom
border rows and scroll indicators, pads content, and paints the fake cursor
as a reverse-video cell. At 80 columns with padding 0, both executables now
put 78 ASCII cells on the first content row and isolate the regional
indicator on the next. Fullscreen mode also reserves the two border rows,
so its transcript viewport is smaller than the pre-fix one-row editor.

Determinism: fixed terminal sizes, offline mode, handled input (no model
nondeterminism), and file-based capture. Readiness is detected from the
editor's fake-cursor cell rather than the removed `"> "` prefix. Treat any
failure as a parity finding to record here, not as a script defect to
silence.

Run it with:

```sh
python3 tests/reference/tui-editor-parity.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
```

## Extension rendering differential (executed, true PTY)

[tests/reference/extension-render-parity.py](../tests/reference/extension-render-parity.py)
compares extension-owned cells, not just a screenshot: every checkpoint is
read through a self-written VT emulator ([pty_cells.py](../tests/reference/pty_cells.py))
that records row text and canonical SGR runs (foreground, background, attrs,
column range). It drives both executables in a real PTY, answers terminal
queries deterministically, and scrubs the surrounding tmux/terminal
environment. No provider, network, credential, or live model is used.

```sh
# truecolor (default run)
python3 tests/reference/extension-render-parity.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port

# indexed 256-color fallback
PARITY_COLOR=256 python3 tests/reference/extension-render-parity.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
```

Both commands finished `All extension-owned rendering markers match.` The
script covers:

- **Chrome, regular and fullscreen, 100x32:** custom header and footer
  components (including extension statuses and width-sensitive rows), above-
  and below-editor widgets, an 11-line widget array, custom entry and custom
  message renderers with `expanded`/`outputPad`, a renderer that throws, and
  a `display:false` custom message that must stay hidden.
- **Components:** `visibleWidth` with tab/CJK/combining/emoji/regional-
  indicator input; `truncateToWidth` default ellipsis, zero/empty/pad/
  no-ellipsis/ANSI cases; `Text` wrapping, tab expansion, whitespace-only
  input, asymmetric padding; `Box` background and padding.
- **Themes:** live `/light` and `/dark` switching without restart; truecolor
  RGB runs and the indexed-color fallback (`48;5;…`) must both match.
- **Resize:** re-render from 100x32 to 50x18, then 80x24 to 60x20 in replay.
- **Replay and scroll:** a managed session JSONL with 20 history pairs, a
  tool call/result, visible and hidden custom messages, custom entries, and
  broken renderers; PageUp/PageDown/Home/End, Ctrl+O expansion, and resize
  all compared.
- **Tool render shell:** the default Pi wrapper (`Spacer(1)` plus
  `Box(1,1)` with `toolPendingBg`/`toolSuccessBg`/`toolErrorBg`) around
  `renderCall`/`renderResult`, including the final `TOOLRESULT|final|…`
  child and fallback when a result renderer throws.

The run produced 24 chrome markers in each mode (some with two or three
width/theme variants), all seven replay markers, and confirmed on both
binaries that the hidden custom message was absent. Style runs matched
exactly, including the dark custom-message box `rgb(58,48,85)`, label
`rgb(167,152,215)` bold, body `rgb(157,165,169)`, dark tool status
backgrounds, and light-theme `rgb(230,228,238)`.

### Rendering fixes made for this differential

| Area | Before | Now |
| --- | --- | --- |
| `truncateToWidth` | Rust used `…` and conditional reset | Pi default `"..."`, always emits reset before/after the ellipsis, including when only the ellipsis fits |
| Width of tabs | Control characters counted as 0 | Tab counts as **3** cells in `visibleWidth` and grapheme measurement; rendered extension lines normalize tabs to three spaces |
| `Text` | Padded/truncated one line only | Wraps with `wrapTextWithAnsi`, expands tabs, skips whitespace-only content, adjusts `paddingX`, pads every line to the component width |
| Widget arrays | `" "+line`, no wrapping, 10 lines then hard-coded marker | Each line is a `Text(line,1,0)` (wraps/pads); after 10 lines the muted `"... (widget truncated)"` marker |
| Custom entry/message fallback | Plain colored text | `Spacer(1)` + `Box(1,1,theme.bg("customMessageBg"))`; bold `[type]` label, blank spacer, themed body; renderer errors use the same box |
| Tool render shell | Raw call header then result body, no Pi background box | Host composes Pi's default shell and exposes `renderShell`; Rust prints that shell once and suppresses the duplicate saved tool-result row |
| Renderer failure | A failed result renderer still emitted a call-only shell, hiding the persisted result | Shell is emitted only when the call and (when a result exists) result renderers both succeed; otherwise Rust's normal fallback shows the result text |
| Header/footer tabs | Raw tabs reached the terminal | `safeRendererLine` expands tabs to three spaces before stripping non-SGR controls |

Relevant code: [host.cjs](../src/extensions/host.cjs)
(`setTerminalWidget`, `renderTool`, `render_custom`,
`safeRendererLine`), [render-components.mjs](../src/extensions/render-components.mjs)
(`visibleWidth`, `truncateToWidth`, `wrapTextWithAnsi`, `Text`, `Box`,
`Spacer`), and [interactive/transcript.rs](../src/interactive/transcript.rs)
(`renderShell` consumption in saved and live tool paths).

### Core TUI differences kept out of the extension comparison

These were observed in the same PTYs but are core layout/editor work, not
extension rendering, so the script locates marker rows by content and does
not fail on their offsets:

1. **Editor placement.** Pi pins a boxed editor (two border rows plus a
   content row) and the custom footer to the bottom in both modes. Rust's
   regular mode uses an inline `>` prompt and puts widgets/footer directly
   below it.
2. **Fullscreen transcript fallback.** In Rust, `Viewport::show_initial`
   writes the transcript inline whenever it fits above `term.height - 1`;
   Pi's fullscreen viewport always reserves the editor/footer region. With a
   short transcript, Rust therefore looks like regular mode inside the
   alternate screen. Once widgets are present, the persistent viewport keeps
   its header and transcript above the widget/editor rows.
3. **Viewport height and scroll chrome.** C14 now renders the right-edge
   track/thumb and the `↓ Jump to latest message · End` indicator with Pi's
   theme colors and one-second auto-hide/always/hidden policies. Pi still
   allocates rows 1–18 to the viewport at 24 rows; Rust uses rows 1–23 because
   its editor/footer box is not pinned yet (C11). The differing transcript
   height also changes the proportional thumb height, even though both use the
   same geometry formulas.
4. **Core user-message styling.** Pi renders user messages with a dark
   cyan background (`rgb(33,59,73)`) and light text (`rgb(222,224,225)`);
   the Rust prompt/transcript path does not. Extension markers are unaffected,
   so this is recorded rather than folded into the extension diff.

### PTY setup requirements recorded by this pass

- Pi relocates a `--session` file outside
  `$PI_CODING_AGENT_DIR/sessions/`; replay fixtures must be created under the
  managed tree (for example `sessions/parity/replay.jsonl`) with the session
  header's `cwd` set to the canonical root (macOS `/private/var/...`, not
  `/var/...`).
- A PTY resize must set `TIOCSWINSZ` **and** send `SIGWINCH`; Node Pi listens
  via the stdout `resize` event, while Rust re-reads the ioctl size.
- Pi requires custom header/footer components to truncate their own lines.
  An over-wide line aborts Pi with `Rendered line … exceeds terminal width`
  and points at `visibleWidth()`/`truncateToWidth()`. The Rust host tolerates
  and wraps such lines; the fixture uses width-safe strings so both binaries
  reach the comparison.
- `tests/fixtures/viewport.py` now carries assistant usage/timestamps so Pi
  can load the same session, and asserts the transient scrollbar before and
  after its hide deadline. It remains a Rust PTY case: at 9 rows Pi reserves
  rows 5–9 for its boxed editor/footer, so its four transcript rows cannot
  satisfy the fixture's contiguous 8-row windows. That is the C11 layout gap,
  not a scrollbar difference.
- `tests/fixtures/widgets.py`, `viewport.py`, `extension_themes.py`, and
  `extension_custom_ui.py` reach their rendering/theme/input assertions but
  their `/quit` subprocess wait times out in this tmux/PTY environment.
  `tests/fixtures/transcript.py` (default and `--custom`),
  `extension_header.py`, and `parallel_render.py` exit cleanly. The timeout
  is fixture/environment teardown, not a rendering difference.

## Remaining gaps (explicit)

1. **Editor differential still needs a reconciler run** (M1). The
   extension-rendering differential in this branch now has fresh PTY
   evidence, but `tui-editor-parity.py` and the older `PTY` rows still need
   the coordinator's host run. `interactive-mode-status.test.ts` (36 cases),
   CJK overlay compositing and slice-order regressions,
   `native-clipboard-linux.test.ts`, `native-module-path.test.ts`,
   lazy/SEA extension loading, and `edit-tool-no-full-redraw.test.ts`
   have no Rust name at all (`GAP`).
2. **Editor case-for-case map.** The public JavaScript `Editor` boundary now
   has a 192/192 case-for-case receipt (S7540b12cfe) on both hosts. The native
   Rust editor still needs individual names for sticky column, character
   jump, kill-ring, and autocomplete families; the public receipt does not
   close those native names.
3. **Native Windows** TUI/console/clipboard behavior is unverified
   (HANDOFF platform matrix); Wine results must stay labeled as Wine.
4. **Known-failing hook ordering** (M5): `preprompt-compaction-followup.py`
   synchronous-hook and JSON-mode prompt ordering still diverges.
5. **Rendering depth.** Tool-renderer and overlay evidence is at two
   detail levels and fixture screens; collapsed/expanded intermediate
   states, overlay focus, and style-leak regressions are unmapped.
6. **Version string** (M4) remains an intentional-looking observable diff
   to resolve at packaging time, not in this lane.
7. **Editor chrome styling and edge sizes.** The C11 differential compares
   terminal cells, not ANSI style: Pi dims its border rows and themes the
   fake cursor, while the Rust built-in editor emits undimmed borders and a
   plain reverse-video cursor. Dialog and extension/custom-editor chrome are
   outside C11 (B8). Render parity was checked at widths 80/40/13 and
   padding 0–3; heights below four rows, requested padding that clamps on
   very narrow terminals, and scroll-offset changes at those extremes are
   not separately mapped.
   Core user-message backgrounds and reserved footer rows also need comparison.

## Commands for the root agent / reconciler

```sh
# Rust gates (build once, then run the pointed-at suites)
cargo build --locked
cargo test --locked --test terminal --test events --test resources --test rpc
cargo test --locked editor fuzzy display_rows editor_layout keybinding_config

# Editor differential in this lane (needs free PTY devices, no network)
python3 tests/reference/tui-editor-parity.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port

# Executed extension-rendering differential (truecolor + indexed fallback)
python3 tests/reference/extension-render-parity.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
PARITY_COLOR=256 python3 tests/reference/extension-render-parity.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port

# Upstream oracle (needs the built test tree, not the bare pinned source)
node --test packages/tui/test/editor.test.ts packages/tui/test/fuzzy.test.ts packages/tui/test/wrap-ansi.test.ts
```

Native build for the final integrated binary (root agent, from HANDOFF):

```sh
cargo build --locked --release
python3 benchmarks/cli.py /tmp/pi-v100-darwin-reference/pi/pi target/release/pi-port
```

### Native PTY observations on November 27

In an 80-column PTY, official Pi lays out 79 editor cells. A row of 78 ASCII letters followed by an isolated regional indicator wraps with the indicator alone on the next row. The earlier Rust editor reserved two additional cells for a prompt prefix and wrapped after 77 letters; C11 removed that prefix and reproduced Pi's bordered layout, so the rendered-wrap and cell comparison now match in regular and fullscreen mode. The multiline history sequence still yields the same cursor placement on both executables. The remaining known differences here are the styling/depth gaps listed under Remaining gaps, not editor geometry.

### Replay comparison during scrolling

C14 closed the scroll-chrome difference. The replay and chrome marker
comparison now normalizes the right-edge scrollbar cell and skips a marker row
that the jump indicator has overlaid, then compares the marker's own text and
SGR runs. This keeps all 25 chrome markers and all seven replay markers
asserted without treating Pi's transient bar as a separate marker variant.
A dedicated `scrollbar_run` drives both executables and checks:

- `auto`: no bar at follow-end; PageUp paints a contiguous track and thumb
  with the track/thumb colors and the indicator; after 1.15 s the bar is gone
  while the scrolled transcript and indicator remain; End restores follow-end
  and clears the indicator.
- `always`: the bar is present for both a 30-message transcript and a
  5-message short transcript; PageUp moves the thumb toward the top; resize to
  60x20 keeps the track confined above the prompt.
- `hidden`: no track or thumb after PageUp, while the indicator still appears.

Parsing transient output uses direct PTY writes plus short reads instead of
`Pty.send()`, whose settle wait can outlive the one-second hide timer. The full
`tests/reference/extension-render-parity.py` run passes after this change.

### Public terminal text helpers used by extensions

The Rust extension host embeds the Pi 1.0.0 implementations of the terminal text
helpers, `Text`, and `TruncatedText` in `vendor/pi-tui/text.mjs`. The Rust
terminal renderer has its own implementation. The extension suite adapter
`tests/reference/tui-text-sdk.py` runs the pinned Node tests, then loads their
original assertion bodies through the public extension module in each CLI.
It checks Unicode widths, OSC 8 hyperlink truncation and slicing, component
rendering and selection input. The private terminal-output normalization test
still needs a native comparison.

To regenerate the JavaScript, use the pinned checkout with its locked npm
dependencies installed. Supply the following entry to esbuild on standard
input from the root of that checkout.

```js
export {applyBackgroundToLine,getOsc8LinkAtColumn,sliceByColumn,stripTerminalSequences,truncateToWidth,visibleWidth,wrapTextWithAnsi} from "./packages/tui/src/utils.ts";
export {Text} from "./packages/tui/src/components/text.ts";
export {TruncatedText} from "./packages/tui/src/components/truncated-text.ts";
```

Use `node_modules/.bin/esbuild --bundle --platform=node --format=esm --target=node22 --charset=utf8 --sourcefile=pi-tui-text.mjs`.
Preserve the license comment at the beginning of the vendored file. The Pi
license is in `vendor/pi-tui/LICENSE`; the bundled width tables from
`get-east-asian-width` have their MIT notice in
`vendor/pi-tui/get-east-asian-width.LICENSE` and the embedded module.

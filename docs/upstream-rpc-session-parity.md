# Upstream RPC / session-branching / malformed-history parity — Pi 1.0.0

Case-level mapping (not file-level) for the RPC, branching and malformed-history
lanes. Companion to [upstream-compatibility-inventory.md](upstream-compatibility-inventory.md),
which indexes all 520 upstream files; this file drills into the concrete
`it(...)` cases the reconciler should run. Base: `d7255f78`. Reference binary:
`/tmp/pi-v100-darwin-reference/pi/pi` (`1.0.0`). Upstream source:
`/tmp/pi-v100-tag-current` (`packages/coding-agent/test/...` below).

Status per case: **RUST** = named Rust test in `tests/rpc.rs` / `tests/sessions.rs`
asserts the same observable; **DIFF** = `tests/reference/*.py` vs official binary
(HANDOFF-recorded); **IMPL** = upstream implementation-only (in-process
`SessionManager`/`AgentSession` TS API, no wire surface — parity judged via the
RPC/CLI projection of the same state); **GAP** = no Rust/differential evidence.

The macOS suite at `d7255f78` passed all 138 RPC and 30 session tests. Individual mappings below are based on inspection of the assertions.

## RPC wire (`rpc.test.ts` 18, `rpc-jsonl.test.ts` 4, regressions)

| Upstream case | Rust / diff evidence | Status |
| --- | --- | --- |
| `should get state`, `set/get thinking level`, `cycle thinking level`, `get available thinking levels/models`, `get session stats`, `get last assistant text`, `set/get session name` | `rpc_lifecycle_and_transcript_queries` (get_state/get_entries since-cursor/get_tree/set_session_name trim), `rpc_thinking_controls_clamp_cycle_and_record_effective_changes`, `rpc_session_names_trim_ecmascript_whitespace` | RUST |
| `should save messages to session file`, `should create new session`, `should export to HTML` | `rpc_lifecycle…`, `new_session_persists_the_supplied_parent_reference`, `rpc_html_export_*`, `exporting_active_rpc_session_includes_live_agent_context` | RUST |
| `should handle manual compaction`, `retain pre-compaction entries in get_entries` | `manual_compaction_*`, `second_rpc_compaction_cancels_and_replaces_running_compaction`, `rpc_compaction_hooks_cancel_or_supply_a_persisted_checkpoint_without_model_io`; DIFF `between-turn-compaction.py` (7), `post-error-compaction.py` (6) | RUST+DIFF |
| `should execute bash command`, `add bash output to context`, `include bash output in LLM context` | `rpc_bash_combines_streams_and_records_the_exit_code`, `rpc_bash_completed_during_prompt_preflight_is_in_the_first_request`, `configured_shell_and_prefix_apply_to_rpc_and_model_tool_calls` | RUST |
| `get session entries with since cursor`, `get session tree` | `rpc_lifecycle_and_transcript_queries` (since/last/null cursor, tree leaf) | RUST |
| `rpc-jsonl`: strict JSONL no Unicode escaping; LF-only split preserving U+2028/U+2029; CRLF input; final line without LF | `parse_errors_leave_connection_open` (U+2028/U+2029 payload survives CRLF, invalid UTF-8 → `parse` error, connection stays open, VT/FF bytes rejected) | RUST (partial: explicit “final line without trailing LF” EOF-flush case not separately named) |
| `rpc-prompt-response-semantics`: one failure on preflight reject; one started on success; extension/intercepted = handled, no run; one success when queued during streaming; return+clear queued steering/follow-ups | `preflight_failure_returns_a_prompt_error_without_starting_generation`, `startup_extension_applies_a_preset_before_the_first_rpc_prompt`, `input_hooks_chain_transformations_and_intercept_rpc_before_authentication`, `follows_queued_input_after_stream_finishes`, `rpc_queue_modes_load_from_settings_and_persist_across_session_changes`, `preflight_finishing_during_a_second_rpc_turn_acknowledges_without_sending` | RUST |
| `rpc-client-clear-queue` / `rpc-client-clone` / `rpc-client-process-exit` (TS `RpcClient` sends command / rejects on child exit) | Wire side: `rpc_queue_modes…`, `clone_and_fork_select_distinct_positions_in_ephemeral_history`; client class itself has no Rust counterpart | IMPL (client) / RUST (wire) |
| `#5868 preserves request id on unknown-command errors` | `parse_errors_leave_connection_open` asserts `Unknown command: unknown`; the helper sends `id: "query"` and waits for that same ID before checking the error | RUST |
| `#7150 rejects RPC prompt while manual compaction in progress` | `manual_compaction_hook_reports_rejected_prompt_and_keeps_its_checkpoint` and `manual_compaction_can_be_cancelled_without_appending_a_checkpoint` assert the rejection message | RUST |
| `preprompt compaction follow-up ordering` (`pre-prompt-compaction-no-continue`, #7150 family) | Rust `preprompt_compaction_followup_{sync_hooks,no_listener,delayed_original,delayed_followup}`; DIFF `preprompt-compaction-followup.py` matched four RPC timing cases and both synchronous and no-listener JSON cases | RUST+DIFF for these six cases |

## Session branching (`agent-session-branching`, `tree-navigation`, `branch-summarization`, `session-manager/*`)

| Upstream case | Rust / diff evidence | Status |
| --- | --- | --- |
| Branching: fork from single message; in-memory fork in `--no-session`; fork from middle | `clone_and_fork_select_distinct_positions_in_ephemeral_history`, `active_session_clone_and_fork_select_history_before_the_abort`, `fork_inherits_history_and_preserves_source` (sessions.rs), `ephemeral_session_creates_no_file` | RUST |
| Tree nav: navigate to user msg → editor draft; non-user → no draft; same-position no-op; navigate between branches | `tree_resolves_labels_and_orders_siblings_by_instant`, `rpc_tree_sorts_legacy_iso_timestamps_chronologically`; TUI side `navigates_session_tree_without_forking`, `fork_selects_a_message_and_opens_an_editable_draft` (terminal.rs, PTY-blocked in sandbox) | RUST (TUI part not re-executed) |
| Tree nav with `summarize=true`: summary on correct parent (nested user / assistant target); custom instructions; abort during summarization; no summary without option | No named Rust equivalent for branch-summary attachment parent selection | GAP |
| `branch-summarization`: no tool-choice override; output cap clamped to model limit; reject tool calls / length-limited summaries | Branch calls use the `Branch summarization` failure label via `summarize_labeled` in [compaction.rs](../src/compaction.rs); `branch_summary_rejects_tool_calls_and_length_limited_replies` (terminal.rs, PTY fixture `tree_summary_errors.py`) asserts both error texts, leaf/transcript unchanged, no `tool_choice`, cap ≤4096 — both rejection cases passed on a native macOS PTY | RUST (macOS PTY) |
| `tree-traversal`: appendMessage/Thinking/Model/Compaction/Custom parent chains + leaf advance; getPath empty/single/full/to-root; getTree empty/linear/branches/multi/deep; branch moves leaf, throws on missing, new appends under branch point; branchWithSummary inserts + advances, throws on missing; getLeaf/getEntry; buildSessionContext current-branch-only; createBranchedSession throws on missing, path extraction, no duplication before first user, usage preserved on reload, immediate file write at user fork | `tests/reference/session-manager-sdk.py` runs all 31 pinned cases against the public `SessionManager` export in official Pi and Rust; wire projections also covered by `rpc_replays_and_clones_a_branch_with_out_of_order_records`, `rpc_clone_recovers_surviving_history_when_an_ancestor_is_missing`, `tree_resolves_labels…`, `restored_v2_messages_keep_summary_and_custom_metadata_in_rpc` | DIFF + RUST (projection) |
| `build-context`: empty/single/simple; thinking/model tracking; compaction summary-before-kept, keep-from-first, latest-of-multiple, compaction-aware entries incl. custom, settings from full path; branch leaf path, branch summary in path, multi-branch+compaction; missing leaf → last entry; orphaned entries graceful | `compaction_uses_summary_kept_messages_and_latest_context_edits`, `migrates_legacy_session_and_preserves_compaction_boundary`, `checkpoint_replays_system_sections_and_tools_on_resume`, `follows_leaf_ancestry_when_resuming_pi_file` | RUST (projection); orphan/missing-leaf edge: `rpc_clone_recovers_surviving_history_when_an_ancestor_is_missing` (partial) |
| `labels`: set/get, clear with undefined, last wins, in tree nodes, preserved in branched session, rewires children of removed labels on fork, off-path labels dropped, not in buildSessionContext, throws on missing entry | `tests/reference/session-labels.py` compares all nine pinned cases through extension reads/writes and RPC `clone`/`fork` plus reopen; Rust `extension_label_and_custom_entries_update_live_projection_and_persist` pins live projection, saved JSONL and reopen; `tree_resolves_labels_and_orders_siblings_by_instant` covers RPC ordering | RUST+DIFF |
| `#8989 preserves compaction context when a fork removes the boundary label` | `rpc_fork_past_compaction_boundary_label_keeps_first_kept_entry` (clone at leaf: saved JSONL `firstKeptEntryId` rewritten `lab`→`kept`, IDs preserved, `get_messages` = `[compactionSummary, kept, after]`, next provider request carries summary/kept/after without `old`, original file byte-identical after clone); direct differential vs `/tmp/pi-v100-darwin-reference/pi/pi` matched entries/messages/fork file | RUST+DIFF |
| `#9178 tree during compaction`: reject before leaf changes; reject second navigation while first waits | `rpc_tree_reads_do_not_move_the_leaf_while_manual_compaction_waits` (held `session_before_compact`: `get_tree` succeeds, leaf unchanged; fork queued behind compaction — no longer cancels it — then runs after settlement, cancelled compaction appends no checkpoint; differential probe vs reference binary matched `get_tree`/leaf). Agent-level second-navigation rejection is single-threaded in the Rust interactive loop (no concurrent navigate handle); extension `navigateTree` has no Rust host surface yet | RUST (read+fork queue); GAP (extension navigate) |
| `#3688 clears branch-summary state when session_before_tree cancels` | None named | GAP |
| `tree-during-streaming`: reject navigation, leaf unchanged | `switching_to_the_active_session_can_append_after_the_cancelled_turn` (adjacent); no tree-during-stream test | GAP |
| `#8724 in-memory fork during active tool turn does not append aborted turn` | `active_session_clone_and_fork_select_history_before_the_abort`, `abort_during_tool_preparation_skips_unprepared_calls` | RUST (partial) |

## Malformed history (`load-entries`, `file-operations`, `migration`, `session-{cwd,file-invalid,id-readonly,context-edit}`, `session-info-modified-timestamp`)

| Upstream case | Rust / diff evidence | Status |
| --- | --- | --- |
| `load-entries` (inMemory): adopt verbatim, loaded leaf continues appends, never mint colliding id, rebuild branch structure (not flat), rebuild labels, compaction resolved against its written entry, header/id synthesis, off-filesystem, empty, header-among-entries identity, migrate older header, headerless = current without migration | `SessionManager.inMemory` is exercised by `tests/reference/session-manager-sdk.py` supplemental cases (legacy entries, append after load, invalid ids) alongside the public tree/file cases. Observable load side: `rpc_loads_sessions_with_idless_entries`, `rpc_loads_duplicate_session_entry_ids_using_the_last_record`, `rpc_replays_numeric_session_parents`, `damaged_jsonl_can_be_discovered_exported_forked_and_continued`, `explicitly_opening_empty_file_initializes_it_but_rejects_an_invalid_header` | DIFF (public API) / RUST (projection) |
| `file-operations loadEntriesFromFile`: missing/empty/no-header/malformed → `[]`; valid load; skip malformed lines keep valid; newline after unterminated valid/malformed final record; do not modify unterminated non-session file; beyond discovery scan limit; larger than Node string limit | `damaged_jsonl_can_be_discovered_exported_forked_and_continued`, `switch_session_reports_invalid_files_without_mutating_the_active_session`, `switch_session_preserves_structurally_compatible_newer_transcripts` | RUST (partial: scan-limit/oversized + unterminated-record newline-repair not named) |
| `findMostRecentSession`: empty/missing dir → null; ignore non-jsonl / headerless; single; most-recent by mtime; skip invalid/oversized-corrupt; filter by cwd | `resumes_by_exact_id_prefix_and_recency`, `startup_moves_legacy_agent_root_sessions_into_their_project`, `damaged_jsonl…` | RUST (partial) |
| `setSessionFile` corrupted: truncate+rewrite empty file with header; throw+preserve non-empty headerless and non-session JSONL; preserve explicit path on recovery; re-load initialized empty file | `explicitly_opening_empty_file_initializes_it_but_rejects_an_invalid_header`, `switch_session_reports_invalid_files_without_mutating_the_active_session` | RUST |
| Session-file creation: no file for setup-only entries; file on first user message; appends without rewriting earlier entries | `saves_first_user_message_before_provider_starts`, `ephemeral_session_creates_no_file`, `new_session_persists_the_supplied_parent_reference` | RUST |
| Flat session dir: scope current-folder APIs by cwd, list all; rejects cancelled listing | `startup_session_directory_controls_rpc_descendants_until_explicit_switch`, `continue_uses_directory_scope_and_keeps_the_launch_workspace` | RUST (partial: cancelled listing IMPL) |
| `migration`: add id/parentId to v1; idempotent | `migrates_legacy_session_and_preserves_compaction_boundary`, `restored_v2_messages_keep_summary_and_custom_metadata_in_rpc` | RUST |
| `custom-session-id`: use provided (persisted/in-memory/branched/fork), interior punctuation allowed, reject invalid, UUIDv7 default, id in header | CLI `--session-id` side: sessions.rs id tests; `SessionManager.newSession` API itself IMPL | IMPL / RUST (partial) |
| `session-cwd`: missing stored cwd detected; override effective cwd; controlled error before runtime creation | `switched_session_uses_its_workspace_for_tools_and_keeps_its_session_directory`, `session_paths_expand_home_and_resolve_file_urls_before_opening` | RUST (partial) |
| `session-file-invalid`: friendly error, preserve non-session content | `switch_session_reports_invalid_files_without_mutating_the_active_session`, `explicitly_opening_empty_file…` | RUST |
| `session-id-readonly`: no persist for metadata commands; create missing / reopen existing in-process; exact-id lookup without full listing; reopen renamed file; filter by cwd in flat dir; reject existing fork target | `refuses_invalid_session_id_before_contacting_provider`, `resumes_by_exact_id_prefix_and_recency` | RUST (partial) |
| `session-context-edit` (18): omit/replace/latest-wins, string→array normalization (incl. imported), branch-relative, self-referencing compaction retains none, post-compaction edits on retained entries, newest-summary-only, repeated retain-none, usage-trust rules around edits/compaction, system+tool context in estimates, boundary/metadata cut rules, omitted-custom-message not a recovery attempt, compaction prepared from edited content | `compaction_uses_summary_kept_messages_and_latest_context_edits` covers summary/kept/latest-edit core; the estimate/boundary/recovery-attempt cases have no named Rust test | PARTIAL / GAP (estimates) |
| `session-info-modified`: modified = last user/assistant timestamp, not file mtime | `resume_prefix_prefers_message_activity_over_file_mtime` (sessions.rs; prefix lookup ranks by activity, `--continue` keeps Pi's mtime-based `findMostRecentSession`) | RUST |
| `#7497 discover sessions through symlinked dirs; broken link ignored` | `rpc_html_export_follows_existing_and_dangling_destination_symlinks` is export-side only; discovery-through-symlink not named | GAP |
| Duplicate / ID-less / numeric IDs (HANDOFF direct diffs) | `rpc_loads_duplicate_session_entry_ids_using_the_last_record`, `rpc_loads_sessions_with_idless_entries`, `rpc_replays_numeric_session_parents` (+ HANDOFF: numeric parent/leaf tree position, numeric fork with duplicate IDs, label preserved on fork) | RUST+DIFF |
| Out-of-order records, missing ancestor | `rpc_replays_and_clones_a_branch_with_out_of_order_records`, `rpc_clone_recovers_surviving_history_when_an_ancestor_is_missing` | RUST |

## Proposed high-value missing regression (add this one)

**`rpc_fork_past_compaction_boundary_label_keeps_first_kept_entry`** — port of
upstream `#8989` (highest value: silent context corruption on fork, no current
evidence, deterministic, loopback-free).

*Fixture (synthetic JSONL session, no credentials):* entries
`user("old")` → `label_change(target=old, label="checkpoint")` →
`user("kept")` → `compaction(summary="summary", firstKeptEntryId=<labelId>, tokensBefore=100)` →
`user("after")`, where the compaction boundary points at the label (as
`findCutPoint` can produce), then RPC `fork`/`clone` at the `after` leaf (or
`get_tree` + `switch_session` on the forked file).

*Assertions (match upstream):* after the fork drops the label entry, the
surviving compaction's `firstKeptEntryId` is rewritten to `kept` (not left
dangling at the removed label), and the projected context is exactly
`[compactionSummary("summary"), user("kept"), user("after")]` via `get_entries` /
the next loopback provider request. Also assert the un-forked original still
projects identically.

*Placement:* `tests/rpc.rs` beside `rpc_clone_recovers_surviving_history_when_an_ancestor_is_missing`;
run with the existing RPC harness (synthetic loopback provider, no live keys).
Runner-up gaps if this lands: `#9178` tree-during-compaction rejection,
`session-info-modified` timestamp source.

## Observed mismatches / remaining gaps (this lane)

1. Delayed JSON hooks and multiple compaction follow-ups still need differential coverage.
2. GAPs above: branch summarization (provider shaping + attachment parent),
   tree-during-compaction/streaming rejection, `#3688`, context-edit estimate
   rules, `#7497` discovery symlink, `session-info-modified`, oversized/scan-limit
   session opening, unterminated-record newline repair.
3. IMPL-only by design (no Rust surface; judged via projections above):
   `AgentSession` in-process APIs, TS `RpcClient` class, and the internal
   `session-manager/{load-entries,custom-session-id}` helpers. The public
   `SessionManager` package export is covered by the differential suite above.
4. Version string differs by design (`0.1.0` vs `1.0.0`, inventory Pin table).

## Commands for the reconciler (root agent)

```sh
# Rust lane (debug, no cold release build in this round)
cargo test --locked --test rpc --test sessions
# Proposed regression once added:
cargo test --locked --test rpc rpc_fork_past_compaction_boundary_label_keeps_first_kept_entry
# Upstream oracle (pinned tree; needs built dist for session-manager suites — U1 gap)
./node_modules/.bin/vitest --run packages/coding-agent/test/rpc.test.ts packages/coding-agent/test/rpc-jsonl.test.ts packages/coding-agent/test/session-manager/tree-traversal.test.ts
# Differential vs official binary
python3 tests/reference/between-turn-compaction.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
/tmp/pi-v100-darwin-reference/pi/pi --version && target/debug/pi-port --version
```

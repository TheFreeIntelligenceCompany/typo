# RPC event protocol parity (B17) — Pi 1.0.0

Base: `d0264170c543ec4455760139d0d28912c02c41a9`. Reference binary:
`/tmp/pi-v100-darwin-reference/pi/pi` (`1.0.0`). Upstream source:
`/tmp/pi-v100-tag-current/packages/coding-agent` (`src/modes/rpc/rpc-types.ts`
defines 33 commands; `src/modes/rpc/rpc-mode.ts` is the wire server;
`src/modes/rpc/jsonl.ts` is the framing layer).

Executable evidence: [rpc-event-protocol.py](../tests/reference/rpc-event-protocol.py)
runs the same assertions against each binary supplied on its command line,
and the Rust tests `rpc_protocol_malformed_frames_preserve_ids_and_stay_open`,
`rpc_protocol_every_command_responds_once_with_matching_id`, and
`rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line` in
[tests/rpc.rs](../tests/rpc.rs) pin the same invariants without a live
provider (curl-shim fixture). Status key: **RUST** = named Rust test asserts
it; **DIFF** = reference script asserts it against both binaries;
**IMPL** = TypeScript-only surface with no Rust counterpart.

## Cross-cutting invariants

| Invariant | Pi 1.0.0 observed | Rust | Evidence |
| --- | --- | --- | --- |
| ID echo | Present iff the client sent one; string, numeric and `null` ids are echoed verbatim; absent id omits the field | Same (`response()` copies `id` only when the key exists) | RUST+DIFF (probe of official binary, 2026-11-27) |
| Response count | Exactly one `response` per command; `prompt` answers once via preflight (`started`/`queued`/`handled` or one failure), never again at settle | Same | RUST+DIFF |
| Unknown command | `{id, command:<type>, success:false, error:"Unknown command: <type>"}` (#5868); a missing/non-string `type` renders `undefined`/the JS value and drops `command` when `type` is absent | Same after the `js_field` fix (numeric `type:42` → `Unknown command: 42`) | RUST+DIFF |
| Non-object frames | `[1,2]`, `42`, `"hi"`, `true` → `{type:"response",success:false,error:"Unknown command: undefined"}` with no `id`/`command` fields | Same | RUST+DIFF |
| `null` frame | **Crashes**: Bun `TypeError: null is not an object (evaluating 'command.id')`, exit 1, stack on stderr | Survives with the Unknown-command response above | RUST; intentional deviation, see below |
| Parse errors | One `{command:"parse",success:false,error:"Failed to parse command: …"}`, no `id`, connection stays open; suffix is JS-engine-specific | Same shape; suffix is the Rust JSON parser's | RUST+DIFF |
| Framing | LF-only split, CRLF tolerated, U+2028/U+2029 inside payloads preserved, final line without LF flushed at EOF (`rpc-jsonl.test.ts`, 4 cases) | Same | RUST+DIFF |
| `extension_ui_response` | Unknown dialog id is silent (no frame); known ids resolve the dialog, still no `response` frame | Same | RUST+DIFF (ghost case) |
| Event/response order | `queue_update` → queue response; `session_info_changed` → `set_session_name` response; `compaction_start`/`compaction_end` → `compact` response; `bash_execution_update`* → `bash` response; prompt ack → `agent_start` → `turn_start` → … → `turn_end` → `agent_end` → `agent_settled` (once) | Same | RUST+DIFF |
| EOF (idle / final line) | Response to an unterminated final line, then exit 0, empty stderr | Same | RUST+DIFF |
| EOF (streaming) | Shutdown disposes the runtime; exit 0, empty stderr | Aborts the run, then exit 0, empty stderr; frames after EOF may differ | DIFF (exit/stderr only) |
| stderr | Empty on all paths above; diagnostics travel as stdout frames | Same | RUST+DIFF |

## Per-command map (33 commands in `rpc-types.ts`)

| Command | ID / count / ordering notes | Evidence |
| --- | --- | --- |
| `prompt` | One preflight response; ack precedes `agent_start`; while streaming without `streamingBehavior` one failure with Pi's exact message; extension command/intercept = `handled`, no run | RUST `preflight_failure…`, `input_hooks…`, `follows_queued_input…`; DIFF streaming phase |
| `steer` / `follow_up` | `queue_update` (updated arrays) before one `queued` response, idle and streaming; extension commands cannot be queued (one error) | RUST queue tests; DIFF |
| `abort` | Idle: one success. Streaming: one success after `agent_end` (Pi awaits idle; Rust drains it after settlement) | RUST `streaming_state_and_abort…`; DIFF |
| `clear_queue` | `queue_update` (now empty) before one response returning the cleared texts; second call returns empty arrays | RUST+DIFF; upstream `rpc-client-clear-queue` is the TS client half (IMPL) |
| `new_session` | One `{cancelled}`; cancelled only by a `session_before_switch` veto | RUST lifecycle/`rpc_can_replace…`; DIFF |
| `get_state` | State keys per `RpcSessionState`; `sessionFile`/`sessionName` omitted while unset | RUST+DIFF |
| `set_model` | Success returns the model object; unknown/missing renders `Model not found: provider/id` with JS `undefined` for missing fields | RUST+DIFF |
| `cycle_model` | One response; `data:null` when no cycle exists, else `{model,thinkingLevel,isScoped}` | RUST scoped-model tests; DIFF (null case) |
| `get_available_models` | One `{models}` | RUST+DIFF |
| `set_thinking_level` | No `data`; any level (including missing) clamps to the model's supported set | RUST thinking tests + new clamp case; DIFF |
| `cycle_thinking_level` | `data:null` on a non-reasoning model, else `{level}` | RUST+DIFF |
| `get_available_thinking_levels` | One `{levels}`; current level is a member | RUST+DIFF |
| `set_steering_mode` / `set_follow_up_mode` | One bare success; invalid values are a Rust error (Pi stores them verbatim — deliberate stricter validation) | RUST queue-mode persistence; DIFF (valid values) |
| `compact` | `compaction_start`, `compaction_end`, then one response; empty history fails with `Nothing to compact (session too small)`; a prompt during manual compaction is rejected (#7150) | RUST compaction suite; DIFF (empty case) |
| `set_auto_compaction` / `set_auto_retry` | One bare success; non-boolean values are a Rust error (Pi coerces — deliberate) | RUST toggles; DIFF (valid values) |
| `abort_retry` | One bare success, idle or during backoff | RUST retry tests; DIFF (idle) |
| `bash` | `bash_execution_update` frames (command id attached) before one response `{output,exitCode,cancelled,truncated}`; stderr of the child folds into `output`, process stderr stays empty | RUST bash suite; DIFF |
| `abort_bash` | Answers before the bash response; aborted result has `cancelled:true` and no `exitCode` | RUST; DIFF |
| `get_session_stats` | One stats object (counts, tokens, cost, context usage) | RUST+DIFF |
| `export_html` | One `{path}` for file sessions; in-memory sessions fail with `Cannot export in-memory session to HTML` | RUST export tests; DIFF (in-memory) |
| `switch_session` | One `{cancelled}` or one failure; invalid files leave the active session untouched | RUST session-switch tests; DIFF |
| `fork` | One `{text,cancelled}`; invalid id fails with `Invalid entry ID for forking` | RUST branch tests; DIFF |
| `clone` | One `{cancelled}`; no leaf fails with `Cannot clone session: no current entry selected` | RUST; DIFF; upstream `rpc-client-clone` is IMPL |
| `get_fork_messages` | One `{messages:[{entryId,text}]}` | RUST+DIFF |
| `get_entries` | One `{entries,leafId}`; `since` is strictly-after; unknown/non-string `since` fails `Entry not found: <JS rendering>` | RUST+DIFF |
| `get_tree` | One `{tree,leafId}` matching the entry chain | RUST+DIFF |
| `get_last_assistant_text` | One `{text}`; the key is omitted (not `null`) when no assistant text exists, matching Pi's `undefined` | RUST whitespace tests; DIFF |
| `set_session_name` | Trims (ECMAScript whitespace); `session_info_changed` precedes the response; blank fails `Session name cannot be empty` | RUST+DIFF |
| `get_messages` | One `{messages}` equal to the settled run's messages | RUST+DIFF |
| `get_commands` | One `{commands}` (extension, prompt, skill sources) | RUST+DIFF |

## Upstream case reconciliation

| Upstream file (cases) | Mapping |
| --- | --- |
| `rpc.test.ts` (18, live-Anthropic, skipped without a key upstream) | Each case projects to the Rust/DIFF rows above: state, session file, compaction, bash ×3, thinking ×3, models, stats, new session, HTML export, last-assistant text, entries-since, tree, retained entries, session name — see `rpc_lifecycle_and_transcript_queries`, `rpc_html_export_*`, compaction and bash suites in [tests/rpc.rs](../tests/rpc.rs), plus DIFF phases |
| `rpc-jsonl.test.ts` (4) | All four (no Unicode escaping, LF-only U+2028/U+2029, CRLF, final line without LF) in DIFF framing phase and RUST `parse_errors_leave_connection_open` / `rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line` |
| `rpc-prompt-response-semantics.test.ts` (9 with `it.each`) | Preflight reject/started, handled command+input, queued-while-streaming, handled-vs-queued for `steer`/`follow_up`, transformed-to-queued, clear-queue return: RUST `preflight_failure…`, `startup_extension…`, `input_hooks…`, `follows_queued_input…`, `rpc_queue_modes…`; DIFF covers the wire counts in streaming phase |
| `suite/regressions/5868-rpc-unknown-command-id.test.ts` (1) | DIFF + RUST malformed test (id preserved verbatim) |
| `suite/regressions/7150-rpc-prompt-during-compaction.test.ts` (1) | RUST `manual_compaction_hook_reports_rejected_prompt…`, `manual_compaction_can_be_cancelled…` |
| `rpc-client-clear-queue.test.ts`, `rpc-client-clone.test.ts`, `rpc-client-process-exit.test.ts` | TS `RpcClient` class — IMPL (no Rust client). Wire halves covered by DIFF clear/clone; process-exit rejection is a client-side promise behaviour with no Rust surface |

## Intentional deviations and remaining gaps

1. **`null` frame crash (Pi bug).** Pi 1.0.0 (Bun build) dereferences the
   null command in its error handler and exits 1. Rust returns the same
   Unknown-command response as for other non-objects and stays open.
   Replicating a crash would not serve embedders; recorded here, not fixed.
2. **Engine-specific error texts.** For a missing `message`/`sessionPath`,
   Pi surfaces a Bun/Node TypeError sentence; Rust returns a deterministic
   field error. Frame shape (one error response, echoed id) is identical.
   Parse-error suffixes likewise differ by parser; the
   `Failed to parse command: ` prefix and shape are asserted.
3. **Stricter field validation.** Invalid `set_steering_mode` /
   `set_follow_up_mode` values, non-boolean `set_auto_*` values, and a
   missing `bash` command are single Rust error responses. Pi coerces the
   first two into state/settings and executes the literal string
   `undefined` for the third. Changing Rust to propagate garbage into
   persisted settings was judged worse than the divergence; counts and IDs
   still match.
4. **EOF mid-work.** Pi disposes immediately on stdin EOF; Rust aborts and
   finishes settlement first. Both exit 0 with empty stderr (asserted);
   exact post-EOF frame counts while bash or compaction are in flight are
   not asserted and may differ.
5. **Not re-asserted here:** successful manual compaction on the wire
   (covered by the Rust compaction suite and `preprompt-compaction-followup.py`),
   extension dialog round-trips (covered by Rust extension RPC tests; only
   the ghost-response silence is asserted here), and `RpcClient` promise
   behaviour (IMPL above).

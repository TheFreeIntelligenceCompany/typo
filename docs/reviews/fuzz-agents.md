# Fuzz and review: agents and running work (0.1.39)

Branch `claude/fuzz-agents`, from `origin/main` at 8292d81. Nothing was released, tagged or merged.

Scope: `src/agent.rs`, `src/subagent.rs`, `src/subagent/`, `src/workflows.rs`, `src/bus.rs`, `src/automation.rs`, `src/shell.rs`, `src/background_shells.rs`, `src/journal.rs`, `src/compaction.rs`, `src/context_budget.rs`, `src/interactive/tasks.rs`.

## Method

Eight agents: three fuzzers, two readers and three refuters. The refuters ran or traced each of the 33 raw findings. 26 survived and are fixed, one commit each. 7 were dropped. No model was called: there is no API key, and there were no mock providers or fake servers. Child processes in tests are `/bin/false` or small fixed scripts.

## Full test run

`cargo test --locked --no-fail-fast` on the branch is not clean here: 56 suites, 2,776 passed, 137 failed, 24 ignored. The 11 targets with failures were also run on unchanged `origin/main`, and every test that failed on the branch failed there too. The session runs as root and cannot download `fd` or reach `pi.dev`, which explains at least some of the failures; the rest were not diagnosed. Because those tests fail on both sides, they give no assurance about the code they cover, including agent-loop paths in `tests/events.rs`. Run the suite on a normal machine or in CI before merging.

## What was fuzzed

The fuzz loops were throwaway and are not in the tree.

| Target | Inputs |
|---|---|
| `WorkflowSpec` parse, round trip, summary, interpolation | 200,000 mutated specs (seeds `i*2654435761`, i 1..=200000); 14,288 accepted |
| `WorkflowRun` parse and report (every 20th also resumed and listed) | 200,000 mutated run files; 16,705 accepted |
| Deeply nested JSON (1k, 100k, 3M levels) | 3 |
| Reload state files and stopped-agent session entries | 3,000 damaged inputs (seeds 1..=3000) |
| Start, abort one, abort all, send and wait in random order | 40 seeds, 4 threads of 25 operations (4,000) |
| Bus parallel sends | 16,000 per transport |
| `shell::capture`, random bytes and read sizes | 3,000 |
| Background line reader | 552 lines at 5 chunk sizes each |
| Agents view, hostile snapshots, widths 0-199, heights 0-49 | 20,000, run twice |
| Background manager | 100 shells at once |
| Built binary, `--mode rpc` | 5 `bash` commands (one with 3 MB of random bytes) and an endless `yes` stopped by `abort_bash` |
| Journal parsing and rendering helpers | 60,000 |
| Journal session collection | 20,000 mutated session files |
| Schedule parsing and next run | 30,000 (103 valid), plus 1,152 steps across clock changes |
| Compaction checkpoint and serialisation | 20,000 random sessions (903 reached a result) |
| Summary-prompt fitting | 800, plus 10 KB, 100 KB and 1 MB timings |
| Context budget | 20,000 configurations (873 shortened) |
| Built binary: `cron` and `journal` | truncated `jobs.json`, 40 adds at once, 600 journal runs at once, two tmux sessions |

The fuzz loops found no panic in a release-like case. Most findings came from targeted probes and from reading.

## Findings fixed

Each test fails when its fix is taken out. For three, the test cannot compile without the new code, so only the new logic was disabled.

| # | Severity | Finding and trigger | Fix | Test |
|---|---|---|---|---|
| 1 | high | A refused message to a finished agent (folder deleted, spending limit) kept a slot; after enough, no agent could start | All refusals happen before a slot is reserved | `a_refused_follow_up_keeps_no_slot` |
| 2 | low | An agent given the handle `sa-2` was confused with the agent whose id is `sa-2` | Such a handle falls back to the agent's own id | `a_handle_cannot_take_another_agents_number` |
| 3 | medium | "Stop all agents" left a workflow launching new ones | The workflow watches the stop count | `stopping_all_agents_ends_a_running_workflow` |
| 4 | medium | A child's tool name with escape codes reached the terminal in the agents view | Cleaned where printed | `a_childs_tool_name_cannot_control_the_terminal` |
| 5 | medium | Two workflow files with one `name` were chosen by directory order | `<name>.json`, else first by file name | `of_two_files_with_one_name_the_one_named_after_it_is_used` |
| 6 | low | A skipped `onError: continue` step still skipped its dependants | Only directly blocked steps are skipped, then ready steps are recomputed | `a_skipped_step_that_says_continue_does_not_block_the_next` |
| 7 | low | A run file's `runId` decided where resume saved, even outside the runs folder | The file name is the run id | `a_run_is_saved_to_the_file_it_was_read_from` |
| 8 | low | A literal `{{` left the next placeholder unfilled; other braces were rewritten | Match the innermost `{{`, copy the rest | `braces_that_are_not_a_placeholder_are_left_as_written` |
| 9 | low | `/workflow run w q=what's n=2` lost `n` | A quote opens only at a word start or after `=` | `an_apostrophe_inside_a_word_is_kept` |
| 10 | medium | `typo workflow list/show/runs/status` printed escape codes from files | Output is cleaned | `workflow_listing_prints_no_control_codes` (`tests/scripting.rs`) |
| 11 | medium | An unfinished OSC sequence hid all later `!command` output | It ends at the line end | `an_unfinished_osc_sequence_takes_only_its_line` |
| 12 | low | A long background line began with U+FFFD | Cut on a character boundary after an earlier cut too | `a_long_line_is_cut_between_characters` |
| 13 | low | A `bash` call that removed its own output log failed with ENOENT | The kept output is returned, without the path | `a_command_that_removes_its_own_log_keeps_its_output` |
| 14 | low | Background output kept pieces of `ESC ( B`, DCS and others | Those sequences are stripped | `strip_control_removes_short_and_string_sequences` |
| 15 | low | A background command killed by a signal showed `exited (-1)` | 128 + signal, as in the foreground | `a_shell_killed_by_a_signal_reports_it` |
| 16 | low | A deleted folder gave a bare "No such file" for background commands | The foreground message | `a_missing_working_directory_is_named` |
| 17 | high | The journal card, files and notice printed control codes from sessions and models | Cleaned where a summary is made or loaded | `a_summary_prints_no_control_codes` |
| 18 | medium | One bad UTF-8 byte dropped a whole session from the journal | Lossy read | `a_session_cut_mid_character_is_still_counted` |
| 19 | low | Journal runs at once left `latest.json` unreadable | Atomic replace | `latest_json_is_replaced_not_rewritten` |
| 20 | medium | A cut or empty summary reply was saved as a success | It is an error (`--model`) or falls back to the local summary | `a_cut_or_empty_summary_reply_is_an_error` |
| 21 | low | `cron resume` ran a job past `--max-runs` | Resume is refused with what to do | `a_job_that_used_up_its_runs_is_not_resumed` |
| 22 | low | `cron logs 2024` could not find the job named 2024 | Arguments are read in order | `a_job_named_by_a_number_can_have_its_logs_shown` |
| 23 | low | `cron show` printed the prompt's escape codes | Output is cleaned | `a_shown_job_holds_no_control_codes` |
| 24 | low | One bad byte in a run log broke `cron logs` | Lossy read | `a_log_with_a_byte_that_is_not_utf8_is_still_shown` |
| 25 | medium | `scheduled_job` resolved a relative folder against the process's folder | Against the session's | `a_new_jobs_relative_folder_is_under_the_sessions` |
| 26 | low | A queued message was lost when the FreePi pause and compaction fell together | A waiting user message clears the pause first | `a_queued_message_is_not_dropped_by_the_pause_for_input` |

Finding 20 was confirmed from the code only, and 26 from the code and its unit test: neither was run against a real model or FreePi account.

## Dropped

- Parallel `send_message` refused as a bus replay: happens when the bus is called directly, not through the product, where each manager's lock serialises sends. It is latent: nothing in `bus.rs` itself guarantees the order.
- Unbounded total size of an expanded workflow prompt: needs a template repeating one placeholder about 20,000 times.
- A tree-bus frame lost if a read times out mid-line: true from the code, not reproduced; writers send each frame in one write.
- Four duplicates.

## Seen and left alone

- `typo workflow list` and `show` read project workflows without asking whether the folder is trusted. Their output is now cleaned.
- Absurd hand-edited numbers (`u64::MAX` token counts or run counts) overflow in debug builds only; release builds wrap.
- `shell::tests::a_paused_command_still_ends` fails when the test run is started by a shell that ignores SIGTTIN, as this session's shell does inside `$(...)`. That is the environment, not Typo.

## Not covered

- Anything needing a model: a successful child run, the RPC event parser with real events, turn and time limits, permission relay, chain and planner-led groups with real results, compaction and branch summaries, journal summaries.
- External harnesses (Codex, OpenCode, ACP), `git_inspect.rs`, a real hot reload.
- Raw-socket fuzzing of the tree bus and remote stream chunking; the workspace peer bus.
- The TUI beyond the tmux sessions above, including `/panel` with hostile shell text.
- `cron install`, `uninstall`, `status`, the run timeout and interrupt paths, triggers, the periodic journal timer.
- Most of `agent.rs` (loading, session switching and forking, extensions, MCP refresh).
- macOS, Windows, PowerShell.

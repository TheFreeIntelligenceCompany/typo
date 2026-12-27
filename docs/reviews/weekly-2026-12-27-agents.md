# Weekly fuzz: agents (0.1.51)

Branch `claude/weekly-2026-12-27-agents`, from `origin/main` at 2d41e56. ISO week 52, part 4. Nothing was released, tagged or merged.

Pull request #101 (`/coordinator`, `/aside`, the diff pane) was still open and unmerged, so nothing in it was looked at again.

## Method

One workflow of eight agents: three fuzzers, three readers and two refuters. 47 findings were reported, the refuters kept 38, and one of those was a duplicate. All 37 are fixed. No model was called: there is no API key, and there were no mock providers or fake servers. Child programs in tests are `/bin/false`, `sleep` or a two-line shell script.

The fuzz loops were throwaway and are not in the tree. Seeds are 1 to N unless said.

| Target | Inputs | Result |
|---|---|---|
| Request-line state file | 300,000 mutated states (37,769 parsed) | 338 debug-only overflows, dropped |
| Request line, 100 to 150 threads with real file locks | 7 runs | findings 1 and 2 |
| 100 background shells with long output | 3 rounds | finding 36 |
| Agent cards (`crew.rs`) | 1,463 sizes | no failure |
| Todo list and goal evaluation | 100,000 seeds of 8 calls | one debug-only overflow, not reported |
| `/loop` parsing, scheduler, next run | 300,000 (39,958 accepted) | no panic |
| Group task parsing; planner replies | 60,000 each | no panic |
| Trigger requests over loopback; `scheduled_job` arguments | 4,000 each | no panic |
| Built binary in tmux: `/goal`, `/loop`, `/tasks`, `/agents`, `/todo` | about 30 inputs, one hand-written session | findings on those commands |
| Tree bus, real server and sockets | 1,500 seeds, 35,270 frames | no panic |
| Workspace peer bus, real sockets; damaged `peers.json` | 20,000 frames; 3,000 files | no panic |
| Bus envelopes; agent detail helpers; nested calls | 60,000; 60,000; 3,000 × 600 | no panic |
| Agent rows, agents view, live panel | 804,000 rows; 6,000 views, widths 0 to 200 | no overflow at 34×10 or larger |

## Findings fixed

No finding was high. "Test" says what the regression test covers; "none" means there is no test that fails without the fix.

| # | Severity | Trigger and fault | Fix | Test |
|---|---|---|---|---|
| 1 | medium | 100 agents after "too many requests": only the head of the line could start, leaving slots idle | A key is taken only when those ahead would fill it | `free_slots_are_used_by_all_who_fit_…` |
| 2 | medium | Ctrl+Z on a waiting session stalled every Typo on that provider for up to 10 minutes | An entry that stops asking for 10 s holds nobody | same |
| 3 | low | A process stopped while holding the line's lock hung all requests; Esc did nothing | Bounded, cancellable lock | `a_held_lock_ends_the_wait_…` (hangs without the fix; not run that way) |
| 4 | medium | `subagent` with `read_only: "true"` or `tools: "read"` beside `todo`: the limit was dropped | Arguments are validated on that path | `a_wrongly_typed_argument_…` |
| 5 | medium | `wait_subagent` abort with `id` or an empty id stopped every agent | Refused | `an_abort_that_names_nothing_readable_…` |
| 6 | medium | `workflow_run` with `inputs` as a string ran with the defaults | Refused | `a_wrongly_typed_argument_…` |
| 7 | medium | `cron_update` with `enabled: "false"` left the loop running; `max_runs: -1` meant no limit | Read by type, or refused | same |
| 8 | medium | A follow-up to a finished agent kept a revoked "allow all file changes" | Takes the session's current approval | `a_follow_up_has_only_the_approvals_…` |
| 9 | medium | A saved agent's id in a session file put escape codes on the terminal | Cleaned on load | `a_saved_agents_number_prints_no_control_codes` |
| 10 | medium | Todo titles, loop prompts and goals printed escape codes | Cleaned when stored | `saved_tasks_and_goals_print_no_control_codes` |
| 11 | medium | The live token count hid what an agent was doing at some widths | Shown only where both fit | `the_token_badge_never_takes_the_place_…` |
| 12 | medium | After a reload a background agent had no time or turn limit | Time limit saved and watched; the child holds its turn limit | the saved time limit and the counting rule only |
| 13 | medium | After a reload, a failed agent was reported as completed | The last reply's error decides | none |
| 14 | medium | External-harness agents did not survive a reload and their report was lost | Stopped before the switch, and said so | `a_reload_stops_an_agent_it_cannot_carry_over_…` |
| 15 | medium | A reload lost unread agent messages and the message list | Both carried over | `a_reload_keeps_what_was_told_unread_and_in_use` |
| 16 | medium | A `/loop` tick naming a missing `@file` sat in the input box and stopped every loop | Only typed messages are held | `a_prompt_typo_wrote_is_never_held_…` |
| 17 | medium | After Esc or an error, the next tick restarted a goal's follow-ups | The stop holds until the user writes | `a_stopped_goal_turn_sends_no_follow_ups_…` |
| 18 | medium | A hot reload silently dropped `/goal` | Carried over | the goal's round trip only |
| 19 | medium | `/resume`, `/fork`, `/clone`, `/agent` stopped running agents without saying | Said, as `/new` does | none |
| 20 | low | `/goal --max 100000` announced 100000; the limit is 50 | Says the limit in force | none |
| 21 | low | `/todo done t1` just listed | Usage line | none |
| 22 | low | `/loop` errors did not say what was missing | They do | `a_loop_command_missing_something_says_what` |
| 23 | low | `typo trigger fire --data hi deploy` fired `hi` | Arguments read in order; unknown ones refused | `a_fired_triggers_data_is_not_its_name_…` |
| 24 | low | A nested 1 MB trigger body rendered to about 500 MB | Put in as sent | same |
| 25 | low | An agent role or topic of thousands of characters made the message vanish | Cut to 200 | `a_role_of_any_length_…` (role) |
| 26 | low | Parallel calls of one tool: a child's result marked the wrong call | Matched by call id | none |
| 27 | low | A message could be written before the bus handshake's `auth_ok` | Writer held until then | none (race, never hit) |
| 28 | low | Agents' compaction cost was missing from cost and the spending limit | Counted | none |
| 29 | low | "Stop all" while a background group launched left the later ones running | The launch stops | `stopping_all_during_a_background_group_…` |
| 30 | low | In-process agents (Windows, SDK) ignored `max_turns` and had no time limit | Both enforced | the counting rule only |
| 31 | low | A continued agent's new cost was lost across a reload | Added to what it had spent | `a_follow_up_has_only_…` |
| 32 | low | After a reload no finished agent can be continued, and the error did not say why | The error and docs say so | none |
| 33 | low | After a reload, approvals were refused as "the user denied" | Says nobody can approve | none |
| 34 | low | A reload left a dead peer-bus entry and turned `/peers on` off | Closed and restarted | `a_reload_keeps_…` |
| 35 | low | A reload forgot an agent's session id, allowing two on one file | Saved | same |
| 36 | low | The footer copied all background shell output on each redraw | Copies only running labels | none (speed only) |
| 37 | low | Finished agents were announced again after a reload | Saved | `a_reload_keeps_…` |

The fixes were switched off and the new tests run again: each test named above failed, except where the table says otherwise. For `a_wrongly_typed_argument_…` only its first assertion was seen to fail before the fix, and the goal round trip uses new code.

## Behaviour changes to check

- A hot reload now stops agents running on another program (Codex, Claude Code, OpenCode, ACP).
- A carried-over agent has at least one minute left, even if its time was nearly up. Time it spent waiting in line before the reload counts against it.
- Agent roles and message topics are cut to 200 characters.

## Dropped

- Damaged request-line numbers: needs a hand-edited private file; debug-only overflow.
- Tree bus ending on "too many open files": Typo raises the limit first.
- A bus frame whose writer pauses mid-line, and a slow local client stalling the peer bus: no product writer does this.
- Nested agents cannot ask the user, `/new` discarding loops, killed workflows shown as running: documented behaviour.
- A failed reattached agent dying before writing its result: not reachable as described.

## Seen and left alone

- `/loop 5m /compact` sends the text `/compact` to the model; commands never run from a tick.

## Test suite

`bash scripts/cloud/run.sh bash scripts/test_suite.sh < /dev/null` with all fixes: 59 test programs, 3096 passed, 0 failed, 24 ignored. The ignored tests were not run.

## Not covered

- Anything needing a model: real agent replies, goal continuations, a due tick being answered, a hot reload with live agents, compaction cost, in-process limits.
- The loop that reads a child's events was only read.
- The request line with waiters in separate processes, a real Ctrl+Z, and real clock jumps.
- External harness behaviour when its pipes close.
- Workflow engine and bus internals already covered for 0.1.39.
- Release builds, macOS, Windows.

# Release check: 0.1.46

Branch `claude/release-check-0.1.46`, from `origin/main` at 5c319300 (0.1.46 plus pull request #100). Nothing was released, tagged or merged.

No release has had a report on this pattern yet, so the fuzzing and review covered `git diff freepi-v0.1.45 freepi-v0.1.46 -- src vendor`: `/coordinator`, `/aside` and the diff pane.

**0.1.46 should not be relied on for `/coordinator` or `/aside`.** Coordinator instructions never reach the model, most specialists cannot start, `/reload` restores write and shell access, an untrusted project's profiles apply, and `/aside` or a diff click runs programs named in the repository's git config. The fixes are on this branch only.

## The published copy

- `npm install --prefix <new folder> free-typo-code@0.1.46` installed. `--version` printed `0.1.46`.
- The first-start questions, the provider list, the main screen, `/coordinator` and `/aside` were driven in tmux at 100x30 and 60x18 with no model. The `/coordinator` key hints were cut off at 60 columns (fixed).

## Test suite

- On the tag `freepi-v0.1.46`: 59 test programs, 3066 passed, 0 failed, 24 ignored.
- On this branch with the fixes: 60 test programs, 3097 passed, 0 failed, 24 ignored. The 24 ignored tests were not run.

## Method and counts

One workflow of seven agents (two fuzzers, three readers, two refuters) and one more agent that fixed the aside and diff-pane findings. No model or API key was available, and no mock provider or stub was written.

| Target | Inputs | Result |
| --- | --- | --- |
| `coordinators.json` loading, checking, prompt block, round trip | 60,000 mutated documents | no panic |
| Saving and deleting profiles | 3,000 attempts | no panic |
| Audit reply parsing and applying | 300,000 replies, 3 of 1 to 2.5 MB | no panic |
| Aside settings, transcript summaries, panel | 60,000 mutated pairs | no panic, no over-wide line |
| Aside panel drawing | 3,000 renders, widths 1 to 200 | no panic |
| Diff pane drawing and mouse | 150 files, widths 1 to 200, heights 1 to 60, 20 mouse events each | no panic or overflow |

Seeds were 1 to N in an xorshift generator. The loops were throwaway and none was kept.

60 findings were reported. The refuters dropped 2 and kept 58, many of them the same fault seen by different agents. All kept faults are fixed. Numbers below are the finding numbers of this run.

### Coordinator (commit e68b11c6)

Unit tests are in the module named; "terminal" is `tests/coordinator.rs`, which drives the real program.

| No. | Severity | Trigger | Fix | Test |
| --- | --- | --- | --- | --- |
| 39 | high | Any prompt with a coordinator active: the profile is not in the request | a system section that follows the profile | `the_model_is_told_about_the_profile_until_it_is_turned_off` |
| 40 | high | `subagent(agent: "implementor")` or a custom name: "Unknown subagent role" | the name is consumed once resolved | `a_specialist_call_can_start` |
| 41 | high | Default tools: the coordinator has only `read`; a specialist is refused over `grep` | search tools the user did not turn off are added; a specialist gets only what the session has, and `git_inspect` when read-only | `a_specialist_call_can_start`, `the_coordinator_can_search_…` |
| 43 | high | `/reload`: edit and bash return while the footer says coordinator | the limit is applied again | `reload_keeps_the_restriction` |
| 45 | high | A nested coordinator cannot delegate; specialists cannot message | messaging tools kept, delegation kept where opted in | `a_nested_coordinator_keeps_delegation` |
| 26 | high | A repository with only `.pi/coordinators.json`: applies with no trust question | it counts as a project resource | terminal |
| 0, 27 | high | `/coordinator new default` replaces the saved profile with the starter | the name must be unused | `a_new_profile_cannot_take_a_saved_name` |
| 1, 28, 50 | high | One bad entry drops the file silently; `s` then replaces the user's profile | bad entries are named and skipped, and never saved over | `a_bad_profile_is_reported_skipped_and_never_saved_over`, terminal |
| 3, 29 | high | Unticking the last tool turns every default back on | an empty list means none | `a_mistyped_restriction_is_refused_and_an_empty_tool_list_stays_empty` |
| 2 | medium | `"readOnly": "true"`, `readonly` or `"tools": "read"` gives full access | refused, naming the agent | same |
| 44 | medium | `/agent` mode limited to `read`, then a coordinator: specialists get bash | the mode's list still applies | `an_agent_mode_still_limits_specialists` |
| 46 | medium | `tasks` or `chain` naming a specialist skips its model, tools and instructions | refused with how to call it | `the_coordinator_can_search_and_a_group_call_cannot_skip_a_specialist` |
| 47 | medium | `--model x --coordinator p` uses the profile's model | the flags win | terminal |
| 35, 48 | medium | An unavailable profile model is silently ignored and still named | the model in use is named | terminal (command line only) |
| 49 | medium | `/new`, `/resume`, `/agent` drop the coordinator and keep its model | it is carried over | `a_new_session_keeps_the_coordinator` |
| 34, 42 | medium | `/coordinator default` turns the mode off | `default` is the profile | `default_activates_the_starter_profile_and_off_leaves_it` |
| 33 | medium | Completion rewrites `/coordinator new default` | only the first word completes | `a_coordinator_name_being_typed_is_not_rewritten` |
| 6, 38 | medium | Saving or deleting a project profile reports success and changes nothing | says to edit the file | terminal |
| 7, 15, 30, 31 | medium | Esc on "Save changes?" discards them; `o`, `n`, `d` drop edits unasked | Save, Discard, or Esc to stay | terminal |
| 32 | medium | Esc in Add specialist creates an agent with write and bash | Esc cancels | terminal |
| 14 | medium | A failing sub-step closes the menu and loses edits | the error is shown in the menu | none |
| 17 | medium | The audit cuts findings and rewrites to one line, then applies them | wrapped, scrollable, applied only once seen | `the_audit_shows_findings_and_rewrites_in_full` (wrapping only) |
| 16, 36 | low, medium | Many specialists put the cursor off screen | the list scrolls | `hints_and_long_lists_fit_a_small_terminal` |
| 25, 37 | low | Key hints cut off at 60 columns | they wrap | same, terminal |

The 12 unit tests named above were run with their fixes taken out, and all failed. The terminal test stops at its first step on the published 0.1.46; its later steps were not checked one by one against the old code.

### Aside and diff pane (commits ca4e27c8 to e05ae2d8)

| No. | Severity | Trigger | Fix | Test |
| --- | --- | --- | --- | --- |
| 20, 51 | high | Repo config with `core.fsmonitor` or `diff.external`: `/aside status` or a diff click runs it | the hardened git runner | `the_diff_pane_runs_no_program_from_the_repository_config`, `git_status_runs_no_program_from_the_repository_config` |
| 53 | high | Aside requests are not in cost or the spending limit | counted, stopped at the limit, cancellable | `requests_are_counted_and_stop_at_the_spending_limit`, `an_unchanged_turn_is_not_summarized_again` |
| 4, 10, 52 | medium | The transcript goes to a provider or model the user did not choose | the session's provider only; an unavailable `asideModel` is an error | `a_configured_model_that_is_unavailable_is_named_not_replaced`, `small_models_come_from_the_session_provider_by_whole_name_segments` |
| 11, 56 | medium | A committed file shows as entirely new | "No uncommitted changes." | `the_diff_pane_shows_no_new_file_for_a_committed_one` |
| 21, 59 | medium | A FIFO freezes Typo; large files are cut silently | regular files only, capped, says what is left out | `the_diff_pane_reads_only_regular_files_and_says_what_it_left_out` |
| 12, 54 | medium | Below 80 columns a click opens a pane nobody sees | says to widen | `a_narrow_window_says_why_no_diff_opens` |
| 13 | low | Regular mode says "click for diff" | the preview is back | `a_write_row_without_a_diff_pane_previews_the_file` |
| 5, 18, 55 | medium | A failed question stays at "Thinking..." | the error, wrapped | `a_failed_question_shows_the_whole_error_in_place_of_thinking` |
| 19, 57 | medium | Answers cut after three rows | marked; `/aside show` | `a_long_answer_says_where_the_rest_is` |
| 58 | medium | `/aside off`, `on`, `interval` during a turn are not saved | one handler | `on_off_and_interval_are_saved` |
| 22 | low | Removed lines starting `--` are not counted | headers only before the first hunk | `the_diff_pane_counts_removed_sql_comments` |
| 23 | low | A long relative path cannot open a diff | it links the full path | `a_long_relative_path_keeps_a_link_to_the_whole_file` |
| 24 | low | A scrollbar click beside a Write row toggles the pane | the scrollbar scrolls | `the_scrollbar_beside_a_write_row_does_not_open_the_diff` |

### Dropped

- 8: saving a profile drops keys Typo does not know. Only undocumented keys in the profile being saved.
- 9: the nested-delegation depth check is exponential. It takes a hand-built chain of 14 profiles to notice.

## Not covered

- No model: the audit screen, AI improve, a real specialist spawn, a real aside request, its cost recording and cancellation, and mid-turn behaviour were not run end to end.
- `turn_input.rs` was read but not fuzzed.
- The diff pane still loads on the UI thread, within the git runner's 30-second limit.
- Choosing "Continue" at the spending limit during a turn leaves that turn's aside at the old limit until the next turn.
- macOS and Windows.

# Fuzz round 3: workflows and agents

Branch `cloudy-cloud/68d29c15`. One short turn; no model, no keys.

## What was run

| Target | Inputs |
|---|---|
| `workflows::parse_call` with random mixes of action, name, steps, inputs, resumeRunId, runId, limit, scope (look-alike and zero-width `build`, blank, huge, wrong types, cycles, duplicate and unknown ids, self-dependency) | 200,000 (57,189 accepted); no panic |
| `parse_review` with odd `problems` and `task` values (false, 0, "", {}, 1.5, 2.0, "1", u64::MAX, wrong case verdicts) | 11 by hand; all as documented |
| `WorkflowSpec::from_json` on a chain of 3,000 steps | 1 |
| Mutated run files (field values swapped for wrong types and statuses), loaded, reported and resumed | 20,000 (15,779 parsed, 14,695 resumed); no panic |
| Resume of a run id that does not exist | 1 |

Read, not run: `observe_plan` / `observe_review` (a second successful submission becomes an error, a failed one is ignored), `prepare_run` resume rules, `execute_workflow` wave loop.

## Findings

| # | Severity | Trigger | Where | Fixed | Test |
|---|---|---|---|---|---|
| 1 | high | `workflow` run/save with a long dependency chain (3,000 steps took 15.9 s in a debug build; cost grows with n^3 and there is no step cap): `validate` looked each ancestor up by scanning all steps, and built ancestor sets for steps with no placeholders | `src/workflows.rs` `validate` | yes (map lookup; ancestors only for steps that use `{{steps.…}}`; now 13 ms) | `a_long_chain_of_steps_is_checked_in_a_moment` |
| 2 | low | `resumeRunId` of a run that does not exist left `<id>.lock` in the runs folder for every id tried | `execute_workflow` | yes (`lock_existing_run`) | `resuming_a_run_that_does_not_exist_leaves_no_lock_file` (new function, so it fails to compile on the old code rather than failing an assertion) |

## Dropped

- `{{…}}` inside answers and inputs is not re-expanded (single pass); fine.
- Resuming with changed prompts for a saved name keeps old completed outputs: documented as carrying over by step id.
- Unsaved-step resume with other steps is refused by name digest; fine.

## Not done

- No run of the real binary, no two-process resume race, no stop-at-every-moment test (needs a provider).
- No cap on the number of steps remains; 100,000 steps was not tried. `list_runs` reads every run file.
- `subagent` leftover fields, `/workflow` in interactive.rs, damaged run files not fuzzed this round.

## Push

Pushing to origin was refused (HTTP 403 for the credentials on this machine), so the commits exist only locally.

## Round 2

Repeated the uncovered workflow and agent cases with no provider credentials or sign-in. Seeded generators and temporary test loops were removed after use; permanent regression tests remain.

### What ran

| Target | Inputs / result |
|---|---|
| `execute_workflow` cancellation/state loop with real `SubagentManager` calls and `max_concurrent = 0` | 1,000 calls, seed `0x5ca1ab1e`, 0–3 ms stop delays; every run was terminal on disk, had no running step, released its run lock, and returned to zero active agents |
| `/workflow` input parsing vs. independent first-`=` reference | 50,000 word lists, seed `0x7f312ab9`; no mismatch |
| `/workflow` shell-word parser vs. generated quoted-word reference | 50,000 cases, seed `0x11a52e11`; no mismatch |
| `submit_review` arguments and accepted-result invariants | 50,000 cases, seed `0xa9771e55`; no panic or invalid accepted result |
| `submit_plan` arguments and accepted-result invariants | 50,000 cases, seed `0xc01811ce`; no panic or invalid accepted result |
| Workflow DAG validation vs. independent Kahn reference | 50,000 graphs, seed `0xd06dab1e`; no mismatch |
| Long DAG validation | 100,000 chained steps accepted in 436 ms in the test build |
| Built CLI `workflow status` over malformed/damaged run files | 320 cases, seed `0x3f20a5c1`, plus 900 cases, seed `0x5ca1b1e2`; no signaled process |
| Built CLI `workflow show` with hostile names | 120 names, seed `0x3f20a5c1`; no signaled process |
| Run lock held by one process while a second attempts the same resume lock | One child/parent race; second was refused and lock was available after child exit |
| Repeated successful planner submission event | `a_planner_cannot_submit_two_successful_plans` passed |
| Project workflow symlink save and untrusted project scan | Real temporary filesystem; save refused without changing link target, untrusted workflow stayed hidden |
| Group result size with 100 agents and 16 KiB outputs | Existing `a_large_group_does_not_flood_the_conversation` test passed in the full library suite |
| Locked library suite | 2,349 passed, 15 ignored, 0 failed |

### Findings

| Severity | Exact trigger | Location | Fixed | Regression test |
|---|---|---|---|---|
| high | A workflow or built-in `build` starts a grouped child while `maxSubagents` is `0`. The group-member wait loop could never clear and hung until cancellation. | `src/subagent.rs:3476` | yes; zero is excluded from the wait loop and the launch is refused with the concurrency-limit error | `a_group_launch_with_zero_concurrency_is_refused_instead_of_waiting_forever` |

### Dropped and not run

- The seeded review/plan payloads and review double-submit, missing-submit, wrong-task-number, unknown-task and send-back tests produced no further finding. A direct planner capture test also confirmed a second successful `submit_plan` is rejected; missing planner submission is covered by `planner_result_validation_only_applies_to_captured_planners`.
- The 100,000-step case tested validation only; executing that many steps was not attempted because it would require model-backed agents.
- No authenticated provider was available, so the complete planner/worker/reviewer loop and cancellation while a provider is actively responding were not run. No tmux/PTY session exercised the interactive `/workflow` UI. Cross-platform lock behavior was not tested here.


Lead review: the zero `maxSubagents` fix was left out. Settings already turn `0` into the default of 100, so the wait could not happen.

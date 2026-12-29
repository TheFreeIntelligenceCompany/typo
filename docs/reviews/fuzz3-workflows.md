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

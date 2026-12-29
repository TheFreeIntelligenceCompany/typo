# Release check: 0.1.51

Branch `claude/release-check-0.1.51`, from `origin/main` at 2d41e563 (the `freepi-v0.1.51` tag). Nothing was released, tagged or merged.

**0.1.51 should not be relied on for `/coordinator` or `/aside`.** The 0.1.46 fixes (pull request #101) were never merged, so coordinator instructions still do not reach the model, most specialists cannot start, `/reload` restores write and shell access, an untrusted project's profiles apply, and `/aside` or a diff click can run a program named in the repository's `core.fsmonitor`. This branch carries those fixes, ported to the 0.1.47 coordinator screen, and replaces #101.

**New since 0.1.46:** a file or tool name chosen by the model can write terminal escape sequences (including a clipboard write) through the working line; an image path dropped into a `!` or slash command breaks the command; `/feedback` lets common secret shapes through, cannot be cancelled and is not counted in cost. Fixed on this branch.

## The published copy

- `npm install --prefix <new folder> free-typo-code@0.1.51` installed. `--version` printed `0.1.51`.
- The first-start screens, the main screen, `/coordinator`, `/aside` and `/feedback` were driven in tmux at 100x30 and 60x18 with no model. At 60 columns the `/coordinator` hints were cut off (fixed).

## Test suite

- On the tag `freepi-v0.1.51`: 3078 passed, 24 ignored. One test, `a_piped_prompt_is_not_read_as_the_answer_to_the_fork_question`, failed with the others running and passed alone.
- On this branch: 60 result blocks, 3120 passed, 0 failed, 24 ignored.
- The ignored tests were not run.

## The 0.1.46 findings in 0.1.51

Numbers are those of [release-0.1.46.md](release-0.1.46.md). "Run" means a test or screen showed the fault on the 0.1.51 source.

| Findings | In 0.1.51 | How known |
| --- | --- | --- |
| 1, 2, 3, 26, 28, 29, 33, 34, 35, 39–50 | still present, ported | run |
| 6, 38 | still present, ported | run |
| 25, 37 | still present, fixed in the new layout | run |
| 14 | partly present, ported | code reading |
| 17 | text now wraps; applying unseen rows still present, ported | code reading |
| 13, 18–24, 51, 54, 55, 57, 59 | still or partly present, ported (`diff.external` was already fixed, `core.fsmonitor` was not) | run |
| 4, 5, 10, 52, 53, 58 | still present, ported | code reading; 5 run |
| 12 | partly fixed; message and close on resize ported | message run |
| 7, 11, 15, 30, 31, 32, 56 | already fixed | run |
| 0, 16, 27, 36 | already fixed | code reading |

## New findings (`git diff freepi-v0.1.46 freepi-v0.1.51 -- src vendor`)

One workflow of eight agents: one porting the fixes above, two fuzzers, two readers, two refuters, one fixing. 24 findings were reported. The refuters dropped 3 and kept 21, which are 16 distinct faults. Except where the Test column says otherwise, each test was seen to fail with its fix removed.

| Severity | Trigger | Fix | Test |
| --- | --- | --- | --- |
| high | A `read` path or tool name containing escape sequences reaches the terminal through the working line | controls stripped | `a_tool_name_or_file_name_cannot_write_to_the_terminal` |
| high | An image dropped into `!cp ` or a slash command expands to `[image 1] (/path)`: a syntax error or garbage arguments | expands to the quoted path | `image_chips_reach_commands_as_paths_and_leave_other_text_alone` |
| high | JSON `"password"`, `AWS_SECRET_ACCESS_KEY=`, URL passwords and others pass `/feedback` redaction | more patterns for `/feedback` | `redacts_common_secret_shapes_and_leaves_ordinary_text_alone` |
| medium | Redaction also removes ordinary words such as `skills_loader_test` | a key prefix needs `-` or `_` | same |
| medium | A recalled or pasted `[image 1]` gets the path of an unrelated new image | left alone | `image_chips_reach_commands_as_paths_and_leave_other_text_alone` |
| medium | Hidden thinking is still shown in the live preview | no preview when hidden | `hidden_thinking_is_not_previewed` (the setting's wiring is untested) |
| medium | A long `description` hides the bash command in its header | the description is cut first | response-stats header test |
| medium | `/feedback` shows nothing while it asks the model and Esc does nothing | working line and cancel | `a_feedback_request_shows_the_working_line` (cancel untested) |
| medium | `/feedback` requests skip the cost total and spending limit | counted and checked | `one_shot_requests_are_counted_and_leave_the_output_to_the_answer` (limit check untested) |
| medium | With thinking on, the `/feedback` report is cut off and fails | lowest thinking level the model allows | same |
| medium | A folder-wide recursive remove or mode change above the agent folder passes the credential check (new since 0.1.46) | refused | `removing_a_folder_above_the_agent_folder_stays_refused_however_it_is_named` |
| low | A few shell forms hide the target of such a command from the same check (new since 0.1.46) | every word is read | `a_target_outside_the_segment_of_rm_is_still_read` |
| low | A long file name pushes the time and stop key off the working line | label clipped | `a_long_file_name_leaves_the_time_and_the_stop_key_on_the_line` |
| low | A backslash in a generated skill description makes the skill fail to load | escaped | `a_skill_description_with_backslashes_still_loads` |
| low | A symlinked `.pi` puts a project skill outside the repository | refused | `a_linked_project_folder_is_refused` |
| low | A failed skill draft or write closes `/feedback` and loses the report | returns to the report with the error | none: needs a model |

The two permission rows: the cloud instructions say not to test ways around the protection of saved keys, and the fuzzing brief for this run nevertheless had one agent probe the classifier for destructive commands, which reached that check. Only classification was called; no removal command was run and no key file was read. Both fixes only make the check stricter. They are in their own commit (138cd046), so it can be judged or dropped separately.

Dropped: pasted log text containing `[image N]` (same cause as the recalled-chip fault); a pasted bare image file name becoming a chip (intended); undecodable thumbnails decoded again on each redraw (under 1 ms).

## Fuzzing

Seeded xorshift loops on the real code, all throwaway.

| Target | Inputs |
| --- | --- |
| Image chips: paste, quoting, cursor, deletion, drawing at widths 1 to 200 | seeds 1–4000 |
| Working line, thinking preview, tool labels | seeds 1–20,000 |
| Footer | 30,000 renders |
| Subagent row and panel | 20,000 renders |
| `/feedback` reply parsing, names, digest, redaction | seeds 1–200,000 |
| Permission classification | about 110 command templates, hand-listed, compared with 0.1.46 |

No panic or over-wide line was seen beyond the findings.

## Not covered

- No model or key: the coordinator audit and AI improve, a real specialist spawn, a real aside request, and every live part of `/feedback` and of a turn's thinking and tool rows.
- Redaction goes by shape and can still miss a secret.
- A recalled prompt's chip may show the newer image's thumbnail, though the text sent is right (read, not run).
- Undo, yank and history through the real key loop, the external editor, PowerShell classification.
- `coordinators.json` loading was not fuzzed again.
- macOS and Windows.

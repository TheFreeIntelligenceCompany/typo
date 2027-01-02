# Release check: 0.1.58

Branch `claude/release-check-0.1.58`, from `origin/main` at 3a868c3b (0.1.64). Nothing was released, tagged or
merged.

**0.1.59 to 0.1.64 were never published.** All six `distribution` runs failed in `cargo test`, so GitHub and npm
still serve 0.1.58. This branch fixes part of that. The other part needs a decision (next section).

**In the published 0.1.58:** two ways for a subagent's command to get past the coordinator's fixed rules, one of
them able to overwrite any file. Both are fixed here.

## Needs a decision: model calls nobody asked for (0.1.62 on, not published)

An interactive session now calls a model by itself to write the composer's session title and the agent summaries
in `/panel` (`register_fast_context`, `session_headline_for`, `subagent_summary_for` in `src/aside.rs`).

- These calls break 7 tests in `tests/terminal.rs`, which count the requests a session sends. With only
  `register_fast_context` stubbed out, all 73 tests in that file pass on this branch. The stub is not committed.
- From reading the code, not run with a real provider: the model is picked by name (`haiku`, `flash`, `mini`, ...)
  from the active provider first and then from **any** signed-in provider, so session text can go to a provider
  the user did not choose. The calls are not added to the cost and do not check the spending limit. A failure
  says nothing. The only filter on the text is `redact_text`.

**Do not make the tests pass by expecting the extra requests** without deciding this first. The choices are to
make it opt-in, to use only the session's own model and count the cost, or to drop it.

## The published copy

- `npm install --prefix <new folder> free-typo-code@0.1.58` installed. `--version` printed `0.1.58`.
- In tmux at 100x30 and 60x18, with no model: the first-start screens, `/coordinator`, `/provider`, `/aside` and
  `/permissions` drew correctly. At 60 columns `/coordinator` drops `s save` from its hints, as reported before.
- `typo timp setup --help` printed usage only.

## Test suite

- Tag `freepi-v0.1.58`: 3461 passed, 1 test failed (also alone), 25 ignored. The failure,
  `a_large_undo_ends_complete_or_with_everything_as_it_was`, was the test's own: it reset a folder to `0755` where
  the umask had made it `0775`. Fixed here.
- This branch: 3467 passed, 7 failed, 25 ignored. The 7 are the ones above.
- The ignored tests were not run.

## Why the release builds failed, and what was fixed

| Failure on `main` | Cause | Here |
| --- | --- | --- |
| `modify_other_keys_printable_decoding_reaches_the_prompt` | **A crash**: `concise_headline` cut the prompt at a byte position, so many non-ASCII prompts (Chinese, Japanese) panicked Typo | fixed, `concise_headline_takes_a_prompt_in_any_script`, seen to fail |
| title, SGR mouse and two agent-pane tests | the tests still expected behaviour from before 0.1.59-0.1.64 | tests updated |
| 7 other tests in `tests/terminal.rs` | the model calls above | **not fixed** |

The Windows job failed too; only the unit tests it shares with the others were matched to a cause.

## Findings (`git diff freepi-v0.1.55 freepi-v0.1.58 -- src vendor`)

One workflow of eight agents: two fuzzers, two readers, two refuters, two fixers. 8 findings were reported, the
refuters kept 6 and dropped 2 (a duplicate, and documented behaviour). All 6 are fixed, and each test was seen to
fail without its fix. No model was called.

| # | Severity | Trigger and fault | Fix | Test |
| --- | --- | --- | --- | --- |
| 1 | high | `git log --pretty --output=<file>` passed the coordinator's rules and overwrites any file; `git show --pretty HEAD:.env` prints a tracked secret | `--pretty`/`--format` only with `=` | `a_word_git_reads_for_itself_...` |
| 2 | high | `cargo build -p --manifest-path=<elsewhere> -p o` passed the rules and builds another project; same with `--config`, `--target-dir` | a value starting with `-` is not taken as a value | `a_word_cargo_reads_for_itself_...` |
| 3 | medium | `deny` rules and hooks naming `workflow_run` and friends stopped matching after the merge into `workflow` | old names match again, for deny, ask and hooks | `rules_for_the_old_workflow_tools_...`, `a_matcher_for_an_old_workflow_tool_...` |
| 4 | medium | `/provider remove openai-codex` with two accounts removed one, said the provider was removed, and moved the chat to the other | removes all, and says how many first | `tests/provider_remove.rs` |
| 5 | low | `git diff --cached --check --stat` printed lines of a tracked hidden file | goes to the user | `git_does_not_print_tracked_hidden_files` |
| 6 | low | Damaged `accounts.json`: a whole Claude sign-in ran, then failed, leaving a folder Typo cannot find | said before the sign-in | `a_damaged_accounts_file_is_said_before_...` |

Findings 1 and 2 still need the coordinator model to answer "allow"; no model was run. Findings 1 to 5 are also in
the code of `freepi-v0.1.58`; 6 was not checked against the tag.

## Behaviour changes to check

- A separate option value that starts with `-` (unless a digit follows) now goes to the user.
- `/provider remove openai-codex` signs out every Codex account.

## Fuzzing

Throwaway seeded loops on `main` (0.1.64). No panic or hang in any of them.

| Target | Inputs |
| --- | --- |
| Permission classification (commands classified, never run) | 195,722 |
| Coordinator replies, shell words, workflow calls and specs | 2,170,170 |
| Shell output capture with split reads | 3,540,000 |
| Undo with real Git, random file operations | 400 seeds per setup |
| Account records; session loading; compaction | 200,000; 196,000; 100,000 |
| Editor layout and footer; transcript and markdown | 200,000; 23,000 |
| Built program in tmux, random keys, pastes, resizes | 4 runs of 1,500 |

## Left open

- **PR #172 (the 0.1.55 check's fixes) is still not merged**, and is not carried here. A fuzzer saw the document
  panel still print raw escape codes on `main`, one of its findings.
- `a_killed_undo_is_told_and_taken_back_whole`: in the parallel fuzz run, one or two seeds reported that a killed
  undo was not reported. Alone it did not fail. Not confirmed either way.
- `a_folder_without_git_is_saved_privately_and_restored` failed once in a fixer's run and passed alone.

## Not covered

- Anything needing a model or a sign-in: coordinator replies, reviews, workflow runs, real accounts and balances.
- `claude_code.rs` process handling, `oauth_http.rs`, `balance.rs` and `plan_usage.rs` parsing beyond reading.
- The 0.1.59 to 0.1.64 changes were looked at only where a test failed. They have not been reviewed.
- macOS and Windows.

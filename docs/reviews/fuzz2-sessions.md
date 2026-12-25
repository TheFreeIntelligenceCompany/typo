# Second fuzz and review: sessions (0.1.41)

Branch `claude/fuzz2-sessions`, from `origin/main` at `9a4e1bb3`. Nothing was released, merged or tagged, and no pull request was opened.

Eight agents in one workflow: five finders (undo, session store, messages from other processes, a read of `lib.rs`/`rpc.rs`/permissions, last round's fixes) and three refuters. The refuters kept 23 of 28 findings; two of the 23 were the same bug. **All 22 distinct defects are fixed.**

## What was fuzzed

Counts are the ones each agent reported.

| Target | Inputs | Result |
| --- | --- | --- |
| Undo round trips against an independent walk of the tree (Git and private repository) | Seeds 1-2199, the check tightened between runs; how many reached a restore was not counted | No first restore changed a file it did not name; the findings below |
| Undo on a full 4 MB tmpfs, and killed during checkpoint writes | 94 SIGKILLs | One stale-lock and one rollback finding |
| Random switch, new, clone, fork, rename, bash, export and restart over RPC against a model | 60 steps each, seeds 1-24, 100-499, 1000-1699 | No lost entries, orphans or duplicate ids |
| Full disk, and SIGKILL during writes | 40 seeds on a 128k tmpfs; 120 kill seeds | No broken lines. No partial line was produced, so partial writes were not exercised by the kills |
| Sessions of 50,000 entries, extreme timestamps | linear and branched, debug build | Load 1.3-2.3 s, peak 644 MB; no crash from timestamps |
| Transcript search and overlay | 150,000 inputs, twice | No panic |
| `typo trigger serve` | 3,000 damaged requests | Only 400/401/404/405/413; the listener stayed up |
| Tree and workspace bus sockets | 3,000 damaged streams; 400 connect races | Both buses still delivered |
| Images, meshes, streamed JSON arguments | 150,000, 60,000, 400,000 | No hang; one overflow inside `image` 0.24.9 (below) |
| `typo dream`, RPC session switches | 3,000 runs; 120 sequences of 40 commands | No panic or lost response |
| Workflow templates, ANSI stripping in chunks | 200,000 each | No failures |

No fuzz loop was kept. The regression tests are the only additions.

## Findings and fixes

Each test was run against the old code and failed there, except where noted.

| # | Trigger | Fix | Test |
| --- | --- | --- | --- |
| 1 | `/resume` into another folder kept the old permission mode, so a project that says read-only ran freely | The new folder's stricter mode applies | `another_folders_restriction_and_the_approvals_survive_a_replaced_session` |
| 2 | "Allow all ... until you exit" was dropped by `/new`, `/resume`, `/fork`, `/clone`, `/agent` | Carried over | same test |
| 3 | Reopening the current session through a symlink, with a command or agent result pending: every later save failed | Paths are compared as files | `a_session_reopened_through_a_link_takes_in_what_was_appended_meanwhile` (covers the session check; the two callers have no test) |
| 4 | A session without its last newline, on a file that cannot be written, did not open | The early write may fail | `a_file_that_cannot_be_written_still_opens_when_its_last_newline_is_missing` (shows the fault only when not root) |
| 5 | A message to an agent that had left was "delivered" and never read | Only a starting peer is waited for | `a_message_to_an_agent_that_left_is_not_reported_delivered` |
| 6 | One session open twice: one instance refused as a replay for good | Each instance signs with its own node id | `a_session_open_twice_can_send_from_both` |
| 7 | A slow or suspended peer: "peer not found", then the message arrived | "Sent but not confirmed" | `an_unanswered_send_is_not_called_a_missing_peer` |
| 8 | A stale checkpoint ref lock (killed Git): no checkpoint saved again in that session | The next number is used | `a_stale_ref_lock_does_not_stop_later_checkpoints` |
| 9 | Every checkpoint of a session damaged: none saved again | An empty list, not an error, unless Git timed out | `checkpoints_go_on_when_every_saved_one_is_damaged` |
| 10 | `core.filemode=false` and an executable file: `/undo` always refused | The bit is read from disk | `an_executable_bit_git_ignores_does_not_stop_undo` |
| 11 | Full disk: the rollback stopped at its first failure | Reverse order, and on past a failure | `putting_files_back_goes_on_past_one_that_fails` (the order itself has no test) |
| 12 | A file ignored by `core.excludesFile` was saved and removed by `/undo` | The setting is passed to the checkpoint commands | `a_globally_ignored_file_is_left_alone` |
| 13 | `/undo back` left a file restored where a tracked link had been | Only a link that is there counts as kept | `undo_back_removes_a_file_restored_where_a_tracked_link_was` |
| 14 | `/undo back` said files matched when the restored file was ignored | The recovery commit records what undo created | `undo_back_removes_a_restored_file_that_is_ignored` |
| 15 | A new file the turn also ignored was left without being named | Named | `a_file_the_undone_ignore_rule_uncovers_is_named` |
| 16 | "Restore only d" after `d` became a folder always failed | The removals it needs are kept | `restoring_one_file_clears_the_folder_that_took_its_place` |
| 17 | An ignored file under a path Git tracks as a file: every restore refused | Left alone | `an_ignored_file_under_a_tracked_file_path_is_left_alone` |
| 18 | RPC after `new_session` and the like: the peer bus, `abort` and agent commands stayed with the old session | The new manager is taken up | `after_new_session_the_peer_bus_speaks_for_the_new_one` |
| 19 | Idle checkpoints doubled their backslashes until the history was gone | A carried checkpoint is not escaped again | `a_checkpoint_carried_forward_is_not_escaped_again` |
| 20 | `mode: read_only # note` in an agent file: "not found", no reason | Comments are cut; the reason is shown | `a_comment_after_a_value_is_not_part_of_it` (the message has no test) |
| 21 | HTML export of a few thousand entries opened empty | No recursion in the viewer; 12,000 entries also rendered in headless Chromium | `the_viewer_builds_the_tree_of_a_long_conversation` (does nothing without `node`) |
| 22 | `/reload-app` dropped `/loop` and `cron_*` jobs; also seen kept after the fix in tmux | Carried in the handoff | `scheduled_jobs_cross_a_hot_restart` (new code, so it could not run against the old) |

## Rejected

- Undo over a partly damaged object for the current content: needs that one blob half written; an empty object is refused before anything changes.
- Restored files get 644/755 unless they were private: documented.
- Killed checkpoints leave `typo-index-*` folders in the temp folder: only after SIGKILL or a crash, mode 0700.
- A session file with no messages gains an entry at each open: the product does not write such files.
- A one-byte-a-second connection stalls the workspace bus: needs a hostile process of the same user.

## Seen and not fixed

- `image` 0.24.9 overflows on a damaged WebP in debug builds (dependency).
- `footer.rs` overflows in debug builds with usage counts near `u64::MAX` in a session file.
- Read only: `/goal` is probably also lost at a hot restart; a `/loop` stalls after a backward clock step; two processes on one session can write the same checkpoint number; RPC `fork`/`clone` do not copy unread agent results as the terminal does; `handle_uds_client` can send a delivery before `auth_ok`.

## One rule broken

The messages agent's first five `typo trigger` runs inherited the container's `AWS_*` variables, so the started run sent requests to Amazon Bedrock, which refused the token. The agent unset them for later runs. The brief forbids sending fuzz traffic outside.

## Test run

`cargo test --locked --no-fail-fast`, as root in a network-restricted container: the branch ran 2,852 passing and 141 failing tests. An untouched `origin/main` failed 140 of the same names. They were not diagnosed; some tried to reach `pi.dev`, which the network policy refused, and some permission tests are passed through by root. So those suites say little about these changes. The one failure only on the branch, `extension_tree_navigation_updates_rpc_leaf`, timed out once waiting for a frame in the full run; it then passed 8 times alone and in 3 runs of all of `tests/rpc.rs`. The test for row 4 and the checkpoint module's tests were also run as an unprivileged user.

## Not covered

- Anything needing a model reply: the real approval dialog, live idle compaction and cache warming, live agents and messages between them, compaction.
- `permissions.rs` beyond mode, grants and the dialog (not the shell, credential and path checks); `rpc/output.rs`.
- `/upload`, `/share`, clipboard reading, audio and video, `/import`, events output modes.
- Killed during a restore, power loss, `ulimit -f`, a read-only file system for undo, submodules in the random undo runs, two processes checkpointing at once.
- macOS, Windows, release builds.

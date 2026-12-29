# Fuzz round 3: permissions

Scope: `src/permissions.rs` (`evaluate_as`, `only_reads`), `src/subagent/answer*.rs` (the coordinator's shell
allow-list), `agent.rs` `decide_tool_permission` / `prepare_tool_call`, hook `updatedInput` order.
Method: reading, then hand-built probe tests that call the real `must_ask_user` / `evaluate_*` on a real git
repository (about 190 commands/calls in four probe runs: `.env`, `.ssh`, links, hidden-file reads, git/cargo/option
variants, tool-name collisions). No random generator was run; probes were deleted before commit.

## Findings

| # | Severity | Trigger | Where | Status | Test |
|---|----------|---------|-------|--------|------|
| 1 | medium | An extension, SDK or MCP tool named `read`, `grep`, `ls`, `find`, `todo`, `bg_output`, `git_inspect`… got `Allow "read-only-tool"` with no question in `ask`/`auto`, and ran in `read-only` mode. Only `workflow` was treated as foreign. | `permissions.rs` `only_reads`; `agent.rs` `decide_tool_permission` | fixed | `a_foreign_tool_named_like_a_read_only_tool_is_not_read_only` (failed before: `read` was Allow) |
| 2 | low | `git grep -n SECRET .` (also `-- .`, a folder, `HEAD`) was answerable by the coordinator and reads tracked `.env` / `.github/…`, while `cat .env` and `git grep x` (no files) are refused "so hidden files are not read". | `answer/shell.rs` `git_problem` | fixed | `git_grep_does_not_read_tracked_hidden_files` (failed before at `git grep -n SECRET .`) |

Caveat on #2: the built-in `grep` tool already reads `.env` in the project without any question (probed), so this
only makes the shell path as strict as its documented intent.

## Not fixed, noted

- `git diff --cached`, `git log -p`, `git show` with no path print tracked hidden files too (coordinator answers them). Inherent to the commands; needs a design decision.
- `cargo fmt` (without `--check`) is on the coordinator's list and rewrites sources, `build.rs` included. Low; documented list says `fmt`.
- Push of these commits failed here (HTTP 403 for the sandbox's GitHub user), so the commits exist only locally on `cloudy-cloud/1ef67fef`.

## Dropped

- Hook `updatedInput` after PreToolUse: permission is evaluated after the rewrite, and an extension `tool_call` rewrite is re-checked. Fine.
- Shell lexer probes (`$`, backticks, `;`, `>`, globs, `=word`, `||`, `&`, control and bidi characters, `cd` elsewhere, `git -c`, `--output`, `--no-index`, `find -exec`, `cargo --fix/--open`): all went to the user.

## Not reached

Random-generated commands; `deny`/`ask` glob rules with unicode; `/private` and trailing-dot paths on macOS/Windows;
the classifier path in `auto`; question text with very long or many lines in the TUI; `subagent/ask.rs`.

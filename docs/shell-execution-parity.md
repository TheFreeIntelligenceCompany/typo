# Shell execution parity (assignment B5)

Case-level mapping from the pinned Pi 1.0.0 upstream shell tests to Rust
evidence in this worktree. Reference: `/tmp/pi-v100-tag-current` (upstream
source), official binary `/tmp/pi-v100-darwin-reference/pi/pi`. Every row was
checked by reading the upstream case and the named Rust code/test; rows marked
DIFF were also run against both executables (RPC `bash` commands, identical
isolated agent dirs, outputs compared after normalizing temp paths).

## Upstream `packages/coding-agent/test/tools.test.ts` — `bash tool`

| Upstream case | Rust evidence |
| --- | --- |
| should execute simple commands | [events.rs](../tests/events.rs) tool fixtures; [rpc.rs](../tests/rpc.rs) `rpc_bash_combines_streams_and_records_the_exit_code` (DIFF: stdout+stderr combined, exit 7) |
| should report non-zero exit codes as error results with structured content | [events.rs](../tests/events.rs) `bash_failure_returns_exit_status_full_output_and_display_truncation` (exit 7, `structuredContent.exit_code`, `wall_time_seconds`); empty output yields `(no output)` via `display_tool_output` in [shell.rs](../src/shell.rs) |
| should return up to 1 MiB of output in structured content | [events.rs](../tests/events.rs) `bash_failure_…` (2002 lines, structured output equals full file); [shell.rs](../src/shell.rs) `tool_snapshot_separates_display_and_structured_output_limits` (omission marker past 1 MiB) |
| should map signal-killed commands to 128 plus the signal number | [rpc.rs](../tests/rpc.rs) `shell_signal_status_reaches_rpc_history_and_model_tools` (TERM 143, KILL 137, partial output, tool + history) |
| should report signal-killed commands as errors while preserving partial output | same test (tool result `partial\n\nCommand exited with code 143`) |
| should reject a null exit code from custom operations | TS-only API shape (custom `BashOperations`); the Rust message exists in [shell.rs](../src/shell.rs) `tool_with_output_updates` (“Command terminated without an exit code”) and is unreachable from local execution, which always yields a code or a cancellation |
| should respect timeout | [events.rs](../tests/events.rs) `bash_tool_timeout_kills_the_command_and_reports_partial_output`; [shell.rs](../src/shell.rs) `tool_timeout_reports_partial_output` |
| should include full output path for truncated timeout and abort errors | [shell.rs](../src/shell.rs) `tool_truncated_timeout_and_abort_keep_the_full_output_footer` (file holds all 3000 lines in both cases) |
| should throw error when cwd does not exist | [shell.rs](../src/shell.rs) `bash_reports_a_missing_working_directory` (both `run` and the `bash` tool; message `Working directory does not exist: …\nCannot execute bash commands.`) |
| should handle process spawn errors | [rpc.rs](../tests/rpc.rs) `rpc_reports_missing_custom_shell_and_keeps_the_session_available`; the mocked-config ENOENT text itself is a Node spawn artifact (see Remaining gaps) |
| should pass shellPath through to shell resolution | [rpc.rs](../tests/rpc.rs) `configured_shell_and_prefix_apply_to_rpc_and_model_tool_calls` (`~/custom shell`); the `getShellConfig` spy assertion is TS-internal |
| should send commands over stdin when shell resolution requires it | [shell.rs](../src/shell.rs) `only_legacy_wsl_launchers_receive_shell_commands_on_stdin`; stdin write path is `#[cfg(windows)]` in `run_command` |
| should resolve legacy WSL bash.exe to stdin command transport | same unit test (path predicate mirrors `isLegacyWslBashPath`) |
| should prepend command prefix / include output from both / work without prefix | [rpc.rs](../tests/rpc.rs) `configured_shell_and_prefix_apply_to_rpc_and_model_tool_calls`, `rpc_user_bash_hooks_select_local_results_or_custom_operations` |
| should coalesce streaming updates for chatty output | [events.rs](../tests/events.rs) `bash_tool_streams_cumulative_output_before_completion` (initial empty update, cumulative snapshots, 100 ms throttle in [shell.rs](../src/shell.rs)) |
| should not count a trailing newline as an extra truncated bash output line | [events.rs](../tests/events.rs) `bash_failure_…` (`[Showing lines 3-2002 of 2002…]`, `outputLines: 2000`); [shell.rs](../src/shell.rs) `line_limit_ignores_final_newline_and_spools_complete_output` |
| should decode UTF-8 characters split across output chunks | [shell.rs](../src/shell.rs) `decodes_character_and_escape_sequences_across_reads`, `shell_output_strips_split_initial_bom_and_only_tools_flush_incomplete_utf8`; [rpc.rs](../tests/rpc.rs) `rpc_bash_decodes_utf8_like_pi` |
| should expose local bash operations for extension reuse | TS SDK surface; observable equivalent is extension-supplied operations in [rpc.rs](../tests/rpc.rs) `rpc_user_bash_hooks_select_local_results_or_custom_operations` (script/cwd/env asserted by the fixture) |
| should preserve executeBash sanitization when using local bash operations | same RPC test (split `ré` bytes sanitized to `ré`); sanitization lives in `capture` for non-tool output in [shell.rs](../src/shell.rs) |
| should persist full output when truncation happens by line count only (tool and executeBash) | [events.rs](../tests/events.rs) `bash_failure_…`; [rpc.rs](../tests/rpc.rs) `rpc_bash_spills_large_raw_output_even_when_sanitized_output_fits` (DIFF) |

## Other upstream shell files

| Upstream file/case | Rust evidence |
| --- | --- |
| `tools.test.ts` tool cwd resolution: bash uses ctx.cwd | Session cwd drives `Settings.cwd`; [rpc.rs](../tests/rpc.rs) `switched_session_uses_its_workspace_for_tools_and_keeps_its_session_directory` |
| `powershell-tool.test.ts`: process-local execution policy bypass | [shell.rs](../src/shell.rs) `powershell_command_transport` (exact `POWERSHELL_ARGS`, UTF-8 prefix) |
| `powershell-tool.test.ts`: executes PowerShell with UTF-8 output (win32 only) | Native Windows only — see Remaining gaps; non-Windows error parity in [resources.rs](../tests/resources.rs) `powershell_is_opt_in_and_reports_the_windows_requirement` |
| `bash-close-hang-windows.test.ts`: resolve after shell exit with inherited stdio open (win32) | Unix equivalents: [rpc.rs](../tests/rpc.rs) `rpc_bash_releases_idle_pipes_held_by_descendants`, `rpc_bash_releases_quiet_descendants_and_drops_output_after_the_grace`; Windows job-object unit test `windows_job_can_cancel_after_shell_exit_and_keeps_background_jobs_on_success` in [shell.rs](../src/shell.rs) |
| `suite/regressions/5303-bash-output-truncation.test.ts`: post-exit output captured while writing, released when quiet | [rpc.rs](../tests/rpc.rs) `rpc_bash_captures_output_written_by_descendants_after_shell_exit`, `rpc_bash_releases_quiet_descendants_and_drops_output_after_the_grace`; [output_pipe.rs](../src/shell/output_pipe.rs) idle-grace unit tests. Fake-timer child stub is TS-internal; the observable behavior is what the RPC tests assert (DIFF against official binary) |
| `suite/regressions/5208-late-bash-output.test.ts`: ignore output callbacks after resolve | Observable equivalent: late descendant output dropped in `rpc_bash_releases_quiet_descendants_and_drops_output_after_the_grace` (DIFF) |
| `suite/regressions/9068-user-bash-fail-closed.test.ts`: user_bash handler throw/empty result fails closed | [rpc.rs](../tests/rpc.rs) `rpc_user_bash_hooks_select_local_results_or_custom_operations` (`extension_error`, no local execution) |
| `suite/regressions/6596-taskkill-enoent.test.ts`: System32 taskkill, consumed spawn error | Windows calls System32 `taskkill.exe /F /T` for the live shell before terminating its job. The job also tracks descendants after the root exits. [Native ConPTY comparison](https://github.com/dennisonbertram/pi-port/actions/runs/46082318798) |
| `suite/regressions/5724-sigterm-signal-exit.test.ts`, `bash-execution-width.test.ts` | Interactive terminal/signals scope (assignment B18), not shell execution; not claimed here |

## Behavior dimensions checked by differential probe (official Pi vs Rust, RPC `bash`)

stdout/stderr combining and order, CR stripping, ANSI stripping, binary-byte
sanitization, signal exit codes (143/137), session cwd, environment
passthrough, parent `PI_MODEL` inheritance for user bash, agent `bin/`
prepended to `PATH`, empty output, 3000-line truncation with full-output
file, quiet/ticking/late detached descendants, custom `shellPath`,
`shellCommandPrefix`, missing custom shell error, abort with partial
output, detached descendant surviving normal completion, 60 KB single-line
truncation. All matched; Pi’s full-output file is flushed asynchronously
(its own tests poll for it), while Rust flushes before responding.

## Remaining gaps

- The native ConPTY comparison confirmed that Escape terminates an actual shell child on both CLIs. Physical Windows terminal interaction still awaits a manual check. [ConPTY report and raw logs](https://github.com/dennisonbertram/pi-port/actions/runs/46082318798)
- Print/JSON-mode `SIGTERM`/`SIGHUP` tracked-child cleanup: RPC mode aborts
  running shells and exits 128+signal ([rpc.rs](../tests/rpc.rs)
  `termination_signals_clean_up_rpc_children_and_run_shutdown_hooks`);
  print/JSON modes install no signal handler, so a shell child can outlive a
  killed parent. This overlaps assignment B18 (terminal and process
  signals) and is not fixed here.
- Spawn-failure error text: Rust reports the OS error (`No such file or
  directory (os error 2)`) where Node reports `ENOENT: … spawn …`. Only
  reachable when a resolved shell vanishes between resolution and spawn;
  configured missing shells produce Pi’s exact `Custom shell path not
  found:` message.
- Shell fallback when `/bin/bash` is absent (`which bash`, then `sh`)
  mirrors upstream in `Settings::executable` but is not exercised on this
  host, where `/bin/bash` exists.

# Terminal and process signals (B18) — upstream case mapping

Target: Pi 1.0.0 (`/tmp/pi-v100-tag-current`, official binary
`/tmp/pi-v100-darwin-reference/pi/pi`). Observable behavior only; TypeScript
internals with no wire/PTY surface are not claimed.

| Upstream case | Rust / executable evidence |
| --- | --- |
| `packages/coding-agent/test/suite/regressions/5724-sigterm-signal-exit.test.ts` — SIGTERM/SIGHUP handlers stay registered until async cleanup (`dispose` → `drainInput` → `stop`) finishes, because `signal-exit` re-sends when no other listener remains | Interactive mode now installs a `signal-hook` SIGTERM/SIGHUP thread in [src/terminal.rs](../src/terminal.rs) (`install_signal_handler`) from [src/interactive.rs](../src/interactive.rs): first signal records `process_signal`, aborts the current `Cancellation`, the editor surfaces EOF, `session_shutdown` (`dispose` equivalent) runs before `drop(editor)` restores the terminal, exit 0. Rust PTY regression: [tests/fixtures/terminal_signals.py](../tests/fixtures/terminal_signals.py) via `terminal_signals_restore_the_terminal_and_reap_shell_children`. Differential: [tests/reference/terminal-signals.py](../tests/reference/terminal-signals.py). The TS `signal-exit` re-send mechanism itself has no Rust counterpart (N/A); the observable contract (hook runs, terminal restored, no raw-mode leak) is what is asserted. |
| `packages/coding-agent/src/modes/interactive/interactive-mode.ts` `registerSignalHandlers` + `shutdown({fromSignal})` — SIGTERM/SIGHUP kill tracked detached children, dispose before terminal restore, exit 0, no resume hint | Same Rust path as above; resume hint and fullscreen exit transcript are suppressed when `process_signal() != 0`. In-flight shell/provider children are aborted through the shared `Cancellation` (process-group kill in shell, tracked transport kill in provider). |
| `packages/coding-agent/src/modes/rpc/rpc-mode.ts` signal handlers — SIGTERM skips stdout flush, SIGHUP flushes after disposal, exits 143/129 | Already implemented in [src/rpc.rs](../src/rpc.rs) + [src/rpc/output.rs](../src/rpc/output.rs); regressions `termination_signals_clean_up_rpc_children_and_run_shutdown_hooks` (143/129, shutdown hook, shell child reaped) and `signals_run_shutdown_while_a_history_response_has_no_reader` in [tests/rpc.rs](../tests/rpc.rs). Not changed by B18. |
| `packages/coding-agent/src/modes/print-mode.ts` signal handlers — dispose, exit 143/129 | Print/JSON mode in [src/main.rs](../src/main.rs) now installs the same handler, aborts in-flight prompts, emits `session_shutdown`, then exits `128 + signal`. No PTY; verified by code path plus the interactive/RPC signal regressions (no separate executable print-signal fixture yet — see gaps). |
| Interactive Ctrl+C (raw mode, `-isig` off): byte `0x03` → first press clears the draft, a pair within 500 ms exits (`CustomEditor`/`app.interrupt`) | [src/editor.rs](../src/editor.rs) `Key::Interrupt` handling; PTY coverage in [tests/fixtures/editor.py](../tests/fixtures/editor.py) and the Ctrl+C section of [tests/fixtures/terminal_signals.py](../tests/fixtures/terminal_signals.py). Selector Ctrl+C maps to `Key::Cancel`/`Interrupt` per mode in [src/terminal.rs](../src/terminal.rs) `control_key`. |
| User shell cancellation | With the default keys, Ctrl+C left the running shell child alive in both executables. Escape cancelled it and reaped the child. The PTY comparison checks both observations ([tests/reference/terminal-signals.py](../tests/reference/terminal-signals.py)). Interactive-mode `!` cancellation (both editor modes, regular and fullscreen) is covered by [tests/fixtures/user_bash.py](../tests/fixtures/user_bash.py): the held child is released after the cancel so a missed process-group kill is visible, and the differential [tests/reference/user-bash-cancel.py](../tests/reference/user-bash-cancel.py) compares the `bashExecution` result of both binaries. See [User-shell interrupt ordering](#user-shell-interrupt-ordering). |
| Shell abort/timeout kills the whole process tree (`killProcessTree`: `kill(-pid, SIGKILL)` on Unix, `taskkill /F /T` on Windows; `waitForChildProcess` 100 ms post-exit idle grace) | [src/shell.rs](../src/shell.rs) spawns in a new process group and group-kills on abort/timeout; Windows uses the shell Job Object then `taskkill /F /T`. [src/shell/output_pipe.rs](../src/shell/output_pipe.rs) implements the same 100 ms idle grace (`output_extends_the_idle_deadline_after_exit`, `a_quiet_pipe_gets_a_full_grace_period_after_exit`). |
| Resize (SIGWINCH / `onResize`) re-renders with the caret preserved; no keypress needed | Terminal polls dimensions in `wait_key`/`read_key` and returns `Key::Resize`; editor viewport reloads the transcript. PTY coverage: resize section of [tests/fixtures/editor.py](../tests/fixtures/editor.py) (caret moves `\r\x1b[25C` → `\r\x1b[5C` at 13 columns) and [tests/fixtures/terminal_signals.py](../tests/fixtures/terminal_signals.py). Polling instead of a SIGWINCH handler is an implementation difference with the same observable outcome. |
| Bracketed paste (`ESC[200~`…`ESC[201~`): multiline paste is one editor action, shown as `[paste #N chars]`, control bytes inside a paste do not interrupt, trailing typeahead after a nested picker is preserved | [src/terminal.rs](../src/terminal.rs) `paste_bytes`/`normalize_paste`, `BashInput` paste tracking; extensive PTY cases in [tests/fixtures/editor.py](../tests/fixtures/editor.py) and paste sections of [tests/fixtures/user_bash.py](../tests/fixtures/user_bash.py) / [tests/fixtures/terminal_signals.py](../tests/fixtures/terminal_signals.py). |
| Raw-mode restoration and output flushing on every exit path (quit, Ctrl+D, double Ctrl+C, signal, PTY loss): termios flags restored, alt-screen left, bracketed paste off, cursor shown, final output flushed | `Terminal::leave`/`Drop` in [src/terminal.rs](../src/terminal.rs) restores the saved termios attributes (Windows: `RawInput` drop restores the console mode, VT output drop restores output mode in [src/windows_console.rs](../src/windows_console.rs)); [tests/fixtures/editor.py](../tests/fixtures/editor.py) asserts `tcgetattr` equality and alt-screen leave after quit paths and after PTY-master loss. Signal paths are asserted by [tests/fixtures/terminal_signals.py](../tests/fixtures/terminal_signals.py). RPC stdout flushing under SIGTERM/SIGHUP is covered by the RPC regressions above. |
| `packages/tui/test/terminal.test.ts`, `stdin-buffer.test.ts`, `keys.test.ts` (Kitty negotiation, escape timeouts, key decoding) | TS-internal protocol negotiation; observable key decoding is covered by the PTY editor cases in [tests/fixtures/editor.py](../tests/fixtures/editor.py) (Kitty CSI-u, modifyOtherKeys, Cyrillic base-layout keys). No separate Rust claim for the negotiation handshake bytes. |
| Ctrl+Z suspend (`interactive-mode-suspend.test.ts`, `handleCtrlZ`) | **Gap:** Rust maps byte `0x1a` to `Key::Ignore`; no SIGTSTP suspend/resume. Recorded as a remaining gap, not parity. |
| Native Windows console (Ctrl+C/resize/paste, raw restore) | **Unverified natively:** code exists ([src/windows_console.rs](../src/windows_console.rs), Windows branches in [src/terminal.rs](../src/terminal.rs)) but this host is macOS and no native Windows terminal was available. Requires the interactive checklist in [docs/platform-verification.md](platform-verification.md) on a real Windows terminal. Cross-compilation alone is not evidence. |

## User-shell interrupt ordering

The interactive editor routes Escape to the running user shell while
`session.isBashRunning` is true. The Rust shell checks whether the process
and its output have finished before reading queued editor input. A shell
whose background child still holds its output pipe open can be cancelled
during the output-drain grace period.

The regular and fullscreen PTY comparison checks a held command and a
completed command. The first starts a child blocked on a FIFO. Interrupting
it ends the parent and child, leaves the side-effect file absent, and exports
a cancelled bash result. The second creates its side-effect file and returns
to the editor before the interrupt. Its exported result retains exit code
zero. Both the baseline and updated macOS executables passed these endpoint
cases. They do not establish the result for every timing of an interrupt
delivered concurrently with exit. See
[the paired PTY test](../tests/reference/user-bash-cancel.py) and
[the Rust fixture](../tests/fixtures/user_bash.py).

## Integrated macOS arm64 verification

The host ran `tests/reference/terminal-signals.py` against official Pi 1.0.0 and the Rust CLI built at `60661aa`. All five scenarios matched. SIGTERM and SIGHUP at idle restored termios and ran the shutdown hook. SIGTERM during a shell command also reaped the child. The default Ctrl+C and Escape bindings produced the same child lifetime, and both executables survived paste and resize before restoring terminal settings on exit.

The native Windows interactive console checklist remains open. [Platform verification](platform-verification.md)

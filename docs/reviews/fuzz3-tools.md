# File and shell tools fuzz review — Round 2

Branch: `cloudy-cloud/d66c9c2f`. This round focused on coverage missing from the previous tools report, `docs/reviews/fuzz2-tools.md`, and on races around approved writes. No provider, key, sign-in, or outside service was used.

## What ran

| Surface | Inputs and comparison |
| --- | --- |
| `read` | A temporary fixed-seed Rust loop ran 10,000 binary inputs, including CR, LF, BOM bytes, and invalid UTF-8, against `String::from_utf8_lossy`; all matched. Removed after the run. The real MCP binary read 1,000 generated files (seed `0xD661F00D`) and matched the same independent reference. |
| `edit` | A temporary fixed-seed Rust loop ran 10,000 end-to-end edits against byte-for-byte replacement, varying BOM, LF/CRLF, and final newline (seed `0x9A100E1188CC7F31`); all matched. Removed after the run. |
| `write` | The real MCP binary wrote 1,000 generated strings (seed `0xA5516ED`) containing CRLF, LF, BOM, Unicode, and empty fragments; disk bytes matched the input in all cases. |
| `find` | The real MCP binary searched 1,302 generated entries (seed `0x7F1D1000`); its 1,202 matching names equaled GNU `find -name`, including a FIFO and a symlink to a FIFO. The locally installed `fd` 10.5.2 was available to Typo. |
| Special paths | 12 real MCP calls checked `read` and `grep` with a FIFO, symlinked FIFO, Unix socket, symlinked socket, `/dev/zero`, and `/dev/null`. All returned within 15 seconds; the pipes, sockets, and endless device were refused, `/dev/null` behaved as an empty file. |
| Shell | Four real MCP commands timed out: `sleep`, `yes`, a TERM-ignoring loop, and a silent command with a child. Timeouts were 0.1–0.15 seconds; all returned in 0.46 seconds total and the recorded shell PID was gone. |
| `git_inspect` and arguments | Ran the existing option/path/config-program tests and the tool argument unit tests. The git tests attempted option-shaped revisions and paths and verify configured programs do not run. Cut-off argument generation was not repeated; the prior tools report covers 1,022,732 truncations. |

The initial `find` reference accidentally excluded FIFOs; that comparison was discarded. Re-running with GNU `find -name` without `-type f` matched Typo exactly.

Targeted suites on this branch passed: `tools::tests` 10 passed/1 ignored, `edit::tests` 20, `read_tool::tests` 6, `search::tests` 22, `shell::tests` 35, `background_shells::tests` 14, `tool_arguments::tests` 2, and `subagent::git_inspect::tests` 4.

## Findings

| Severity | Trigger and result | Location | Status | Regression test |
| --- | --- | --- | --- | --- |
| high | After a write was approved for a regular file, replace its path with a symlink to a FIFO before execution. The stale-content check called blocking `fs::read` before the later FIFO guard; the call hung until a writer opened the pipe. It is fixed by checking the opened object as a regular file through the existing nonblocking opener, and reading at most requested-content length plus one byte. | `src/tools.rs:354` | fixed | `tools::tests::an_approved_write_does_not_block_when_the_file_becomes_a_fifo` |

The regression test failed before the fix with `write blocked checking a file replaced by a FIFO`; it passed after the fix. Other write errors remain refused when the approved file changed.

## Dropped and not covered

- No other finding survived comparison with the existing code, comments, and tests. Static FIFO/device checks were already present; the new fault was in the approved-write race before those checks.
- Did not run the full workspace test suite, interactive TUI approval flows, a model/provider, `codemode` against generated scripts, or `media_file` fuzzing.
- Did not test Windows, macOS, PowerShell, a FIFO/device race on those platforms, or a changed-file race against a real interactive approval prompt. No `git_inspect` call was made through a live subagent/provider.
- `.gitignore`/git and large grep/reference fuzzing were not repeated; they are covered in `docs/reviews/fuzz2-tools.md`.

# Mend: tests, documentation and final review

Branch `claude/ux-mend`, from `ux/clear-everywhere` (`ea84a73`). This area does no first-time-user walk. It ran
the test suites, compared the documentation with the program, and reviewed `origin/main...ea84a73` for faults.
Linux, x86_64. No provider was connected and no API key was used.

## Tests

| Problem | Before | After |
|---|---|---|
| Shell-timeout secret test | closed `typo mcp serve`'s stdin, so the reply was cancelled | waits for the reply and checks the value is redacted (`89c04fd`) |
| Device settings file test | ran untrusted, so the file was never opened | runs with `--approve` (`1e0bea7`) |
| `terminal_signals_…` (macOS) | two exits did not read the terminal | every exit keeps reading (`f6f5c09`) |
| `shell_hooks_render_…` (macOS) | BSD `ps` cuts the command line; the child PID file could be read empty | `ps -ww`, and the PID is read once written (`21b617a`) |

Both macOS causes come from reading the code. **Neither test was run on macOS**, so both need a real macOS run.

## Faults found by review

| Problem | Before | After |
|---|---|---|
| Correcting a saved provider's address | an Anthropic-format provider became OpenAI-format | the format is kept unless the new address names another (`64936c9`) |
| `!command` with no provider | opened "Connect a provider" | the command runs (`5f42b80`) |
| Provider moved from `https` to `http` | the saved key was sent in clear text without a question | Typo asks first (`31517b6`) |
| Provider with only custom headers moved to another host | the headers were sent there without a question | Typo asks first (`432d48f`) |

## Documentation

Commits `24c6d04`, `acfd7c0`, `d59eadc`, `5bc2116`: the Esc behaviour of the startup chooser, the first-run color
list, section numbers, the sign-in architecture text, `on`/`off` in settings, the test count, and the "Unreleased"
changelog. `src/help.txt` matches `typo --help`.

## Still open

- Typing `deep-seek` in the `/login` search finds nothing and offers to add a provider by address; `/login deep-seek`
  opens DeepSeek. `select_preference` in `src/session_picker.rs` turns hyphen forgiveness off in lists that can add
  an address.
- `user_notes` in `src/subagent.rs` is never cleared, so a continued agent may repeat "The user sent it: …" in every
  later result. Seen in the code only; showing it needs a model.
- A confirm title is cut at the first `. ` or `? `, so a provider named `Acme Inc. Gateway` is titled
  `Remove Acme Inc?`.
- With a provider connected, each message writes an undo snapshot into the repository's `.git`. The delay on a large
  repository was not measured.
- Some tests read the caller's environment. With AWS credentials exported, about 100 of them fail because Bedrock
  becomes the default provider. `-p` runs in several fixtures wait on an open stdin.

## Not seen

- macOS and Windows.
- `typo guide`, `typo mcp list`, `typo secret list` and `typo harnesses list` output was not compared with the docs:
  auto mode denied the command that would have run them.
- Anything that needs a real model or account: model lists and prices on screen, sign-in, FreePi features,
  `openrouter_live` (2 tests), `subagent_modes` (6 tests; Ollama and Hugging Face are blocked here).
- The ignored `lib` tests that need the `tests/reference/` harnesses and a Pi checkout.
- The review was targeted. Most of `interactive.rs`, the editor, transcript, table, LaTeX, theme and width code, and
  small terminal sizes were not reviewed.

## Test results

Head `21b617a`, `cargo test --locked`, every suite, environment cleared of cloud credentials, stdin `/dev/null`.
As root, two tests fail because root can write read-only files:
`freepi::checkpoints::tests::a_failed_undo_changes_nothing` (lib) and `edit_cases_match_upstream`
(filesystem_tools). Both suites pass in full as an unprivileged user (lib 1692 passed, 15 ignored;
filesystem_tools 8 passed). All other suites passed, including `terminal` (62) and `slash_commands` (2).

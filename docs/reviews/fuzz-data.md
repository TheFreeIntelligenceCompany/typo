# Fuzz and review: saved data and outside interfaces (0.1.39)

Branch `claude/fuzz-data`, from `origin/main` at `8292d81`. Nothing was released, merged or tagged.

Eight agents in one workflow: four fuzzers, two readers, two refuters. They reported 34 findings. The refuters dropped 5 and kept 29, two of which are the same bug (BOM in `mcp.json`). One kept finding turned out, on the full test run, to be intended behaviour. That leaves **27 distinct defects fixed**.

## What was fuzzed

Counts are the ones each agent reported. Runs used an empty `HOME`, no real key, and no mock servers.

| Target | Inputs | Result |
| --- | --- | --- |
| Session files (`--export`, RPC load, rename, clone, fork) | 2,536 truncation points; 4,000 seeded mutations (another 2,500 ran with a missing cwd by a harness mistake and only exercised refusals); 80 two-process start-up races; files of 10k and 40k entries | No panic, hang or lost line |
| `--mode rpc`, `acp`, `mcp serve` JSON lines | 9,600 lines each, plus 12,000 across `mcp serve` and `acp` by a second agent; 23 id shapes; very large strings, objects, arrays and numbers; nesting to 1e6 | No crash or non-JSON output line; one missing RPC reply |
| MCP data parsers (in process) | 20,000 tool results; 3,466 schemas with 10,398 argument sets; 30,000 iterations of search and resources; 30,000 SSE streams at 4 chunk sizes | No panic; SSE results identical at every chunk size |
| Command-line arguments | 4,000 random combinations; 22 special paths (`/dev/zero`, FIFO, directory) | No panic or hang |
| Settings, models, themes, keybindings, frontmatter | 4,500 settings pairs; 1,500 `models.json`; 2,000 theme files; 1,200 frontmatter runs; 60 keybinding files | No crash from random input; targeted deep nesting overflowed the stack |
| Packages and manifests | about 1,629 random manifests and filters; 40 parallel `mcp add`, 20 parallel `install` | No lost entries |
| Parsers (in process): package sources, globs, FreePi errors, copy blocks, tool arguments, imported histories | 1,367,332 calls | No panic, none over 1 s |
| Undo checkpoint objects | 5 kinds of damage | One damaged commit broke `/undo` |

No fuzz loop was kept in the tests. The regression tests below are the only additions.

## Findings and fixes

"Test" names the regression test. Each was run against the old code and failed there, except where the table says there is no test.

| # | Trigger | Fix | Test |
| --- | --- | --- | --- |
| 1 | `/resume`, Ctrl+D on a session another Typo was running a command in: deleted, and that run's result lost (seen with two processes) | The delete asks for the session's working lock, before and after the confirmation | `resume_does_not_delete_a_session_another_typo_is_working_in` |
| 2 | Single-file local package disabled in `typo config`: shown off, still loaded | Filters apply to file packages | `config_switches_off_a_package_that_is_one_file` |
| 3 | The same, unloaded for one project: wrote an entry for the parent folder | The override names the file | same test |
| 4 | About 10 KB of nested `- ` in frontmatter: stack overflow, exit 134 | Nesting over 100 is refused, counted with the non-recursive scanner; also used by `/dream` | `deeply_nested_frontmatter_is_refused_not_a_stack_overflow` |
| 5 | Escape sequences in MCP server stderr or args reach the terminal through `typo mcp list` | Controls stripped from the text output | `mcp_list_strips_terminal_controls_from_what_a_server_prints` |
| 6 | The same through package file names in `typo config`, prompt file names at startup, and the theme setting | Controls stripped | `names_from_settings_and_files_cannot_drive_the_terminal` |
| 7 | `/import claude` with a first record over 256 KiB: history not listed | Read line by line, skipping over-long lines | `a_history_that_opens_with_a_large_record_is_still_listed` |
| 8 | Any save of a `settings.json` with non-UTF-8 bytes turned them into U+FFFD | A `.bak` copy is kept first (changed when the reviews were combined) | `saving_a_settings_file_that_is_not_utf8_keeps_a_copy_as_it_was` |
| 9 | Opening a v2 session through a symlink replaced the link with a file | The link's target is rewritten | `upgrading_an_old_session_through_a_link_keeps_the_link` |
| 10 | One empty or missing checkpoint commit: `/undo` failed for the whole session and saved nothing more | Unreadable ones are left out; their numbers are not reused | `a_damaged_checkpoint_leaves_the_others_usable` |
| 11 | Session ids `v1.2` and `v12` shared checkpoints | A hash is added when the id had to be shortened or cleaned | `session_ids_that_clean_up_alike_do_not_share_checkpoints` |
| 12 | A file name that is not UTF-8 disabled undo without naming it | The message names the file. Undo stays off for that project | `a_name_that_is_not_utf8_is_named_in_the_error` |
| 13 | RPC `switch_session` to the current file with background agents running: later writes refused | As in the terminal, nothing is added when reopening the same file | **No test**: it needs a running background agent, which needs a model. Checked by reading, and the refuter ran the `Session` sequence alone |
| 14 | RPC `compact` waiting when input ended got no response | It is answered "Compaction cancelled" | `a_compact_still_waiting_when_input_ends_is_answered` |
| 15 | `mcp add`/`remove` failed on `mcp.json` with a BOM (reported twice) | BOM skipped, as `mcp list` does | `mcp_remove_reads_a_file_with_a_byte_order_mark` |
| 16 | `mcp serve` offered protocol 2025-03-26 and refused a batch with `id: null` | Each member is handled. Replies come one per line, **not as an array** | `mcp_serve_answers_every_request_in_a_batch` |
| 17 | An MCP blob with line breaks, no padding or the URL alphabet discarded the whole result | Tolerant decoding; a bad blob becomes a note | `a_wrapped_or_broken_blob_does_not_discard_the_result` |
| 18 | A stdio MCP server that stops reading blocked the sender past timeouts (the refuter only read this; the new test reproduces it) | A writer thread | `a_server_that_stops_reading_does_not_block_the_sender` |
| 19 | Theme errors did not name the file on `--export`, or the missing colour | Both named | `a_bad_colour_names_the_file_and_the_colour` |
| 20 | `/import` of a damaged v1/v2 session saved the backup under a hidden temporary name | Renamed beside the imported file | `a_damaged_old_session_keeps_its_backup_beside_the_import` |
| 21 | A damaged `keybindings.json` was ignored and `/reload` reported success | Named at start and on reload | `a_broken_keybindings_file_is_named` |
| 22 | `typo install ./README.md` succeeded, then every start failed | Refused | `entries_that_cannot_load_are_refused_or_named` |
| 23 | Invalid `package.json`: the package loaded nothing, silently | Warning at install and load | same test |
| 24 | One invalid `packages` entry stopped `update --extensions`; `remove` could not take it out | Skipped with a warning; removable as written | same test |
| 25 | A `packages` value that is not a list was silently ignored | `list` and `update` say so | same test |

Rows 1-25 cover 27 defects: row 6 holds three (package names, prompt names, theme name).

One behaviour change to know about: checkpoints saved earlier under a custom session id with dots, or longer than 48 characters, are no longer listed (row 11). Default ids are unaffected.

## Rejected

- **Fork past a lost parent answers `Entry <id> not found`.** The finder, the refuter and my first fix treated it as a bug. `rpc_clone_recovers_surviving_history_when_an_ancestor_is_missing` requires that exact refusal, so the fix was reverted. The message still names no next step.
- Two processes resuming one session at once, one exiting 1: the intended concurrent-writer refusal, and it needs a session Typo did not create.
- Request ids above 2^64 lose precision: no real client sends them.
- A hand-made last record without an `id` hides the conversation: no realistic producer.
- A second report of row 8.
- `update --extensions` succeeding with an unparsable `settings.json`: it warns first, and a test requires this.

## Test run

`cargo test --locked --no-fail-fast` on this branch and on an untouched `origin/main`, as root in a network-restricted container: 137 tests fail on both, with the same names. Among them, many of `tests/sessions.rs` and `tests/events.rs`, and permission tests that root passes through. I did not diagnose them. So those suites say little about these changes. Some existing tests tried to reach `pi.dev`, which the network policy refused. The one failure unique to the branch was the fork test above; after the revert `tests/rpc.rs` passes (175 of 175).

## Not covered

- Anything needing a model reply: compaction, branch summaries, ACP prompts and permission replies, live background agents.
- MCP HTTP transport, OAuth, and client behaviour against a live server.
- npm and git package sources, self-update, and other network code in `src/freepi/`.
- The extension host's JavaScript, hostile frames from a live extension, `extensions/oauth.rs`.
- `/undo` driven through the terminal, restore from damaged blobs, checkpoints outside Git.
- `auth.json` and `secrets.json` (excluded).
- Full disk, killed writes, Windows, macOS, release builds.
- `src/lib.rs` was fuzzed from the command line but not read for review; large parts of `src/rpc.rs` were not read.

Seen and not pursued: a package manifest entry of `/` makes startup scan the whole filesystem; a non-array `reference_video_links` looks silently dropped (read only, unverified).

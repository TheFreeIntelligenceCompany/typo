# Fuzz 3: conversations on disk

Short round (about 10 minutes of fuzzing). Read `docs/reviews/fuzz2-sessions.md` first; nothing there was repeated.

## What was run

| Target | Inputs | Result |
| --- | --- | --- |
| `typo --export` on 11 hand-made session files: empty, random bytes, header only, symlink to `/etc/passwd`, a folder, a 2-entry parent loop, a self-parent, a missing parent, duplicate ids, an assistant tool call with `null` arguments plus a result for an unknown call, a message without content | 11 | No panic or hang; loops and bad headers get a clear error; the others export |
| `typo --session <file> -p hi` on 8 of the same files (no provider, so it stops at "No API key" for files that load) | 8 | No panic; the loop and junk files are refused with a clear error |
| Reading `assets/export/template.js` for unescaped interpolation of session fields | whole file, by grep | One finding |

## Findings

| # | Severity | Trigger | Where | Fixed | Test |
| --- | --- | --- | --- | --- | --- |
| 1 | medium | A session file whose `compaction` entry has a string such as `<img src=x onerror=...>` as `tokensBefore` (a file from someone else, then `typo --export`): the viewer put it into the page unescaped, because `"text".toLocaleString()` returns the text. Script runs when the HTML is opened. | `assets/export/template.js:1318-1319` | yes: `escapeHtml(Number(...).toLocaleString())` | `export::may_replace_tests::a_compaction_with_text_for_its_token_count_stays_text_in_the_viewer` (failed with `INJECTED` before, passes after; needs `node`) |

## Dropped

- Session data in the export is base64 and every other field in the viewer goes through `escapeHtml` (it escapes quotes), so those were not injectable. The timestamp goes through `Date`, so it is safe.

## Not got to

Two processes on one session; `/resume`, `/tree`, fork, undo and restore after files change; compaction with odd tool pairs, only images, one giant message; unwritable or full disk; huge files; session picker list. Nothing here ran against a model.

## Push

`git push` to `origin` returned 403 (permission denied to the configured credential), so the commits are local only.

## Round 2

Started at `50a8b7eb` on Linux. Used locked debug builds with debug symbols disabled, an isolated home and session directory, and the offline binary with no provider credentials.

### Findings

| Severity | Exact trigger and observed effect | Location before fix | Fixed | Regression test |
| --- | --- | --- | --- | --- |
| Medium | In a v3 session, select a user message with string ID `last` and numeric `parentId: 42` in terminal `/fork`. The draft appeared in an empty session. The source stayed intact. | `src/session_message.rs:303`, `src/interactive.rs:3279` | Yes | `fork_keeps_a_numeric_parent_distinct_from_its_text_namesake` |

Before the fix, RPC fork on the same file kept both prior messages. The terminal reported success but wrote no fork file. The library regression inherited zero messages instead of one with numeric `42` and string `"42"` on separate branches. It passed after sharing the typed parent lookup across terminal, extension and RPC forks. In a Python PTY with pyte, the rebuilt terminal displayed the original question and answer and saved both with the numeric ID intact.

### Model checks

- A temporary Rust test with xorshift seed `0x40311d92cb34` wrote and loaded 5,000 v3 files containing 222,837 entries. Each insertion copied the reference state of a randomly chosen parent or the previous entry. The state tracked ordered IDs, visible text, the latest summary and the first user title. Inputs included 17,269 compactions, 17,433 replacements, 17,405 omissions, 17,294 labels and 18,673 thinking changes. The model agreed at all 20,000 positions (disk leaf and three navigations per file). All 5,000 in-memory branch copies matched the selected history and title.

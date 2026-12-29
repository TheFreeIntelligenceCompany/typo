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

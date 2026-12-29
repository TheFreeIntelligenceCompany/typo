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
| Medium | A read call, a visible custom progress message, then a 6,000-character result with `keepRecentTokens=1000`. The retained suffix started at the progress message, leaving the result without its call. | `src/compaction.rs:812–832` | Yes | `cut_keeps_a_tool_call_across_a_custom_progress_message` |
| Medium | Select a user message with numeric parent `42` in `/tree` and choose **No summary**. Typo shows the draft but the preceding question and answer disappear from the active view. String parent `"42"` works. | `src/interactive/tree.rs:808`, `src/session.rs:1348` | No | `tree_keeps_numeric_parent` below |
| Medium | In `/resume`, search for `autumn`, rename `autumn one` to `winter` with Ctrl+R and press Enter again. Typo opened `autumn two`. | `src/session_picker.rs:3051–3054` | Yes | `rename_keeps_the_same_session_selected_when_its_old_name_was_the_filter` |

Before the fix, RPC fork on the same file kept both prior messages. The terminal reported success but wrote no fork file. The library regression inherited zero messages instead of one with numeric `42` and string `"42"` on separate branches. It passed after sharing the typed parent lookup across terminal, extension and RPC forks. In a Python PTY with pyte, the rebuilt terminal displayed the original question and answer and saved both with the numeric ID intact.

### Model checks

- A temporary Rust test with xorshift seed `0x40311d92cb34` wrote and loaded 5,000 v3 files containing 222,837 entries. Each insertion copied the reference state of a randomly chosen parent or the previous entry. The state tracked ordered IDs, visible text, the latest summary and the first user title. Inputs included 17,269 compactions, 17,433 replacements, 17,405 omissions, 17,294 labels and 18,673 thinking changes. The model agreed at all 20,000 positions (disk leaf and three navigations per file). All 5,000 in-memory branch copies matched the selected history and title.
- A second temporary Rust test used xorshift seed `0x77acba983117` with the real local idle checkpoint function. It generated 10,000 histories with 113,015 tool-call/result pairs, reversed parallel results, text and image results, errors, metadata, 830 histories with interleaved custom messages, and budgets from 1 to 2,500. Each run produced 7,826 checkpoints and 2,174 size refusals. The test recorded each pair's original positions and checked whether the cut fell between them. It also checked the summary and document byte limits and that the projection after the checkpoint retained a suffix of the prior messages. **163** histories split a pair before the fix, **zero** after. The JS SDK's `SessionManager.create`, `appendMessage` and `appendCustomMessageEntry` wrote a reproducing v3 file. Its first kept ID was the progress entry before the fix and the call afterward. The permanent test also failed then passed.
- In the same run, all 789 successful checkpoints in the pending-request group retained the final user entry. Across all histories 3,882 checkpoints summarized the latest user entry. Its unique text marker remained in every one of those local summaries. I did not treat a summarized request alone as a defect because split turns are supported. Separately, with a one-token budget, 64 image-only histories of lengths 1 through 64 kept the last image from length five onward. Shorter ones and one standalone 16 MiB user message returned the size refusal.
- A temporary Rust picker test (xorshift seed `0x951a388bc434`) generated 8,000 fork forests with 268,565 items. A recursive reference sorted each family by maximum descendant activity. All 16,000 comparisons of order and depth passed with named-only mode both off and on. Of 7,989 filtered renames across three sort settings, 4,005 lost the selected path before the fix and zero afterward. The unit test first failed on the original selection expression extracted into a helper. The code comment states that Enter should open the renamed session. The fix clears the search only if it hides that session. The PTY originally showed the second conversation after Enter. After rebuilding it showed the first conversation under its new name.

### On disk and in the terminal

- Python PTY and pyte, 120 × 36. With 5,000 two-message files in a custom directory, `--resume` showed `1/5000` and the first row in 0.159 s on a warm filesystem. Filtering for `pick04987` and pressing Enter reopened that exact question and answer. One `-p --session` replay of a 209,715,200-byte file with 801 messages printed only the final answer sentinel and exited 0. GNU time measured 6.05 s and 761,388 KiB peak RSS.
- RPC, Python seed 667712. In 64 trials two processes opened a previously initialized session, issued paired `set_session_name` requests, and one randomly chosen process received SIGKILL **after acknowledgement**. The survivor renamed again. All 666 successful names were present exactly once with distinct IDs and existing parents. Reopening returned the last name and four active messages. One earlier attempt starting both processes on a fresh input hit the documented conflict for a concurrent non-rename write (startup thinking setting). The counted runs initialized that setting before starting both writers.
- A private 256 KiB tmpfs with zero free blocks refused an RPC `bash` result of 60,000 characters with ENOSPC. The 1,761-byte session was byte-identical and all four messages stayed in memory. A second command persisted after freeing space. Mode 0400 inside the root-mapped mount namespace still allowed a rename, so I repeated it as UID 1000 outside that namespace. Opening an uninitialized read-only transcript failed at startup. Changing permissions **after** opening gave a failed rename, unchanged bytes and four messages. A rename succeeded after restoring mode 0600.
- A temporary Rust test called the real checkpoint capture on a scratch Git repository. The terminal opened a different session, then `/resume` selected the checkpoint's session. After one modification, one deletion, one addition and one file replaced by a folder containing a file, `/undo list` showed five paths. The `/undo 1` preview named three restores and two removals. After confirmation every file matched the original byte map. Confirming `/undo back` restored the complete changed byte map. This was an explicit whole-project restore, which warns that it replaces edits.

### Open tree regression

The terminal converts the parent to a string option. A numeric parent becomes no parent. The selector's path tracking, navigation validation and concurrent extension navigation plan also use string IDs. A complete change needs coordinated handling of mixed IDs across those surfaces, beyond the small fork fix. The original file still contained both messages. This standalone PTY check passed for the string control and failed at the last assertion for the integer. Run from the repository root with pyte and a built debug binary.

```python
import os, pty, struct, termios, fcntl, select, time, subprocess, json, tempfile, pathlib, pyte

def tree_keeps_numeric_parent(parent):
    with tempfile.TemporaryDirectory() as home:
        env = dict(HOME=home, TYPO_AGENT_DIR=home+'/agent', TYPO_SKIP_ONBOARDING='1',
                   PATH='/usr/bin:/bin', TERM='xterm-256color', TYPO_OFFLINE='1')
        path = pathlib.Path(home, 'tree.jsonl')
        rows = [dict(type='session', version=3, id='tree', cwd=home)]
        for key, role, text in [('u','user','original question'), (parent,'assistant','original answer'),
                                ('v','user','draft question'), ('a','assistant','draft answer')]:
            rows.append(dict(type='message', id=key, parentId=rows[-1]['id'] if len(rows)>1 else None,
                             message=dict(role=role, content=[dict(type='text', text=text)])))
        path.write_text(''.join(json.dumps(row)+'\n' for row in rows))
        m, s = pty.openpty()
        fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack('HHHH', 36, 120, 0, 0))
        p = subprocess.Popen([os.path.abspath('target/debug/typo'), '--offline', '--session', path],
                             cwd=home, env=env, stdin=s, stdout=s, stderr=s, start_new_session=True)
        os.close(s)
        screen = pyte.Screen(120,36)
        stream = pyte.ByteStream(screen)
        def key(data, seconds=0.6):
            os.write(m,data)
            end = time.monotonic()+seconds
            while time.monotonic()<end:
                if select.select([m],[],[],0.05)[0]:
                    stream.feed(os.read(m,65536))
            return '\n'.join(screen.display)
        try:
            view = key(b'',1.5)
            if 'Trust this folder' in view:
                view = key(b'\r',1)
            assert 'draft answer' in view
            key(b'/tree')
            assert 'Session tree' in key(b'\r')
            assert 'user: draft question' in key(b'\x1b[A')
            assert 'No summary' in key(b'\r')
            view = key(b'\r')
            assert 'Navigated to selected point' in view and 'draft question' in view
            assert 'original answer' in view and 'original question' in view, repr(parent)
        finally:
            p.terminate()
            p.wait(timeout=5)
            os.close(m)

tree_keeps_numeric_parent('42')
tree_keeps_numeric_parent(42)
```

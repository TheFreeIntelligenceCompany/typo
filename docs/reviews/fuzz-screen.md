# Fuzz and review of typing and drawing (0.1.39)

Branch `claude/fuzz-screen`, from `origin/main` at 8292d81. Part covered: the editor, editor viewport, completion, keybindings, markdown and LaTeX, transcript, panel, session picker and footer.

One workflow of eight agents: four fuzzers, two readers, two refuters. Fuzzers used throwaway seeded (xorshift) tests calling the real functions, and drove the built binary in tmux or a pty. Refuters reproduced or disproved each of 25 raw findings. No provider or model was used.

## What was fuzzed

Counts are as reported by the agent that ran them. The throwaway loops were not kept.

| Area | Inputs |
|---|---|
| `Markdown::render` | 20,000 seeds, 457,784 renders (including every prefix for about 10% of seeds), widths 0–80; 158,000 further random inputs; about 22 nesting and size cases |
| Editor key loop (`read_with`) | 20,000 seeds with about 2.17M keys; a second run of 64,000 sessions of up to about 120 operations |
| Terminal input decoder | about 2.73M two-chunk splits of complete sequences and pastes (no differences); about 1.75M more with unfinished prefixes |
| `editor_layout` | 150,000 |
| Completion menu | 60,000 updates and 3,000 `@` path listings with odd file names |
| Transcript into the viewport | random events at widths and heights 0–20 (300 seeds, 7,500 events) and at eight fixed sizes (1,500 seeds, 37,500 events each) |
| Viewport operations | 20,000 seeds (about 1.14M operations), and 8,000 more without `drop_status` |
| Footer | 40,000 |
| Panel view and frame | 30,000 |
| Git output parsers | 100,000 |
| Streaming markdown in 1–6 byte pieces | 6,000 (same screen as whole) |
| Built binary | 30 pty sessions of up to 120 random steps, windows 1x1 to 200x60; 12 damaged session files with `--resume`; escape payloads in session entries, names, folder and branch |

After the fixes, the markdown loop now in the tests was run once with 300,000 seeded cases (no failure); it stays at 600 cases.

## Findings fixed

| Finding and trigger | Fix | Test |
|---|---|---|
| Code that is indented, in a list or quote, or after a line starting ` ```ls``` ` lost its `$` signs and gained `<…>` around URLs, e.g. `    echo $src/$dst` | Math and autolinking use the parser's code ranges | `code_is_never_rewritten_as_math_or_links` |
| Your own message showed `'a\.b'` in code as `'a\\.b'` | Backslash protection skips code | `code_in_your_own_message_keeps_single_backslashes` |
| `https://host/odata?$filter=x&$top=5` was shown and linked wrong, printed twice, and could overflow the window | Math skips URLs | `a_url_with_dollars_or_brackets_is_left_whole` |
| `…/Foo_(bar)` linked without its `)` | Only unbalanced brackets are trimmed; link destinations are left alone | same |
| `@` plus `a/` repeated 40,000 times took 1.8 s per repaint | The email scan stops at the word | `a_long_unbroken_run_is_scanned_once` |
| `$$\sum_{x^{y_q}} x$$` printed private-use marker characters | Operator limits are laid out like other parts | `a_script_or_matrix_inside_an_operator_limit_is_laid_out` |
| An 8 KB uneven matrix gave 20 MB of output | Over 4,096 cells the source is shown | `a_matrix_that_would_pad_out_to_millions_of_cells_is_left_as_source` |
| 10 KB of `- - - …` gave 50 MB of output | Indent and quote bars stop growing part way across the window | `deep_lists_and_quotes_stay_inside_the_window` |
| `/panel` commit ran hooks with `GIT_LITERAL_PATHSPECS=1`, so `-- '*.js'` in a pre-commit hook matched nothing and the commit passed | Set only for commands that take file names | `a_commit_hook_keeps_its_own_path_patterns` |
| `drop_status` panicked when the streaming reply contained the status words | Clear the live tail before searching | `dropping_a_status_ignores_the_same_words_still_streaming` |
| Text from an extension could hide title or clipboard sequences inside a fake `ESC[…m` or link | `renderer_text` checks the inside of each sequence | `a_sequence_hidden_inside_another_is_not_passed_on` |
| A provider error with JSON `\u001b` escapes wrote them to the terminal from a failed subagent card | Strip after decoding | `a_failed_subagent_card_shows_no_escapes_from_the_provider` |
| The Delete key did nothing in Rename session and other one-line fields | Accept it as forward delete | `the_delete_key_removes_the_character_after_the_cursor` |
| With `showHardwareCursor`, typing `!` kept the normal border | `!` drafts skip the fast echo | `a_bang_redraws_the_box_border_with_the_hardware_cursor_on` (`tests/typing_screen.rs`) |
| A saved external edit with one non-UTF-8 byte was discarded and the file deleted | Read it lossily | `an_external_edit_that_is_not_utf8_keeps_the_rest_of_the_text` |

Each of these tests was run against the unfixed code and failed there, except the two LaTeX ones and the deep-nesting one, which were only run with the fix.

## Dropped after refutation

- A broken `keybindings.json`, or an unknown key name in it, is ignored without a message, and `/reload` still says it reloaded; a bad submit binding can leave Enter dead. Pi 1.0.0 does the same. A warning would still be a reasonable improvement.
- `$HOME/bin:$PATH` in prose outside backticks loses its `$`: Pi 1.0.0 renders it the same way.
- Bidirectional override characters in a session name reach the `/resume` picker, and `@` completion of a non-UTF-8 file name inserts a path that does not exist: both match Pi.

## Seen and left

- The input decoder (`src/stdin_buffer.rs`, a port of Pi's) can give different results for unusual splits: an unfinished `ESC[`, `ESCO` or lone Esc directly before a bracketed paste, with the read cut inside the paste opener, can turn the paste into typed keys, Enter included. The fuzzer judged a real terminal unlikely to produce this. It was not fixed and was not given to a refuter.
- Cosmetic overflow only in windows about 1–8 columns wide (a wide character, the completion counter, a flash message).

## Not covered

Approval, ask and extension dialogs, and running agents, in the live program (no model). Live streaming with a provider. Images, audio, Kitty and iTerm output, clipboard and suspend. Extension autocomplete providers and editor widgets. Mouse events in the editor loop, fullscreen in the key loop, splits into more than two chunks. Panel dialogs and section builders, and most session picker helpers, were read but not fuzzed. Windows.

## Test run

`PI_OFFLINE=1 cargo test --locked --no-fail-fast` was run on this branch and on `origin/main` in this container (as root). No test failed only on the branch: 140 failed on the branch and the same 140 on main, which failed three more. The failures include `events`, `resources`, `sessions`, `tools_manager`, `extension_command`, `filesystem_tools` and five tests in `terminal`, so those suites did not check these changes here. The cause was not diagnosed. The fuzz-loop test was added after that run; the `markdown` tests passed with it. Some intermediate commits on this branch do not compile their tests; the branch tip does.

# UX walker run 4 (2026-12-05)

Two walks in a Linux Boat sandbox against the real binary from `fix/adversarial-cli-r1` and real models through OpenRouter. Screenshots, terminal captures and full coding-task transcripts are in Agent Drive under `/assets/typo/ux-walker/run4`.

## Slash commands (`slash/`)

Commands the earlier walks never reached (`/export`, `/import`, `/name`, `/new`, `/clear`, `/compact`, `/reload`, `/reload-app`, `/logout`, `/free`, `/gift`, `/redeem`, `/dream`, `/clone`, `/setup`, `/copy`, `/copy-code`, `/quit` while streaming, Esc and Ctrl+C at 13 dialogs), in fullscreen and regular mode at 120x36 and 60x20, with openai/gpt-4o-mini. 15 findings: 8 medium, 7 low.

| Finding | Outcome |
|---|---|
| S4-09 mid-turn command output splits the reply | Fixed: output waits for the paragraph end |
| S4-01, S4-11 `/name` stale frame, no margin | Fixed |
| S4-03, S4-04 `/export` and `/import` errors hide the path | Fixed |
| S4-06 `/import` confirms before checking the file | Fixed |
| S4-05, S4-07 dialog and `/setup` text cut at 60 columns | Fixed: wrap and `…` |
| S4-02 unquoted path stops at a space | Pi parity (quotes work) |
| S4-08 footer model cut without ellipsis | Pi parity |
| S4-10 `?/128k` after `/compact` | Pi parity; the no-shrink message is accurate |
| S4-12 `/new`, `/clear` wording differs | Fixed: both say "New session started", as Pi does |
| S4-13 bare `/export` prints a relative path | Pi parity (Pi prints the exporter's path as is) |
| S4-14 `/free <arg>` says "not signed in" | Not a bug: the argument is a model query, which needs sign-in first |
| S4-15 `/dream` assumes `typo` on PATH | Won't fix: npm and packaged installs put `typo` on PATH; only a build run by its full path is affected |

## Coding tasks

anthropic/claude-sonnet-5 in print mode, each result verified independently by the walker:

| Task | Result | Tool calls | Wall | Cost |
|---|---|---|---|---|
| click: injected parser off-by-one | fixed, 2628 tests pass | 7 | 40s | $0.053 |
| click: two injected bugs, no hint | both fixed | 9 | 38s | $0.058 |
| Rust: low-stock feature across 5 modules plus tests | build and 16 tests pass | 17 | 64s | $0.099 |
| Rust: `u64` to `Money` newtype across 5 files | 0 warnings, 18 tests pass | 17 | 37s | $0.079 |
| 4,563-line file: rename 161 call sites past a decoy, swap argument order | exact | 6 | 21s | $0.039 |
| Same file, read and edit tools only, 40 edits in one call | exact | 21 | 105s | $0.249 |
| Recovery: pytest missing, pip externally managed | code fixed; `make test` itself still fails | 5 | 15s | $0.018 |
| Find one ERROR line in a 15 MB log | exact | 1 | 3s | $0.006 |
| stdin read, sleep, 60 KB single-line output | correct | 4 | 16s | $0.143 |
| Node LRU+TTL cache bug | 6/6 tests pass | 5 | 20s | $0.029 |

No harness defect stopped a task. The one reported defect (`structuredContent.truncated` is false for a 60 KB bash output) is by design: structured output carries the full text up to 1 MB, and only the model-facing text is cut to 50 KB, which says so.

## Side by side with Claude Code

The same prompts and starting states, the same model (anthropic/claude-sonnet-5 through OpenRouter), Claude Code in `-p` mode. Each result was checked with the same tests and counts as typo's. Claude Code counts are `num_turns`, typo counts are tool calls, so they compare only roughly.

| Task | typo: result / calls / wall / cost | Claude Code: result / turns / wall / cost |
|---|---|---|
| 161-site rename plus argument swap in a 4,563-line file | pass / 6 / 21s / $0.039 | pass / 13 / 38s / $0.212 |
| Node LRU+TTL cache bug | pass / 5 / 20s / $0.029 | pass / 6 / 22s / $0.134 |
| click, two injected bugs | pass / 9 / 38s / $0.058 | pass / 7 / 28s / $0.140 |
| Rust low-stock feature across 5 modules | pass / 17 / 64s / $0.099 | pass / 16 / 54s / $0.187 |

Both harnesses solved every task. Typo cost 1.9 to 5.4 times less on each task: Claude Code re-reads a larger context each turn (about 380k cache-read tokens on the rename task). Typo was faster on the rename and cache tasks, and Claude Code was faster on the two-bug and Rust tasks. In Claude Code's copy of the click task, the virtualenv was repointed at the task's own source; typo's original run may have needed extra discovery because of that setup difference. Claude Code outputs are in `coding-cc/`.

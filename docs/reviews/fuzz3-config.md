# Fuzz 3: start, settings and automation

Short pass (about 25 minutes, debug build of the real `typo` binary).

## What was run

| Target | Inputs | Result |
| --- | --- | --- |
| `typo cron add` / `cron next` schedules (leap day, Feb 30 with weekday, dom 31, `*/59 */23 */31 */12 */6`, year end, `7` as Sunday, `@daily`, `L`, `1e3m`, `0m`, overflowing intervals, 4s/5s) | 15 | Next times checked by hand against the calendar; all correct or refused with a message |
| Command-line flags (missing value, bogus value, doubled, odd pairs, `--`, `-`, `--mode=rpc`) | 34 | Exit code 0-2 each, no crash or hang |
| `settings.json`, `models.json`, `mcp.json`, `trust.json`: empty, `[]`, `null`, string, truncated, wrong types, 100,000-deep array, 50,000-deep object | 32 | No crash; depth refused with a message |
| `settings.json`/`models.json` as links to `/dev/zero`, to itself, or a directory | 4 | One failure (finding 1) |
| Untrusted project (`.pi`, `.typo`, `.claude` settings with a hook, `harnesses.json` with a command, AGENTS.md) at start, `--list-models`, `mcp list`, `cron list`, rpc | 8 | Nothing from the project ran |
| 20 parallel `cron add` into one store | 20 | All 20 jobs present |
| HOME unset, empty, missing, `/proc`; TERM dumb/empty; LANG bogus/empty; `TYPO_AGENT_DIR` set | 7 | No crash |

## Findings

| # | Severity | Trigger | Where | Status | Test |
| --- | --- | --- | --- | --- | --- |
| 1 | medium | `~/.typo/agent/settings.json` linked to `/dev/zero` (or a file over 64 MiB): the process read it whole and was killed for memory after about 9 s, although the other readers say "not a regular file under 64 MiB" | `src/harness/mod.rs:415` (`std::fs::read_to_string`) | Fixed: uses `resources::read_regular` | `harness::tests::a_settings_file_over_the_size_limit_is_not_read_for_harnesses` (fails on old code, passes now; the 12 harness tests pass) |

## Push

The commit is on the local branch only. `git push` returned 403 ("Permission to TheFreeIntelligenceCompany/typo.git denied to dennisonbertram"), so nothing was pushed.

## Dropped

- A `cron add` with `18446744073709551615ms` shows a run in the year 584556019. The interval is accepted as typed, so this is not a bug.

## Not done

- Daylight saving schedules in other zones (only existing tests cover them), two processes editing `settings.json`, hooks, skills, extensions and workflows from untrusted folders (only a settings/harness/AGENTS.md project was tried), `trust.json` content that changes trust, the update code, and memory loading.
- No in-process fuzz loop was written.

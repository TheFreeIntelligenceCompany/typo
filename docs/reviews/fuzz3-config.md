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

## Round 2

### What was run

| Target | Inputs | Result |
| --- | --- | --- |
| Real `typo` CLI flags | 81 flags each paired with `--version`; 443 doubled/odd combinations and values, including 200 seeded pairs (`0x5eed`) | No timeout, signal or exit code outside 0–2 |
| Real startup environment | 8 combinations of unset/empty/missing/file/readonly `/proc` HOME paths, `TYPO_AGENT_DIR`, TERM and LANG | All exited 1; no crash or hang |
| Settings JSON state machine | 4,096 LCG-seeded valid, malformed, nested and large-string documents (`0x5eedc0de`) | Every read returned an object or an error; no panic |
| Settings and trust writers | 8 concurrent processes × 64 writes per file; then a separate 8-thread × 64-writes-per-file pass | All 256 distinct keys per file remained present in each process pass; no lost update |
| Killed settings/trust writers | One writer per file killed while holding its lock; retried after stale-lock interval | Both locks recovered and the follow-up value persisted |
| Cron next-fire | 180 seeded valid expressions in six TZ zones, compared to a minute-by-minute Python `zoneinfo` reference; leap/year boundary cases and six DST gap/fold cases across London, Sydney and Auckland | No mismatches |
| Untrusted project startup | Combined project settings/hooks, MCP command, agent, skill, workflow, codemode, extension; outside-file link; trusted directory renamed and replaced | No marker command ran; startup stopped with the expected missing-key error |
| Real binary after the fix | Untrusted `AGENTS.md` symlink to `/dev/zero` with no provider configured | Exited 1 in 10 ms at missing-key handling; no unbounded read or hang |
| Regression suite | `cargo test --locked --lib` | 2,346 passed, 15 ignored |

The library suite includes the existing update-state read/write test. I did not start an update check, since it would contact an outside service.

### Finding

| # | Severity | Exact trigger | Where | Status | Test |
| --- | --- | --- | --- | --- | --- |
| 2 | critical | An untrusted project's `AGENTS.md` symlink points to a readable file outside the project. Context discovery followed the link and put the file's bytes into the system prompt, allowing a connected provider to receive local content. | `src/system_prompt.rs:61` and `:70` | Fixed: skip links, open with `O_NOFOLLOW` on Unix, reject non-regular or over-64-MiB files, and cap reads if a file grows | `resource_loader_cases::an_untrusted_agents_symlink_cannot_read_an_outside_file_into_the_prompt` (failed before fix, passes after; also checks a sparse file over the limit) |

The regression test inspected the actual built prompt with a harmless sentinel; no provider was configured, so no external transmission was attempted. The untrusted startup checks also made no provider request.

### Dropped and not reached

- No further finding from tested settings/trust contention, killed-writer recovery, 180 cron comparisons or the untrusted settings/hooks/MCP/skills/extensions/workflow/codemode startup combination.
- I did not test concurrent `cron jobs.json` mutation, a trust-target replacement while one live session was already open, a Windows symlink race, or provider delivery of the sentinel. The process ran as root, so chmod-only HOME permissions did not establish ordinary-user read-only behavior.
- No persistent memory-file loader exists under `src/memory*`; this pass did not fuzz session-history loading. The update check's network path was not run.
- The full integration suite was not run. `cargo fmt --all -- --check` could not check the workspace cleanly because vendored modules referenced by the formatter are absent and vendored sources already differ from rustfmt output; no formatting changes from that command were retained.


Lead review: refusing every link would have broken `CLAUDE.md` linked to `AGENTS.md`. In a project that is not trusted, a link may now lead to another instruction file or stay in its folder.

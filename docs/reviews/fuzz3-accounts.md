# Fuzz round 3: accounts and sign-ins

## What was run (throwaway `#[cfg(test)]` loops, deleted afterwards)
- `account_records`: seeded state machine (seed 0x5eed = 24301), 3000 rounds x 14 steps = 42,000 operations
  (add with/without use, use, remove, logout, rename, an older Typo signing in/out, reconcile) over 3 identified users,
  opaque tokens and tokens without identity. Checked: a sign-in added is findable afterwards, ids unique, in-use listed,
  reconcile idempotent. No violation.
- `account_records::change` on real files: 12 threads x 6 adds on one folder (4 users): no error, 4 accounts, none lost.
- Damaged auth.json (10 cases: empty, truncated, `[]`, `null`, string, BOM, invalid UTF-8, `moreAccounts` a string,
  `parked` an array, inUse without id), symlinked auth.json, read-only folder, read-only file, auth.json a directory:
  no panic; damaged files refuse writes with a named error; symlink is written through and kept; mode stays 0600.
- `accounts.rs`: 10 threads x 8 `change` calls on one accounts.json (no error, unique ids), 5 hostile accounts.json
  files, odd `claude auth status` answers.

## Findings
| # | Severity | Trigger | Where | Status | Test |
|---|---|---|---|---|---|
| 1 | low | `/provider` > rename an account to the name another account has: two accounts with the same name, indistinguishable in the footer and `/provider` (adding disambiguates "work 2"; rename did not). Both Claude and Codex. | src/accounts.rs `Accounts::rename`, src/account_records.rs `rename` | fixed (commit d7f172f1) | `accounts::tests::renaming_to_a_name_another_account_has_keeps_the_names_apart`, `account_records::tests::renaming_to_a_name_another_codex_account_has_keeps_the_names_apart` (both failed before, pass after) |

## Seen, not fixed (hand-edited files only, low)
- accounts.json `"dir": ""` loads as `Some("")`; hand-edited duplicate names load as they are; invalid-UTF-8 bytes in
  auth.json are rewritten as U+FFFD in unrelated fields on the next write. No test written.

## Dropped
- Concurrent writers losing sign-ins: not reproduced (locks held).
- `expires_in` huge makes `expires` infinite: needs the provider's server to send it; not run.
- Limit answers with string/negative/huge numbers (`plan_usage`): read by code only; strings are dropped, values clamped 0..100. Not run.
- `write_private` temp name is per process, not per thread (claude-code.json models cache): outside accounts, cosmetic.

## Not done
- Multi-process (real binary) races; full disk (`/dev/full`); clocks in the past; `claude_code.rs` process handling; TUI flows in tmux; chatgpt_oauth callback parsing.
- The branch could not be pushed: `git push` returned 403 for this sandbox's credentials. The work is committed locally only.

## Round 2

Started from `50a8b7eb` on `cloudy-cloud/780eb922`. The line numbers below refer to that revision. No provider requests, keys or interactive sign-ins.

| Severity | Exact trigger | Where | Status | Regression |
|---|---|---|---|---|
| Low | With 99.7% of the five-hour limit used, the footer said `5h 0% left` and the switch offer said `Claude · work has 0% left.` while the usage row said `under 1% left`. | `src/plan_usage.rs:288`, `src/accounts.rs:401,416` | Fixed | `a_fraction_left_is_not_zero_in_the_footer_or_switch_offer` |
| Medium | Both Codex windows are at 100%, resetting at 01:00 today and 01:00 tomorrow. The account row promised 01:00 today while the weekly limit would still block use. | `src/balance.rs:172` | Fixed | `an_exhausted_plan_is_back_after_the_last_exhausted_window_resets` |
| Medium | Add or rename a second Claude account to the same 32-character name. Loading the saved list strips the distinguishing ` 2`. | `src/accounts.rs:95,111,120,166`, same suffix logic in `src/account_records.rs:360` | Fixed for new numbered names | `numbered_names_stay_distinct_after_reloading_a_full_length_name` |
| Medium | Select Redwood on `/provider` offline. Replace the three-entry Claude list with two entries without Redwood while the page is idle. It still showed Redwood and its old folder until a key was pressed in the PTY run. | `src/interactive/provider_setup/overview.rs:189,692,771` | Fixed for account file timestamp or size changes | `an_open_provider_page_updates_when_an_account_is_removed_elsewhere` |
| Low | With 92.74% used on the active account and 62.74% used on another, floating-point subtraction put the gap just below the inclusive 30-point threshold. No suggestion appeared. | `src/accounts.rs:158` | Fixed | `exactly_thirty_points_more_left_qualifies_with_fractional_usage` |

### Checks

- Seed `0x5eeda221` generated 30,000 Claude report JSON inputs with usage from 0 to 99.99%, in hundredths. Compared the footer and switch offer to the usage row. Of 289 positive balances below 1%, the footer rounded 129 to zero and the offer rounded 127 to zero. Across the whole run 437 cases disagreed, including rounding ties. The regression failed before the change and passed afterward. The focused library run passed 73 tests and the real terminal panel suite passed both tests.
- Repeating the 30,000 inputs after the change gave zero differences.
- Seed `0xc10c2026` generated 50,000 Codex JSON pairs of five-hour and weekly limits. Checked the usage row at the starting time, each reset, one hour before the start and one second after the start, in that order. Reference was the highest unexpired usage and the latest reset among exhausted windows. Of 250,000 readings, 37,149 had both exhausted. The original selected time was wrong 36,636 times and the displayed words differed 36,633 times. The regression failed before the change. The rerun had no differences, 74 focused library tests and both panel tests passed.
- Seed `0x1122eeff` saved and reloaded 4,000 real `accounts.json` lists of 2–13 entries with the same requested name, using ASCII, non-ASCII, combining marks, emoji and email forms. Ran 1,327 lists via add, 1,318 via add_as and 1,355 via rename. Compared in-memory and reloaded lists and counted distinct names. Before the change 1,755 lists changed, of which 1,688 contained duplicates. Afterward 66 changed and none contained duplicates. The real-file regression failed before and passed afterward, including suffix 10. The focused run passed 75 library tests and both panel tests.
- Ran the real offline binary in Python PTYs with pyte and temporary home and agent directories. At 120×36 the selected name, folder and “Used next” text were stale 1.5 seconds after the list changed. The integration regression timed out waiting five seconds for the new label before the fix. After the fix the regression passed with two consecutive edits. It requires Claude Code on PATH and runs explicitly with `cargo test --locked --test panel an_open_provider_page -- --ignored`. The 75 focused library tests and both default panel tests passed too.
- Post-fix PTY matrix at 60×18, 80×24, 100×30 and 120×36. Started in Usage, opened the provider page, moved to the second Claude account, then replaced the list three times without a keypress (3 → 2 → 1 → 3). All four runs showed the new names, dropped the previous ones and exited with status zero. The old path was initially visible at the three larger sizes and gone after removal.
- Seed `0xaaaa850030` generated 36,000 pairs of Claude usage reports or events around the suggestion threshold. Compared the suggested account to integer hundredths with gaps of 29.99, 30.00 and 30.01 points. Exactly 22,442 qualified. Before the change 2,253 were missed, all at exactly 30 points, with no false positives. The regression failed before the change. The same loop after the change had no mismatches. After removing the loops, 76 focused library tests and all three panel tests passed, including the separately invoked PTY regression.

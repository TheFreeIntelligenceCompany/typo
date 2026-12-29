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

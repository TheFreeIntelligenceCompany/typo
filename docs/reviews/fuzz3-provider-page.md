# Fuzz 3: provider page and model list

Branch `cloudy-cloud/732a5d9e`, 2026-12-29. One short turn. No provider, key or sign-in was used.

## What was run

| Target | Input | Result |
| --- | --- | --- |
| `panel::view::body` and `titled` (the page's list and detail), seed `0x5eedf003` | 76,800 renders: 400 random names, notes and details made of wide, combining, RTL, ZWJ, emoji, escape, NUL, tab and newline pieces; 0, 1 or 200 items; meters None, -1, 0.4, 99.6, 250, NaN; widths 1 to 220 (step 7), heights 1, 2, 5, 13, 30, 80; random selection (also out of range), scroll and search text | no panic; no body or final row wider than the width at widths of 34 or more (`MIN`) |
| Same loop, widths below 34 | not asserted: `titled` returns the "too small" screen there | the "199 more" row of `list_rows` is 17 wide at width 15; not reachable, so dropped |

The loop was removed, as asked. It took 230 s in a debug build.

## Findings

| Severity | Trigger | Where | Status | Test |
| --- | --- | --- | --- | --- |
| medium | Two accounts of one provider signed in with the same name at different domains (`alex@gmail.com`, `alex@work.org`) both showed as `Claude · alex@…` once the list was too narrow. The page's own comment said they "still differ where they differ". | `src/interactive/panel/view.rs` `shortened` | fixed: the start of the domain is kept while it fits | `accounts_with_one_name_at_two_domains_stay_apart_when_shortened` (failed before, passes) |
| low | A limit window of 60 minutes or 1440 minutes (Codex `limit_window_seconds` 3600 or 86400) was named "1 hours" or "1 days"; 0 minutes was "0 hours" | `src/plan_usage.rs` `Window::name` | fixed | `a_window_of_one_hour_or_one_day_is_named_in_the_singular` (failed before, passes) |

The fix for the first finding changed the footer-width assertion `Codex · me@…` to `Codex · me@exam…` in `a_long_name_gives_way_and_every_value_stays_whole`. The footer test `a_long_name_in_the_footer_leaves_room_for_the_limits` is unchanged and passes. `view::` and `accounts::` tests: 66 passed.

## Not fixed, seen in the code only

- `left_words` shows "100% left" for 99.5 to 99.99 left (used 0.01 to 0.5), while "Full until" needs left to be exactly 100. A little misleading, not tested.
- The time offset is one fixed number taken now, so a reset across a DST change is off by an hour. Not tested; it is how `balance::day` is designed.

## Not got to

The real binary in tmux; provider setup screens (`provider_setup/*`), `session_picker.rs`, `catalog.rs` and prices of zero, missing, tiny or huge; keys pressed while a list reloads; DST and year-change dates; 200 real accounts through `overview.rs`.

## Push

`git push` failed with a 403 (permission denied for the credential on this machine), so the commits exist only in the local repository.

## Round 2

Started `CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --lib --no-run`; it completed successfully in 1m 40s. On 2026-12-29, `interactive::panel::usage::tests::plan_rows_do_not_round_partial_availability_to_full` first failed against the old formatter: 99.5% and 99.99% remaining both rendered as `100% left`. The formatter now says `over 99% left` for partial values above 99% and below 100%, while exactly 100% remains `100% left`. The same test passed after the change.

| Severity | Trigger | Where | Status | Test |
| --- | --- | --- | --- | --- |
| low | A partially used limit with 99.5% or 99.99% remaining rounded to `100% left`, making it read as exactly full. | `src/interactive/panel/usage.rs:29` | fixed: values over 99% and below 100% read `over 99% left` | `plan_rows_do_not_round_partial_availability_to_full` (failed before, passes) |
| low | A positive per-million-token price of 0.0004 rendered as `$0.00`; a price of 1e100 expanded to a 300+ character fixed-point amount. | `src/session_picker.rs:1331` | fixed: sub-micro values and values at least 1e9 use scientific notation; other sub-milli values use up to six decimals | `model_prices_keep_tiny_and_huge_costs_distinguishable` (failed before, passes) |
| low | Two valid non-email account names, `Claude · Alex Work Account` and `Claude · Alex Home Account`, both shorten to `Claude…Account` at a 14-column title width. | `src/interactive/panel/view.rs:190` | not fixed: retaining the differing middle text needs list-aware disambiguation | `fuzz_round2_long_account_names_keep_their_distinction` (temporary test failed; removed, as no small local fix was clear) |

The model-list temporary loop used seed `0x6d6f64656c`: 3,000 generated lists (0, 1 or 200 items) and 145,636 returned rows checked against an independent two-field score calculation, across global, provider and missing tabs and scoped/unscoped modes. It included Unicode, emoji, RTL, combining marks, escape and tab text, phrase and regex queries, malformed regex and empty results. It checked clipping at all 220 widths for each generated sample (660,000 checks). It passed and was removed.

The price temporary loop used seed `0x7072696365`: 10,000 generated positive finite values plus zero, minimum normal, 1e-7, 0.0004, 0.0005, 0.0009, 0.001, 0.075, 1, 1e100 and `f64::MAX`. All retained a parseable price field and did not panic. Its diagnostic output exposed the tiny and huge formatting issue above. The loop was removed after the run.

`CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --lib` first ran 2,346 passed, 1 failed, 15 ignored: the new price formatter removed a significant trailing zero from `$0.60`. After preserving a two-decimal minimum, two full runs passed: each had 2,347 passed, 0 failed, 15 ignored. `cargo build --locked` also passed. The focused `prices_are_per_million_and_unknown_is_blank` and `model_prices_keep_tiny_and_huge_costs_distinguishable` tests passed in both full runs.

`cargo fmt --check --all` did not pass: rustfmt reported missing vendored module files and existing formatting diffs throughout unrelated files. I checked the added formatter and regression-test blocks separately and applied their rustfmt suggestions.

The built binary ran with `--offline` in a Python PTY (tmux was not installed). Temporary `auth.json` used `invented-offline-token`; `models-store.json` was `{}`; `models.json` named an `.invalid` address; `accounts.json` contained 200 Claude account records. A short capture showed `/provider` with those rows and `180 more`; separate captures showed the `/model` selector, `/usage` and `/panel usage`. A seeded PTY run (`0x7074793202`) stayed alive for 180 seconds while sending 4,462 key events, making 300 resizes across widths 1–220 and heights 1–80, and rewriting `models.json` 37 times. No panic or early exit was observed. No provider request was made.

DST/year-boundary balance dates and a live refresh key race were not specifically reached.

The 14-column account-name collision was reproduced by the temporary panel test above; both shortened results were `Claude…Account`. It was removed and not committed.

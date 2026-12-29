# Release check: 0.1.55

Branch `claude/release-check-0.1.55`, from `origin/main` at 6bdf6742 (two commits after the `freepi-v0.1.55` tag).
Nothing was released, tagged or merged.

**0.1.55 does not have the fixes of the last two release checks.** Pull requests #101 and #109 were not merged, so
`/coordinator` and `/aside` still have the faults described in [release-0.1.51.md](release-0.1.51.md). This branch
carries those fixes and replaces both pull requests.

**New in 0.1.55's changes:** `typo timp setup --help` installs and creates a wallet, and `typo timp reclaim --help`
or `--dry-run` really reclaims. A withdrawal that was already sent can be reported as "could not run", without its
transaction hash. A reply to a document comment can overwrite another document. Model or file text in the document
panel can send escape codes, clipboard writes included, to the terminal. All four are fixed here.

## The published copy

- `npm install --prefix <new folder> free-typo-code@0.1.55` installed. `--version` printed `0.1.55`.
- In tmux at 100x30 and 60x18, with no model: the first-start screens, the main screen, `/timp`, `/coordinator`,
  `/aside` and `/feedback`. The first screens were right. At 60 columns `/coordinator` cuts off its hints, one of
  the unmerged fixes.

## Test suite

- On the tag `freepi-v0.1.55`: 3109 passed, 0 failed, 24 ignored.
- On this branch: 62 result blocks, 3179 passed, 0 failed, 24 ignored.
- The ignored tests were not run.

## The unmerged fixes

Merged from `claude/release-check-0.1.51`, which includes the 0.1.46 fixes. Conflicts were in `src/editor.rs` and
`CHANGELOG.md`. One more change was needed: the document panel, added in 0.1.52, sent its comment requests without
counting their cost or checking the spending limit. It now does both
(`a_comment_sends_nothing_once_the_spending_limit_is_reached`, seen to fail without the fix). The 0.1.46 and 0.1.51
findings were not re-run one by one on the published copy.

The weekly agents fixes (pull request #110) are also unmerged and are **not** carried here.

## New findings (`git diff freepi-v0.1.51 freepi-v0.1.55 -- src vendor`)

One workflow of eight agents: two fuzzers, two readers, two refuters, two fixers. 36 findings were reported. The
refuters kept 25 and dropped 11: nine as duplicates or parts of another, two as intended or contrived. 24 are fixed
and one (30) partly. "Seen" says whether the test was run with the fix removed and failed.

### TIMP (real money on Base mainnet)

| # | Severity | Trigger and fault | Fix | Test | Seen |
| --- | --- | --- | --- | --- | --- |
| 10 | high | `typo timp setup --help` ran the remote installer and made a wallet; `reclaim --help` or `--dry-run` reclaimed | these take no argument; anything else does nothing | `help_and_unknown_arguments_do_nothing` | yes (CLI; `/timp` untested) |
| 27 | high | A slow or failing node after `/timp withdraw --confirm` had sent: "could not run", no hash, and the script could run again | hash known before sending and printed; a script that started is not rerun | `a_signing_script_that_started_is_not_run_again` | yes |
| 11 | medium | Own proxy or registry: its models were filtered away by the bundled mainnet policy | policy only for the bundled market | `a_proxy_of_the_user_keeps_its_models` | yes |
| 12 | medium | A failed verifier download said "installer finished" | reported as failed, with a next step | `a_download_that_fails_is_an_install_that_failed` | yes |
| 30 | medium | `/timp setup`, `reclaim`, `withdraw` freeze the screen, with no limit | **partly**: time limits on download, installer and reclaim | `an_installer_that_hangs_is_stopped` | yes |
| 31 | medium | The TIMP guide and skill said testnet by default | say Base mainnet and real money | none (docs) | - |
| 33 | low | The funding address came from a file that could be edited | derived from the key each time | `the_wallet_address_is_not_taken_from_a_file` | yes |
| 34 | low | `timp reclaim` got the node URL, which may hold an API key, as an argument | passed in the environment | script text only | no |
| 35 | low | A Sepolia node set only by `TIMP_RPC_URL` got the mainnet market | refused | `the_bundled_market_is_only_for_base` (the check, not its call) | yes |
| 36 | low | `/keeper` and `/proof` printed server text with escape codes | cleaned and capped | `what_a_server_says_cannot_drive_the_terminal` | yes |
| 14 | low | A non-ASCII letter right before a URL in an error crashed Typo (also in 0.1.51) | cut on a character boundary | `an_address_after_other_letters_is_shortened` | yes |

### Document panel

| # | Severity | Trigger and fault | Fix | Seen |
| --- | --- | --- | --- | --- |
| 1 | high | A late comment reply wrote document A's text into document B | dropped | yes |
| 3 | high | Escape codes in a document, title or reply reached the terminal | cleaned | yes |
| 2 | medium | A late reply undid the model's newer edits | not applied; says to send again | yes |
| 4 | medium | A large rewrite froze the screen for seconds to minutes | faster diff, cached rows | yes (cache untimed) |
| 5 | medium | `append` after closing the panel dropped the earlier text | kept | yes |
| 6 | medium | Deleted lines piled up with every update | shown once | yes |
| 7 | medium | A cut-off reply showed `{` as the answer | an error; larger limit for larger documents | yes |
| 20 | medium | A model update moved or dropped a comment being typed | kept, or the call is refused | yes |
| 8 | low | With no model the error did not say what to do | says to log in | yes |
| 21 | low | A comment edit never reaches the file, and nothing said so | says so | yes |
| 23 | low | Regular mode offered mouse actions that do nothing | hidden | yes |
| 24 | low | Paste and word-delete went to the hidden prompt | go to the comment | yes |
| 25 | low | `/resume`, `/fork`, `/import` lost the panel's theme | set again | yes |
| 26 | low | `/doc` did not take `~` or quotes, or say when there was nothing to reopen | does | partly: the two turn-time changes are untested |

The panel tests are in `src/doc_panel.rs` and, for 24 and 25, `tests/terminal.rs`.

Dropped and worth knowing: the TIMP verifier installer is a script fetched from the protocol repository's `master`
branch and piped into `bash` with no checksum. It runs only on an explicit setup command, so it was judged intended.
Pinning it is the owner's call.

## Behaviour changes to check

- `/timp` status screens now need a Python with `eth_account`, since the address is no longer cached.
- A comment on a large document may now ask for up to 32,768 output tokens (was 2,048). The spending limit applies.
- `typo timp setup|fund|status|reclaim` refuse arguments they used to ignore.

## Fuzzing

Throwaway seeded loops.

| Target | Inputs | Result |
| --- | --- | --- |
| Document panel: open, update, append, type, scroll, draw at widths 0-159 | 3,000 seeds of 15 operations; about 200,000 reply strings | findings above |
| Provider listings, TIMP error and URL handling | 60,000 | finding 14 |
| Reply-limit arithmetic | 20,000 | no fault |
| Built program: `/doc` in tmux; `typo timp` arguments; `--list-models` | by hand, about 20 runs | findings 10, 11 |

## Not covered

- No model, key, network, chain or wallet with money: no real comment reply, transfer, reclaim, proof or proxy start.
- The `timp` package was not run. For finding 34 an agent read its command-line source in a clone of the protocol
  repository, which is outside what this session was meant to read. The clone was deleted.
- Whether the addresses and measurements in `timp_mainnet_policy.json` are right.
- `/timp` in tmux, QR drawing, Ctrl+C during `/timp`, mouse clicks in the live panel.
- macOS and Windows.

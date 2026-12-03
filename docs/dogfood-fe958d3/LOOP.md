# Parity hunt loop: state and rules

Goal (user, 2026-11-28): keep finding harder edge cases until pi-port reaches
parity with official Pi 1.0.0. This replaces the hourly check (cancelled).

## Each round

1. Read `/Users/dennison/develop/pi-port-handoffs/ACK.md` (coordinator replies,
   ownership). Do not duplicate work the coordinator owns.
2. `git fetch origin main`; build the newest main from a `git archive` export in
   the scratchpad, save to `target/dogfood/<rev>/pi-port`, run `--version`,
   delete the scratch target. Skip building below 3 GB free.
3. Run `scripts/parity.py` (all rounds so far), then add a new, harder batch in
   an area not covered. Compare against official Pi, never against a guess.
4. Confirm each difference (rerun; rule out harness causes), then append one
   entry per difference to `RESULTS.md` (ID, branch/commit, path, command,
   observed Pi and Rust behaviour, requested action).
5. Update this file. Regression suites (`suite2.py`, `suite.py`,
   branch-summaries groups, history) at least every third round, one at a time.

## Rules

- Official Pi: `/tmp/pi-v100-darwin-reference/pi/pi`; source `/tmp/pi-v100-tag-current`.
- Do not edit tracked files in the shared checkout or other worktrees. Fixes go in
  my own worktree; do not push, merge or open pull requests unless the user asks.
- No software installs. Never print or copy the Morph key
  (`~/.config/pi-port-dogfood/morph.key`; models `morph-dsv41flash`,
  `morph-kimik31` only). No `/share` or `/bug`. Prefer the local mock.
- Other agents share this machine: watch disk space, delete only my own files.

## Rounds

1. Tools and malformed tool calls (`parity_cases_01_tools.py`, 145 cases).
2. Provider streams, stored sessions, CLI/config/templates
   (`02`-`05`, 174 cases). On `062fcf3`: 273 of 319 identical; findings posted
   (`ext-missing-01`, `utf16-01`, `utf16-02`, `history-args-01`,
   `wire-content-01`, `cli-messages-01`).

- Fix posted: `ext-missing-02`, `688d259` on `fix/missing-extension-paths`
  (`../pi-ext-missing`), awaiting integration. Check ACK.md next round.
  Coordinator integrated `wire-content-01`; working `history-args-01`,
  `cli-messages-01`, `utf16-*`.
- `scripts/parity_edit_history.py` is not mine (added by the coordinator side);
  leave it and any other file I did not write.

## Paused 2026-11-28 about 11:40 (user request)

The loop is stopped; no wake-up or cron job is scheduled. To resume, run `/loop`
with the same text as before.

Round 3-4 results on `5031a56` (see `pause-01` in RESULTS.md):

- `cross_resume.py`: 39/42 same; the rest is the known extra thinking entry.
- `parity_cases_06_apis.py`: only the `accept` header differs.
- `parity_cases_07_rpc.py`: rerun candidates with stdin held open before posting.
- `parity_cases_08_extensions.py`: 38 differences, unreviewed. Start here: read
  `/Users/dennison/develop/pi-port-handoffs/logs/parity-ext-5031a56.txt`, separate
  harness effects (ids, key order, product name), confirm, post.

`ext-missing-02` is published on main. Later ideas: parallel tool batches with
aborts, compaction thresholds, MCP error paths, interactive differences.

## Known differences already reported or owned

- Ordinary RPC prompt during an extension summary (coordinator: DF100/DF102).
- Fewer blank lines between transcript messages than Pi.
- /tree summaries replace the whole screen.
- Official binary differs from the documented behaviour (Rust is stricter):
  idle timeout, JSON stdout noise, terminal escape injection.

# Branch summaries: verification against Pi 1.0.0

Assignment: [branch-summary-agent-handoff.md](branch-summary-agent-handoff.md).
Observations were first taken on `37f60d1`, then the branches were rebased onto
`5c43d6f` and rerun. Upstream pin `a13d35a`, macOS arm64.

| Binary | sha256 |
| --- | --- |
| Official Pi 1.0.0 | `64abe2cd05b1ebab085934ce8bd31c49e26ac4e2aa658739d8f5100235ebe0a8` |
| Rust, original (`37f60d1`) | `51f7a0cb7ca377061289b07f1e54d0eabdb845ce0916468ea13ec06572ab299d` |

## The five cases

| Upstream case | Official Pi | Original Rust | Fixed Rust |
| --- | --- | --- | --- |
| `branch-summarization.test.ts:47` exactly 4096, no tool choice | pass | pass | pass |
| `branch-summarization.test.ts:68` exactly 1024 | pass | pass | pass |
| `branch-summarization.test.ts:88` tool call rejected | pass | pass | pass |
| `branch-summarization.test.ts:112` length stop rejected | pass | pass | pass |
| `branch-summary-extensions.test.ts:15` through `/tree` | pass | pass | pass |
| `branch-summary-extensions.test.ts:15` through `ctx.navigateTree` | pass | **divergence** | pass |

The first four run over both OpenAI chat completions and Anthropic Messages,
through `/tree`. The rejection cases also check that the session bytes are
unchanged, the requested `bash` call never ran and only one request was sent.

The upstream test names the abandoned leaf. Both binaries append settings
entries when a session is opened, so the comparison expects `fromId` to be the
entry current at navigation time and checks that it descends from the fixture's
last reply.

## Differences found and fixed

All observed on the original Rust binary and matched by official Pi after the fix.

| Behaviour | Original Rust | Pi, and Rust now |
| --- | --- | --- |
| `ctx.navigateTree` with an extension summary | saved an entry with no `type`, `fromId` or `fromHook`; no `branch_summary` in the session | complete `branch_summary` entry |
| `ctx.navigateTree` with `summarize: true`, no extension summary | error `Branch summarization is unavailable for this extension navigation` | default summarizer runs |
| `ctx.navigateTree` with `summarize: false` and a hook summary | summary saved | hook summary ignored |
| Hook `customInstructions`, `replaceInstructions`, `label` on that path | only `label` applied (code reading; the path could not summarize) | all applied |
| Successful reply with no text | `Empty compaction summary` | preamble-only summary saved |
| Provider rejection | `400: {...}` | `Branch summarization failed: 400: {...}` |
| Transient 503 | no retry | retried under the `retry` settings, with `summarization_retry_*` events |

Both navigation paths now build the saved entry in one function, which keeps
only the summary, details and usage from an extension's object.

## Compaction (follow-on, branch `verify/compaction-summary-failures`)

Compaction uses the same summarizer and had the same gaps. Checked with RPC
`compact` against official Pi.

| Behaviour | Before | Pi, and Rust now |
| --- | --- | --- |
| Transient 503 | `compact` fails | retried, with `summarization_retry_*` events (`source: compaction`) |
| Provider rejection | `400: {...}` | `Summarization failed: 400: {...}` |
| Successful reply with no text | `Empty compaction summary` | compaction saved |
| Length stop, tool call | rejected | unchanged, matches |

A failing turn-prefix summary is now labelled `Turn prefix summarization`, as in
Pi's source. No case drives that failure.

## Commands

```sh
cargo build --release --locked
for group in summarization extensions related compaction; do
  python3 tests/reference/branch-summaries.py /tmp/pi-v100-darwin-reference/pi/pi \
    target/release/pi-port "$group"
done
python3 tests/reference/run-reviewed-suites.py --candidate S3a0e421904 S05ab478618 \
  --upstream /tmp/pi-v100-tag-current --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --output /tmp/branch-summary-suites
```

Needs tmux. No API key. `reviewed.txt` and the case ledger are left to the
coordinator.

## Open at the original branch-summary check

- Cancelling a summary or its retry delay, on either navigation path.
- The text interactive mode shows while a summary retry is waiting.
- A summary started by `ctx.navigateTree` runs on the command thread, so RPC
  commands sent during it wait until it ends. Not compared with Pi.

## RPC abort and retry countdown

On macOS arm64, the previously reported 46 branch-summary comparisons and 13 interactive history checks passed again at `7b781fa`. The RPC server could still block on a summary started by an extension. With the provider held open, the Rust process accepted the abort only after saving the summary. Official Pi accepted the abort during the request.

At `06df554`, the RPC server handles navigation on its agent worker and continues reading commands. The comparison waits for both binaries to receive a provider request, sends an identified state inspection and abort before releasing that request, then inspects the persisted session. Both binaries report compaction in progress, cancel the extension operation, preserve the session bytes and original four messages, and accept a new navigation request in the same process. The successful control checks the resulting branch and its summary. The retry countdown fix from `9949128` is included.

Run the comparisons from the repository root with the official Pi 1.0.0 executable and a separately built Rust executable.

```sh
python3 tests/reference/branch-summaries.py "$PI" "$RUST" rpc
python3 tests/reference/branch-summaries.py "$PI" "$RUST" related
python3 tests/reference/interactive-turn-history.py "$RUST"
```

## RPC commands during extension navigation at `91e42b1`

The broader dogfood comparison starts a summary with `ctx.navigateTree`, holds the provider request or its retry delay, then sends each command to official Pi 1.0.0 and the Rust executable. It compares reply timing, extension notifications, provider calls, the saved summary count and final session state. The original four inspect/abort checks also pass, as do all 163 native Rust RPC tests on macOS arm64.

| Command during the summary | Observed behavior at `91e42b1` |
|---|---|
| `abort` | Both acknowledge immediately, report cancelled navigation, preserve the original session bytes and accept another navigation. |
| `new_session`, `switch_session`, `fork`, `clone` | Both acknowledge while the provider is held, cancel navigation and save zero summaries. |
| `abort_retry` during a summary retry delay | Both acknowledge immediately and keep the summary waiting for its retry. |
| Ordinary `prompt` | **Open.** Pi accepts the prompt during navigation and sends a second model request. Rust returns the manual-compaction error and sends only the summary request. |

At `91e42b1`, 20 of 21 scenarios matched. The previous published runtime (`fb8038b`) matched 15 of the 21 scenarios. Four session-replacement commands waited for the summary and persisted it, and `abort_retry` prematurely failed the summary. Those five differences were reproduced before applying the fix. The following commands replay the broader comparison or just the remaining difference.

```sh
python3 tests/reference/rpc-summary-commands.py "$PI" "$RUST"
python3 tests/reference/rpc-summary-commands.py "$PI" "$RUST" plain_prompt
```

## Ordinary prompts overlapping a branch summary

Main at `50758b8` still rejects the ordinary prompt during navigation. Candidate `9d62ab9` accepts it. Its original 21 stress scenarios and all 165 native RPC integration tests pass. The independent completion-order comparison below found a remaining difference, so the candidate is still under review.

| First request to finish | Official Pi 1.0.0 | Rust candidate |
|---|---|---|
| Ordinary prompt | The assistant finishes on the old branch. The later summary becomes the selected branch. | Matches, including the saved entry parents. |
| Branch summary | While the prompt is held, the summary is saved and selected, the navigation notification arrives, and `get_state` reports streaming with compaction finished. The later assistant reply is a child of that summary. | Waits for the prompt. It appends the assistant to the old branch and then selects the summary. The final visible conversation omits the assistant reply. |

Run the comparison from the repository root. It releases the two provider requests independently, reads the session before releasing the second request, and compares final message roles and persisted parent IDs. The ordinary prompt used here only requests text.

```sh
python3 tests/reference/rpc-summary-prompt-overlap.py "$PI" "$RUST"
```

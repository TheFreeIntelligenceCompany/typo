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

## Not covered

- Cancelling a summary or its retry delay, on either navigation path.
- The text interactive mode shows while a summary retry is waiting.
- A summary started by `ctx.navigateTree` runs on the command thread, so RPC
  commands sent during it wait until it ends. Not compared with Pi.

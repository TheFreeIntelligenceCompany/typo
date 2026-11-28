# Agent assignment: branch summaries in Pi 1.0.0

Own the five upstream cases in `packages/coding-agent/test/branch-summarization.test.ts` and `packages/coding-agent/test/branch-summary-extensions.test.ts`. Verify both official Pi and the Rust CLI through a real session. Fix any reproducible difference and return a reviewable branch. All five titles are currently open in the upstream case ledger.

## Start here

Work in a fresh checkout or a separate Git worktree of [dennisonbertram/pi-port](https://github.com/dennisonbertram/pi-port). This base includes the interactive fixes used for current dogfood testing. From an existing clone:

```sh
git fetch origin main
git worktree add -b verify/branch-summaries ../pi-branch-summaries 37f60d1
cd ../pi-branch-summaries
```

On the coordinator's Mac, these are the full paths:

| File | Absolute path |
| --- | --- |
| This assignment | `/Users/dennison/develop/pi-port/docs/branch-summary-agent-handoff.md` |
| Upstream summary-generation tests | `/tmp/pi-v100-tag-current/packages/coding-agent/test/branch-summarization.test.ts` |
| Upstream extension-summary test | `/tmp/pi-v100-tag-current/packages/coding-agent/test/branch-summary-extensions.test.ts` |
| Existing Rust terminal fixture | `/Users/dennison/develop/pi-port/tests/fixtures/tree_summary_errors.py` |
| Official Pi 1.0.0 executable | `/tmp/pi-v100-darwin-reference/pi/pi` |
| Tested Rust executable | `/Users/dennison/develop/pi-port/target/dogfood/37f60d1/pi-port` |

On another host, build the Rust checkout with `cargo build --locked` and use the official [Pi v1.0.0 release and source](https://github.com/earendil-works/pi/releases/tag/v1.0.0). Use a temporary agent directory and a local fixture provider. These cases need no account or API key.

## What to prove

| Upstream assertion | Evidence to collect from both binaries |
| --- | --- |
| Default summary request | For a model with an 8,192-token output limit, capture the summary request and assert exactly 4,096 requested output tokens. Confirm the request omits tool choice. |
| Low model limit | Repeat with a model limited to 1,024 output tokens. Assert exactly 1,024 in the request. |
| Model returns a tool call | Assert the full error text from upstream. Check that the tool never ran and the session acquired no summary. |
| Model stops at its output limit | Return partial text and a length stop. Assert the full upstream error text and verify that the partial summary was never saved. |
| Extension supplies the summary | Recreate the upstream four-message tree and its usage values. Navigate back to the root user message. Check the saved summary's null parent, abandoned leaf ID, hook flag, text and complete usage object. Confirm session totals of input 12, output 22, cache reads 30, cache writes 40, total 104 and cost 1. |

Start with [the existing Rust terminal fixture](../tests/fixtures/tree_summary_errors.py). Its cap check currently accepts any positive value up to 4,096, and its length-error check matches a prefix. Reuse its session setup where practical. A loopback HTTP recorder works with both executables, including the official binary's native HTTP client. Read each pinned upstream assertion before crediting a case.

## Return to the coordinator

Commit the runnable comparison, any necessary fix, and the two suite reports in the format used by [the reviewed suites](../tests/reference/upstream-suites/). Return the branch and commit SHA, exact commands, and a five-row pass/divergence/blocked table. For a fix, include observations from the original and corrected Rust binaries alongside official Pi. Return a concrete blocker for any inaccessible assertion. The coordinator will run your branch and update the global ledger.

# RPC: a branch summary that finishes during a navigation prompt

DF102. Official Pi 1.0.0 accepts an ordinary prompt while an extension's
`navigateTree({summarize:true})` waits for its summary. There are therefore two
lifetimes that can finish in either order: the summary request and the prompt
turn. This note records how the Rust CLI now matches Pi for both orders.

## Behaviour

| Order | Official Pi and Rust |
| --- | --- |
| Prompt finishes first | The prompt's assistant reply is the abandoned branch tip. The summary is attached to it (`fromId`), becomes the leaf, and the navigation notification fires after the summary request returns. |
| Summary finishes first | The summary is appended immediately at the abandoned leaf. `isCompacting` turns false and `get_messages` returns only the summary while the accepted prompt is still streaming. The prompt's assistant reply is then appended as a child of the summary. |

The second row is the case this branch fixes. Previously the Rust worker held
the summary until the prompt turn ended, so the summary was attached to the
later assistant reply and that reply fell off the active branch.

Implementation: the summary thread commits through the shared run journal
(`RunJournal.writer`) as soon as the summary value exists, then notifies the
server with `Input::NavigationCommitted` *before* handing the task result to the
navigation worker. The server reprojects entries/messages, clears
`isCompacting`/`navigating`, and resolves the extension's `ctx.navigateTree`
promise exactly once; `TreeNavigated` later skips the duplicate reply. Abort is
checked before propagating a summary error so `{cancelled:true}` survives even
when the summary request was cancelled.

## Verification

- `tests/reference/rpc-summary-prompt-overlap.py /tmp/pi-v100-darwin-reference/pi/pi <rust>`:
  both orders byte-identical (`prompt matched True`, `summary matched True`),
  including `bothHeld`, `oneHeld`, `final`, saved summary count, notes and
  transcript parent links.
- `tests/reference/rpc-summary-commands.py ... state messages abort abort_twice second_jump plain_prompt steer compact switch_session fork clone`:
  11 of 11 scenarios match.
- `tests/reference/branch-summaries.py ... rpc`: 4 passed, 0 failed.
- `tests/rpc.rs`:
  - `rpc_branch_summary_finishes_before_the_prompt_it_accepted`
  - `rpc_abort_cancels_the_held_summary_and_the_prompt_it_accepted`
  - `rpc_abort_after_the_summary_committed_keeps_the_summary`
  - `rpc_two_prompts_during_navigation_each_answer_once`
  - full suite: 169 passed, 0 failed.

Two prompts issued while the summary is held behave as in Pi: the first is
accepted and streamed; the second is rejected with Pi's
`streamingBehavior ('steer' or 'followUp')` error. Each id receives exactly one
response.

## Known gaps

- The `session_tree` extension event, `restore_tree_loadout` and
  `rebuild_session_history` still run only when the navigation worker regains
  control (after the prompt turn it accepted ends). Pi emits `session_tree` at
  commit time. RPC-visible state (`get_state`, `get_messages`, journal leaf) is
  already updated at commit, and `ctx.navigateTree` resolves then, so only an
  extension that listens for `session_tree` and inspects the agent during the
  still-running prompt can observe the difference.
- Turns triggered from that trailing extension hook (`run_triggered_messages`)
  after a commit still build their history from the pre-navigation agent state.
- A `prompt` sent while `isStreaming` is true remains "already processing"
  (DF100 behaviour, matches Pi). Only prompts accepted while the navigation is
  still the blocking owner become held turns.

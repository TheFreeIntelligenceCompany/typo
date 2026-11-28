# Tool argument history

Pi prepares a tool call twice: once for validation/execution and, for arguments
that its preparer mutates in place, implicitly again for the live assistant
message. The second effect is easy to miss because the prepared value is not
returned to the agent loop; it is the same object the loop still holds.

## Upstream mechanics

`packages/coding-agent/src/core/tools/edit.ts` `prepareEditArguments` handles
three compatibility shapes:

- `edits` as a JSON string: parse it into an array (or wrap a single edit).
- `edits` as a single object: wrap it in an array.
- legacy top-level `oldText`/`newText`: push an edit into `edits`, delete the
  top-level fields, and **return a new object** (`{...rest, edits}`).

The first two branches assign through `args.edits`; they mutate the caller's
object. The legacy branch replaces the object and therefore does not mutate the
caller.

`packages/agent/src/agent-loop.ts` `prepareToolCallArguments` calls
`tool.prepareArguments(args)` and returns a replacement only when validation
needs one. `prepareToolCall` keeps the **original** `toolCall` for execution.
The coding-agent persists the assistant message at `message_end`, before tool
preparation, then keeps the same message object in `currentContext.messages` and
`newMessages`. Consequently only in-place mutations are visible to later turns
and boundary events.

## Observed matrix

For a single assistant tool call, Pi 1.0.0 behaves as follows. "Raw" means the
model's original `arguments` object; "prepared" means the shape after the
in-place conversion.

| Shape | `message_end` / `tool_execution_start` / session | Live next request / `turn_end` / `agent_end` | Resume request |
| --- | --- | --- | --- |
| native `edits` array | raw | raw | raw |
| `edits` JSON string (array or single object) | raw | prepared array | raw |
| `edits` single object | raw | prepared array | raw |
| legacy top-level `oldText`/`newText` only | raw | raw | raw |
| legacy top-level plus native array | raw | raw | raw |
| legacy top-level plus JSON string | raw | `edits` prepared, top fields retained | raw |
| `edits` JSON string with invalid items (`"[1]"`) | raw | prepared `[1]` before validation fails | raw |
| `edits` not JSON, number, empty array, invalid item object | raw | raw | raw |

Notes:

- `tool_execution_end` never carries arguments; it has `isError` only.
- `message_start` carries Pi's live partial, including the original arguments
  plus `partialArgs`/`streamIndex`; `message_end` carries the original complete
  arguments.
- Resume replays the persisted session, so it always uses the raw shape even
  when the first live request used the prepared one.
- The prepared shape is also visible through `agent_end.messages`;
  `turn_end.message` and `agent_end.messages` share the live, prepared object.

## Rust implementation

- `src/tool_arguments.rs::prepare` is the full validation/execution shim. It
  performs the in-place conversions and then folds the legacy top-level fields
  into `edits`.
- `src/tool_arguments.rs::prepare_history` performs only the in-place subset.
- `src/agent.rs::prepare_history_arguments` runs after `record` (which writes
  the raw session entry and emits `message_end`) and before the live assistant
  is copied into `new_messages` and `self.messages`. It skips tools shadowed by
  an extension or MCP server, matching Pi's tool-registry lookup.
- `finish_turn` can no longer correlate the stored assistant entry by exact
  equality after the live mutation; it falls back to the timestamp shared by
  the stored entry and the live message.

The committed regression is `tests/history_args.rs`. It drives JSON mode with a
curl shim and asserts the raw/prepared split for `message_end`,
`tool_execution_start`, the stored session, the second live request, and a
resumed request.

## Verification

```sh
cd /Users/dennison/develop/pi-morph-queue-AUo9Ig/DF109-tool-history-args
CARGO_TARGET_DIR=/Users/dennison/develop/pi-morph-queue-AUo9Ig/.cargo-target-df109 \
  cargo test --locked --test history_args

python3 /Users/dennison/develop/pi-port/docs/dogfood-fe958d3/scripts/parity_edit_history.py \
  /tmp/pi-v100-darwin-reference/pi/pi \
  /Users/dennison/develop/pi-morph-queue-AUo9Ig/.cargo-target-df109/debug/pi-port
```

The differential covers 12 shapes and both the first run and resume. On base
`dcb03b8` it reports 5 differences; after the fix it reports 12/12 same.

## Follow-up: extension `prepareArguments`

The same in-place contract applies to extension tools, but Rust serialises
arguments across the extension host boundary. A probe extension doing
`args.extra = "set"; return args` leaves Pi's next request with
`{"original":1,"extra":"set"}` and Rust's with `{"original":1}`. An extension
that returns a new object keeps the raw arguments in both. Closing that gap
needs a host operation that returns the prepared object plus a write-back into
the live assistant history; it is not part of this fix. Probe:
`/tmp/ext_prepare_probe.py`.

# Extension session labels and entry projection

A Pi extension can read a label or custom entry immediately after appending
it. The host adds the new ID to the active projection, so `getBranch()`,
`buildContextEntries()`, and `buildSessionProjection()` see the same leaf.
A cleared label has an own `label` property with value `undefined` in memory.
JSON omits that property when the session is saved.

`buildSessionContext()` returns messages, thinking level, and model.
Labels and custom entries stay visible as source entries and add no model
messages. Branch, clone, and reopen comparisons check label timestamps and
the parents of entries that survive removal of an intervening label.

## Verification

```sh
python3 tests/reference/session-labels.py "$PI_EXECUTABLE" "$RUST_EXECUTABLE"
```

The probe compares both CLIs on separate JSONL sessions with fixed IDs.
It checks live extension reads, the saved records, a fresh process reopening
the session, and RPC fork and clone output. The registered command returns
immediately after inspecting the appended entries.

The in-memory Rust regression `custom_entry_between_messages_retains_identity_and_stays_out_of_model_context`
checks the same user, custom entry, assistant order as Pi's original save-entry
test. Both messages survive projection and retain their original order.

# Per-model thinking overrides — Pi 1.0.0

Pi 1.0.0 stores per-model thinking defaults in `modelThinkingLevels`, keyed by
the exact `provider/modelId` reference. `/settings` exposes this through
**Default thinking level per model** and a two-step submenu. The Rust port uses
the same labels, choices, precedence, and persistence.

```sh
cargo build --locked
python3 tests/reference/settings-thinking-parity.py \
  --port "$PWD/target/debug/pi-port" \
  --pi "$PI_BINARY"
```

The comparison starts both binaries in fresh PTYs against the same synthetic
model catalog and persisted settings. It reads selector frames, writes through
the submenu, restarts the process, sends ordinary prompts to a loopback
OpenAI-compatible recorder, and compares the recorded request bodies. No real
provider or credential is used.

Typo differs on one point: a level picked in the chat with `/thinking` or `Shift+Tab`
is also written here for the current model, so it survives a restart.

## Settings row

| UI text | Value |
| --- | --- |
| Label | `Default thinking level per model` |
| Description | `Override the default thinking level for specific models. Shift+Tab cycles in-session.` |
| Summary | `none` when the effective map is absent or empty; otherwise `N configured` |

The description displays the configured thinking-cycle shortcut. The comparison remaps it to F4. The summary uses the session’s merged global and project settings. Writes
always target the global user `settings.json`, matching Pi's
`setModelThinkingLevel` and `removeModelThinkingLevel`.

## Submenu

1. **Thinking level · per model** — `Step 1/2 · Select a model to configure`
   - Model rows are labeled `<id> [<provider>]`.
   - When an override exists, its level is shown on the row.
   - The current model is first, then the configured default model, then the
     remaining models grouped by provider.
   - Typing filters with Pi's whitespace/slash token fuzzy rules over the label
     and override level. `Enter` selects; `Esc` returns.
   - With no models available, the list shows `No models available` and
     `Log in to a provider or configure an API key first`.
2. **Thinking level · `<id> [<provider>]`** —
   `Step 2/2 · Select default thinking level for this model`
   - The active level has a check mark.
   - Levels use the same descriptions as the thinking selector.
   - A current override adds `(clear override)` with
     `Revert to global default (<level>)`.
   - `Enter` writes and loops back to step 1, clearing the search. `Esc`
     returns to step 1. Both paths put the cursor back on the current model.

Setting or clearing a level for the current model updates the live session.
Doing so for another model only persists the override. Clearing the current
model's override reverts to `defaultThinkingLevel`, falling back to `medium`.

## Persistence

For `provider/modelId`, setting a level writes:

```json
{
  "modelThinkingLevels": {
    "provider/modelId": "high"
  }
}
```

Clearing removes only that key. If the global map becomes empty, the
`modelThinkingLevels` key itself is removed. Unrelated settings are preserved.

A project-level override can remain visible after clearing the global key,
because the summary and startup path read effective settings, as Pi does.

## Precedence and requests

The observed startup precedence is:

1. explicit `--thinking`
2. a thinking level attached to the CLI model selection
3. the saved session level, for a resumed session
4. the per-model override, for a new session
5. `defaultThinkingLevel`
6. `medium`

For an OpenAI-compatible provider, a reasoning model sends
`reasoning_effort` with the effective level. `off` omits the field. A
non-reasoning model ignores overrides and explicit reasoning levels at request
time. `xhigh` and `max` are offered only when the model's `thinkingLevelMap`
enables them; otherwise an explicit request for either clamps to `high`.
`Shift+Tab` changes the current session only and does not rewrite the persisted
override.

The differential test covers:

- summary text for zero and one override;
- model ordering, labels, unfiltered arrow navigation, search, overrides, and provider scoping;
- the active-level marker and clear row;
- non-reasoning models showing only `off`;
- a model with `xhigh` and `max` disabled, including explicit `max`/`xhigh`;
- a model with `xhigh` and `max` enabled, including explicit `max`/`xhigh`;
- clearing, setting the current model, and restart precedence;
- extension reads of the updated override and removal of the last key via `pi.getSettings()`;
- request `reasoning_effort` after each path;
- the live footer level after setting, clearing, and cycling;
- in-session cycling versus restart.

## Known differences

- ASCII provider IDs have been compared. Pi sorts providers with
  `localeCompare`; the native port uses byte ordering, so provider ordering may
  differ for non-ASCII names.
- The port's generic selector chrome uses its existing ASCII marker and spacing
  rather than Pi's renderer. Labels, values, ordering, and behavior are
  compared; ANSI styling is not.
- The empty-catalog placeholder is implemented from Pi's source but is not
  exercised by the PTY comparison, because both test catalogs always expose
  synthetic models.

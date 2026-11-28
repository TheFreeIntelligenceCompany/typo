# Assistant message frames

Pi 1.0.0 ships `packages/ai/src/utils/assistant-message-frame.ts`: an encoder
that turns live `AssistantMessageEvent`s into compact, replayable frames and a
reducer that rebuilds the partial assistant message from those frames. The
public `@earendil-works/pi-ai` entry point re-exports both
(`packages/ai/src/index.ts:38`).

## Upstream call sites

At the pinned `v1.0.0` revision (`/tmp/pi-v100-tag-current`, commit `a13d35a`),
the only references to `AssistantMessageFrameEncoder`,
`reduceAssistantMessageFrames` or `AssistantMessageFrame` outside the test file
are the definition itself and that public re-export:

```sh
grep -rn "AssistantMessageFrame\|reduceAssistantMessageFrames" \
  --include=*.ts --include=*.tsx --include=*.js . | grep -v node_modules
```

No provider, agent loop, session store or TUI code consumes frames. Terminal
settlement (`done`/`error` events) is deliberately excluded from frames and is
persisted separately, so the native runtime does not need a frame encoder or a
frame reducer today. pi-port therefore exposes the upstream helpers as public
JS but keeps them out of the Rust event queue: `src/events.rs` has no encoder
and never re-reduces historical frames when it flushes.

If upstream later consumes frames in a runtime path, the Rust equivalent should
keep the per-block offset state the upstream encoder uses instead of replaying
history; the comment in `src/utils/assistant-message-frame.ts` ("per-block
offsets to avoid replaying deltas already visible") is the contract to port.

## Public surface

`vendor/pi-ai/assistant-message-frame.mjs` is the verbatim upstream encoder,
reducer and `parseStreamingJson` dependency plus `partial-json` 0.1.7, bundled
with esbuild. It is pure JavaScript: no imports, no subprocess, no retained
event history. Attribution and pinned source hashes are in the file header;
licenses are `vendor/pi-ai/LICENSE` (Pi) and
`vendor/pi-ai/LICENSE.partial-json` (partial-json).

Regenerate it from a pinned checkout (the script verifies every input hash and
the esbuild version before writing):

```sh
scripts/vendor-assistant-message-frame.sh /tmp/pi-v100-tag-current
```

`src/extensions/modules.json` (the shared extension-module manifest) packs it
as the `assistantMessageFrames` module. `build.rs` reads that manifest for every
embedded module, accepts an array of `{name, files}` entries or a
`name -> files` object, and fails the build if the public
`assistantMessageFrames` entry is missing. `src/extensions/host.cjs` pulls the
two exports out of the bundle's IIFE and re-exports them from the public
`@earendil-works/pi-ai` module, so `AssistantMessageFrameEncoder` and
`reduceAssistantMessageFrames` resolve exactly as they do on official Pi.

The earlier hidden-CLI design (`execFileSync` into a subprocess per encoded
event, replaying the complete event array each time, plus a Rust queue encoder
that re-reduced all frames on every flush) is gone: there is no native bridge,
no `PI_PORT_EXECUTABLE` handshake, and no frame bookkeeping in the event queue.

## Verification

`tests/fixtures/assistant-message-frames-public-extension.ts` replays all 20
cases from `packages/ai/test/assistant-message-frame.test.ts` through the
public package, using public production APIs only. The OpenAI Responses case is
the only adaptation: upstream imports the internal `processResponsesStream`
generator, while the public `openAIResponsesApi().streamSimple` reaches the same
parser through the normal provider stream; the fixture supplies a fake
loopback SSE response and intercepts `stream.push`.

The fixture also runs one non-upstream cost case: 20,000 text deltas against one
growing live partial. It checks that the encoder emits exactly the new delta
characters (no replay, no duplicated content), that no subprocess is spawned,
that encode plus reduce stay inside a 10 s budget and that heap growth stays
bounded, then records the measurements in the report.

```sh
CARGO_TARGET_DIR=/Users/dennison/develop/pi-morph-queue-AUo9Ig/target \
  cargo build --bin pi-port
python3 tests/reference/assistant-message-frames-public-suite.py \
  --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --rust /Users/dennison/develop/pi-morph-queue-AUo9Ig/target/debug/pi-port \
  --upstream /tmp/pi-v100-tag-current \
  --audit
```

`--audit` checks the 20 upstream titles and six `toThrow` assertions against
the pinned suite and checks that the shipped facade is the vendored pure helper
(attribution, pinned hash, no process bridge) and that the manifest packs it.
The report is written to `tests/reference/upstream-suites/S1447781930.json`;
`reviewed.txt` is intentionally not touched.

## Remaining gaps

- **Tool-call catch-up is upstream's algorithm.** While a tool call is behind
  the live partial, the vendored encoder parses the accumulated JSON delta
  string on every encode until it catches up. Real queued streams catch up
  within a delta or two, but a synthetic stream that keeps a start snapshot far
  behind the partial would do quadratic parse work. This is copied verbatim
  from upstream rather than "fixed", so the public API matches official Pi.
- **`parseStreamingJson` is still not public.** Upstream's index also exports
  `parseStreamingJson`, `repairJson` and `parseJsonWithRepair` from
  `json-parse.ts`. The vendored bundle contains the first one as a dependency
  but does not re-export it; pi-port's public `@earendil-works/pi-ai` surface
  has no JSON-parse helpers. This assignment did not widen that surface.
- **Types are not exposed.** The public surface is JavaScript; the
  `AssistantMessageFrame` union and other TS types are not available to
  extensions, matching the rest of pi-port's JS-only SDK modules.
- **Manifest coordination.** `src/extensions/modules.json` is the shared
  manifest the coordinator owns. This branch adds the `assistantMessageFrames`
  entry; if the coordinator's file lands first, resolve the add/add conflict by
  keeping their entries and appending this one. `build.rs` validates the entry
  by name, not by file list.
- **No downstream frame consumer to test.** Because upstream consumes frames
  nowhere, there is no pi-port session-projection or persistence path that
  reads them. The Rust queue's behaviour is unchanged from the base commit, and
  no native frame test is claimed.

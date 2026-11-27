# Markdown parity (D3)

## Scope

This handoff compares the production Rust Markdown renderer in
`src/interactive/markdown.rs` with the pinned upstream component suite:

- Upstream checkout: `/tmp/pi-v100-tag-current`
- Upstream revision: `a13d35a742c6ef8462812a28fbe1d8c8b7431c32`
- Suite: `packages/tui/test/markdown.test.ts`
- Node: `v24.21.0`
- Worktree branch: `pi-morph-queue-AUo9Ig/D3`
- Worktree base for the replay harness: `18fbbcb` (merge of main's CJK and
  wrapping reconciliation into the earlier D3 Markdown work)

The machine-readable evidence is
[`tests/reference/upstream-suites/D3.json`](../tests/reference/upstream-suites/D3.json).
It contains the suite, pin, rerun `argv`, all 81 case titles and source lines,
per-case status and evidence, and `generated_cases: []`.

## Result

All 81 upstream cases run on the Rust renderer. 80 are verified against the
original assertions; one callback/cache case is intentionally TypeScript-only.

| Group | Cases | Status |
| --- | ---: | --- |
| Transforms | 1 | TypeScript-only (real component; no Rust render cache) |
| Lists | 16 | verified |
| Tables | 15 | verified, including the 4 real-xterm cell/ANSI cases |
| Combined features | 1 | verified |
| LaTeX math | 12 | verified |
| Backslash escapes | 2 | verified |
| Pre-styled text (thinking traces) | 3 | verified, including the real-TUI reset case |
| Spacing after code blocks | 3 | verified |
| Spacing after dividers | 2 | verified |
| Spacing after headings | 2 | verified |
| Spacing after blockquotes | 2 | verified |
| Blockquotes with multiline content | 6 | verified |
| Heading with inline code | 4 | verified |
| Strikethrough syntax | 2 | verified |
| Links | 7 | verified, including OSC 8 hyperlink cases |
| HTML-like tags in text | 2 | verified |
| Streaming code fences | 1 | verified |

The table cases use the upstream `VirtualTerminal` and `TuiMainScreen` with
Rust-produced rows; they are not a hand-written substitute for terminal
behavior. The same is true for the pre-styled TUI reset case. The only open
case is `caches transformed Markdown by source and available width`, which
asserts the real component's `transform` callback and render-cache identity.
Rust has no render cache by design, so that case uses the actual upstream SDK
and is reported as `typescript-only` rather than claimed as Rust parity.

## How the suite is replayed

`tests/reference/run-markdown-suite.mjs` runs the unmodified pinned suite twice:

1. **Pi pass.** The suite imports the real `packages/tui/src/components/markdown.ts`.
   A facade records every `render(width)` request together with the source,
   padding, theme prefixes, options, default style, and hyperlink capability.
   The original assertions decide the upstream verdicts.
2. **Rust batch.** The requests are written as JSON, and
   `src/interactive/markdown/upstream.rs::upstream_suite_adapter` (a test-only
   `#[ignore]` test) builds the production `Markdown` struct for each request
   and writes back its rows. Missing dependent inputs are added in further
   batches, up to 32 rounds.
3. **Rust pass.** The same suite runs again with `Markdown` replaced by a
   facade whose `render` returns the Rust rows. All other imports are the real
   upstream modules, including `node:test`, `VirtualTerminal`,
   `TuiMainScreen`, `getCell`, `setCapabilities`, and the test themes. The
   assertions are byte-for-byte the pinned originals: whitespace, trimming,
   ANSI attributes, callback counts, and terminal cells are unchanged.
4. **Verdicts.** A custom reporter records `test:pass`/`test:fail` events per
   case. A Rust failure keeps the failing assertion's message, operator,
   actual, and expected text and is marked `divergent`; the runner never swaps
   in a narrower assertion. A failure in the Pi pass makes the comparison
   `blocked` because no trustworthy baseline exists.

Theme colors are passed to Rust as the literal SGR prefix produced by the
upstream theme function (using a sentinel probe), and the Rust renderer applies
its own attributes around them. The default text style is passed the same way.
`transform` callbacks are the one behavior that stays in TypeScript.

## Commands and timing

The approved driver rebuilds the Rust test binary from the report's
`{rust_tests}` placeholder and runs the report `argv`:

```sh
CARGO_TARGET_DIR=<queue>/target/D3 \
python3 tests/reference/run-reviewed-suites.py \
  --candidate D3 \
  --upstream /tmp/pi-v100-tag-current \
  --repo /Users/dennison/develop/pi-morph-queue-AUo9Ig/D3 \
  --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --output /tmp/d3-reviewed
```

The last candidate run reported:

- setup (including `cargo test --no-run`): **0.49 s**
- suite wall time: **1.06 s**
- end-to-end wall time including setup: **1.57 s**
- report breakdown: **0.45 s** Pi pass, **0.07 s** Rust batch, **0.42 s** Rust pass

The report `argv` runs the same harness directly:

```sh
{python} tests/reference/markdown-suite.py \
  --upstream {upstream} \
  --suite {suite} \
  --rust-tests {rust_tests} \
  --output tests/reference/upstream-suites/D3.json
```

`{rust_tests}` is the compiled `pi-port` test binary; the harness invokes it as
`--ignored --exact interactive::markdown::upstream::upstream_suite_adapter`.

## Reconciliation with main

D3 was merged with main before the final replay so that the comparison uses the
newer display-row and table-width behavior:

- `394bea8` — Pi space and CJK token boundaries on soft-wrapped display rows.
- `99b91f7` — replay original upstream suite assertions on batched Rust results
  and use `crate::width::visible_width` for table columns.

The merge had no conflicts. Post-merge table rendering uses the production
`visible_width` implementation, and the baseline `cargo test --bin pi-port
--locked markdown::` still passes.

## Gaps and boundaries

- **Render cache.** The Transforms case is the only TypeScript-only verdict.
  Rust does not cache rendered Markdown, so cache identity is not claimed.
- **Trailing padding.** Upstream `Markdown.render` pads each row to the
  requested width; Rust returns content-sized rows. This is not hidden in the
  replay: the original assertions either trim trailing spaces, inspect visible
  text, or let `TuiMainScreen` pad the viewport. No assertion was narrowed to
  accommodate it.
- **LaTeX surface.** `latex.rs` is a focused port of the constructs exercised
  by the upstream TUI and this suite, not all of `packages/tui/src/latex.ts`.
  Unsupported or incomplete syntax deliberately falls back to the trimmed raw
  source, matching the upstream fallback path. All 12 pinned LaTeX cases pass.
- **Generated cases.** The pinned suite contains no generated titles, so
  `generated_cases` is `[]`; the report still lists all 81 observed titles.

The earlier manually enumerated harness
(`tests/reference/markdown-parity.py` and
`src/interactive/markdown/parity.rs`) is retained as focused regression
coverage. It is not the source of the report verdicts; the replay runner above
is authoritative.

## Verification

- `python3 tests/reference/run-reviewed-suites.py --candidate D3 ...`:
  exit 0, 80 `verified`, 1 `typescript-only`, 0 `divergent`, 0 `blocked`.
- `cargo test --bin pi-port --locked markdown::`: both Markdown tests pass
  (`table_columns_fit_terminal_cells_and_fall_back_at_tiny_widths` and
  `parity::upstream_markdown_suite`); the adapter is additionally exercised by
  the replay runner.

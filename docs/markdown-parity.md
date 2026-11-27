# Markdown parity (D3)

## Scope

This handoff compares the production Rust Markdown renderer in
`src/interactive/markdown.rs` with the pinned upstream component suite:

- Upstream checkout: `/tmp/pi-v100-tag-current`
- Upstream revision: `a13d35a742c6ef8462812a28fbe1d8c8b7431c32`
- Suite: `packages/tui/test/markdown.test.ts`
- Node: `v24.21.0`
- Worktree branch at measurement: `pi-morph-queue-AUo9Ig/D3`
- Worktree revision at measurement: `27e0bf4383c9c7b5a546c46421ca2156bf28192e` (plus the
  uncommitted D3 changes described below)

The machine-readable evidence is
[`tests/reference/upstream-suites/D3.json`](../tests/reference/upstream-suites/D3.json).
It contains all 81 case titles, group names, upstream and Rust source line
numbers, per-side status, kind, verdict, command lines, exit codes, setup and
run timings.

## Result

All 81 upstream cases passed and all 81 have a matching Rust parity case.

| Group | Cases | Verdict |
| --- | ---: | --- |
| Transforms | 1 | verified (callback contract; see caveat) |
| Lists | 16 | verified |
| Tables | 15 | verified (11 core, 4 xterm cell/ANSI checks) |
| Combined features | 1 | verified |
| LaTeX math | 12 | verified (suite subset) |
| Backslash escapes | 2 | verified |
| Pre-styled text (thinking traces) | 3 | verified (1 xterm reset check) |
| Spacing after code blocks | 3 | verified |
| Spacing after dividers | 2 | verified |
| Spacing after headings | 2 | verified |
| Spacing after blockquotes | 2 | verified |
| Blockquotes with multiline content | 6 | verified |
| Heading with inline code | 4 | verified |
| Strikethrough syntax | 2 | verified |
| Links | 7 | verified |
| HTML-like tags in text | 2 | verified |
| Streaming code fences | 1 | verified |

Case kinds: 64 core text/layout assertions, 12 LaTeX, 1 callback-only, and 4
xterm-only SGR/cell assertions.

## Commands and timing

Run both sides, including Cargo setup, with the shared driver:

```sh
python3 tests/reference/markdown-parity.py \
  --upstream /tmp/pi-v100-tag-current \
  --worktree . \
  --output tests/reference/upstream-suites/D3.json
```

The driver sets `CARGO_TARGET_DIR=<queue>/target/D3` so this assignment does
not contend on the queue's root target lock. It runs:

```sh
# upstream, cwd /tmp/pi-v100-tag-current
node --test --test-reporter=tap packages/tui/test/markdown.test.ts

# Rust, cwd this worktree
CARGO_TARGET_DIR=<queue>/target/D3 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=4 \
  cargo test --bin pi-port markdown::parity -- --nocapture
```

The recorded run took 6.341 s end to end: 3.478 s upstream and 2.401 s Rust
wall time (including Cargo setup; the runner itself reported 123 ms), plus
driver overhead. Warm runs of the already-built Rust runner alone are under
100 ms.

## What was compared

The Rust runner is one batched, data-driven test in
`src/interactive/markdown/parity.rs`. It reuses the upstream case titles,
source inputs, widths, Unicode text, theme attributes, and asserted visible
output. It drives the production `Markdown` renderer, not a reimplementation of
the assertions.

Core cases compare exact visible text or the exact strings the upstream test
asserts. Table cases check wrapped column layout and cell contents. LaTeX cases
compare rendered layout lines, including fractions, matrices, operators with
limits, and fallback behavior. Xterm cases parse the emitted SGR stream into
cells and inspect the foreground color, default-color flag, bold, dim and
underline attributes at the same plain-text columns as the upstream
`VirtualTerminal` assertions. OSC 8 hyperlink escapes are stripped before
byte-to-column mapping.

Implementing these cases changed the production renderer in these areas:

- GFM bare-URL and email autolinking before Markdown parsing, with `mailto:`
  destinations left to the link path.
- Partial closing code-fence stabilization for streaming output.
- Ordered-list marker preservation and source-aware gaps between loose items.
- Wrapped-list indentation for multi-digit markers and nested lists.
- Task-list markers, blockquote-in-list composition, and quote-style
  continuation rows.
- Strict `~~` strikethrough; single tildes remain literal.
- Preserved backslash escapes when requested.
- Theme-driven table headers, quoted table borders, and wrapped link styling
  without leaking color or attributes into borders or neighboring cells.
- LaTeX extraction and Unicode layout in `src/interactive/markdown/latex.rs`,
  including display/inline math, matrices, fractions, limits, and raw-source
  fallback for unsupported or pending input.
- Reset/reapply of pre-styled text after inline elements and after each output
  row, including a styled-false path that emits no ANSI escapes.

## Deferred and TypeScript-only evidence

- **Render cache:** the Transforms case is a callback/cache identity test.
  Rust has no Markdown render cache by design, so the parity case verifies the
  width-dispatch contract (both widths call the transformer and return the
  expected text) rather than cache identity. This is marked `callback` in the
  JSON and is not claimed as byte-for-byte cache parity.
- **xterm emulation:** four cases are marked `xterm-only`. The Rust runner
  models SGR state and visible cells, but not TUI viewport padding or terminal
  line wrapping. The upstream `VirtualTerminal` run remains the evidence for
  those terminal semantics.
- **LaTeX surface:** `latex.rs` is a focused port of the upstream constructs
  used by the upstream TUI and this suite, not all 1,506 lines of
  `packages/tui/src/latex.ts`. Unsupported syntax intentionally falls back to
  the trimmed raw source, which is the upstream fallback behavior.
- **Styled output width:** Rust lines are not space-padded to the requested
  width; upstream component output is. Assertions therefore compare content,
  wrapping, and attributes rather than trailing padding.

## Verification

- `python3 tests/reference/markdown-parity.py ...`: exit 0, 81/81 verified,
  no duplicate or missing Rust titles.
- `cargo test --bin pi-port markdown -- --nocapture`: both Markdown tests pass;
  the parity runner reports `SUMMARY passed=81 failed=0`.

# Default interactive footer

Pi 1.0.0 renders a built-in footer below the editor when no extension installs
a custom footer. The Rust port now does the same in regular and fullscreen TUI
modes.

## Ownership and refresh

- `src/footer.rs` snapshots the footer data from `Agent`: cwd/home, git branch,
  what the conversation is about, cumulative usage/cost, latest cache-hit rate, context usage,
  selected and routed models, provider count, subscription status, and
  auto-compaction.
- `Editor` rebuilds its widget rows from that snapshot before each read and
  after editor commands. By default, Typo aligns the built-in footer horizontally
  with `editorPaddingX` (default `1`, matching `outputPad: 1`) via
  `Footer::render_padded` and adds `fullscreenBottomMargin` (default `1`,
  configurable `0..=2` in `/settings`) blank breathing row(s) below the footer
  in fullscreen mode. Setting `editorPaddingX: 0` and `fullscreenBottomMargin: 0`
  restores flush edge-to-edge layout. Inside a Git checkout it checks `.git/HEAD` up to once
  per second while idle. Outside a checkout the footer can wait for keyboard input.
  Available providers are counted when the session, scope or credentials change.
- `Widgets::new` inserts the built-in footer ahead of extension statuses. An
  extension footer replaces the whole footer line group, including statuses,
  matching Pi's `FooterComponent` replacement semantics. An empty custom footer
  also suppresses the built-in footer and statuses.
- Extension status text is sorted by key, whitespace-sanitized, joined, and
  truncated with a dim ellipsis. A path too long for the line loses its start first (`…`), so the folder and branch stay readable (Typo differs from Pi here).
- The session name is not in the footer, as it is in Pi: the line above the message box shows it, or else
  what the first message of the current branch asks for (`Session::headline`), shortened to the window.

## Parity rules implemented from upstream

- `formatCwdForFooter` only abbreviates the home directory and its descendants.
- Token totals include assistant messages, tool results, `usage` entries,
  branch summaries, and compactions. Costs use `usage.cost.total`; cache-hit
  rate is the latest assistant `cacheRead / (input + cacheRead + cacheWrite)`.
- Context is `(input + output + cacheRead + cacheWrite) / contextWindow` on the
  active branch. Unknown post-compaction usage renders `?/<window>`.
- Stats line: `↑in ↓out Rcache Wcache CHrate $cost` (or `(sub)`), then the
  context percentage, then ` (auto-compact)` when auto-compaction is enabled.
  Warning is above 70%, error above 90%. On a narrow footer the short form
  drops ` (auto-compact)` before it gives up the model name.
- Permission mode, in front: `ask me first` (or `ask when risky`, `look only`), or
  `run freely` for Run freely (`unrestricted`), which is the first thing dropped
  when the line does not fit.
- Right side: model id, ` • <thinking>` for reasoning models, and
  ` → <physical model> • <level>` when a virtual model routed elsewhere.
  The provider prefix `(provider)` appears only when more than one provider is
  available and the full line still fits.
- Width handling ports `truncateToWidth`: ANSI/OSC 8 aware, grapheme-width
  aware, keeps padding right-aligned, truncates only the model side when the
  stats side fits, and closes hyperlinks before resets.
- The indexed system theme uses default foreground + faint for `dim`, and ANSI
  palette 3/1 for warning/error. File themes keep their CSS colors.

## Verification

```sh
cargo test --locked --bin pi-port footer::tests
python3 tests/fixtures/widgets.py /path/to/pi-port
python3 tests/reference/footer-parity.py /path/to/official/pi /path/to/pi-port
```

`tests/reference/footer-parity.py` is a TRUE-PTY differential against official
Pi 1.0.0. It compares footer rows by text and canonical SGR cells in regular and
fullscreen modes for startup, a completed turn, model/thinking changes, session
naming, context warning/error colors, a non-default branch, disabled
auto-compaction, provider prefixes, and extension statuses.

The default run uses the indexed system palette in regular mode and the named dark theme in fullscreen mode. A terminal reporting its RGB palette can produce different system-theme colors. Reproduce that outstanding difference by appending `--reported-palette` to the comparison command.

Live branch switching has a separate limitation:
official Pi's `fs.watch` branch watcher does not fire for every HEAD replacement
on macOS, while the Rust port also refreshes the branch on idle polling.

## Upstream tests not ported wholesale

`packages/coding-agent/test/footer-data-provider.test.ts` has 8 reftable/watcher
cases. Branch discovery (including `.git` worktree files and `.invalid` HEAD
fallback through `git symbolic-ref`) and detached HEAD are implemented and
unit-tested. Reftable watch/debounce/retry internals are intentionally not
ported: the Rust footer reads HEAD directly and refreshes on idle, so it does
not expose a `FooterDataProvider` watcher API to test.

`packages/coding-agent/test/footer-width.test.ts` has 11 cases. Direct unit
coverage exists for home/sibling abbreviation, wide session and model/provider
lines, routed physical model display, latest cache-hit display, and Kimi
subscription costs; PTY coverage exists for stats after a turn,
multi-provider, warning/error, and auto-compaction states. The remaining
upstream cases assert internal cached-total invalidation and auth-file-derived
subscription flags, which the Rust implementation recomputes per snapshot
rather than caching, or need a live OAuth fixture. The shared case ledger was
not edited.

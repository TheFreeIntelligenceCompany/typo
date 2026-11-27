# Terminal Markdown parity

The reference is `packages/tui/test/markdown.test.ts` from Pi 1.0.0 at `a13d35a742c6ef8462812a28fbe1d8c8b7431c32`. Of its 81 original cases, 80 pass against Rust's native renderer. The [case receipt](../tests/reference/upstream-suites/D3.json) records each title, source line and result.

The runner executes the pinned assertions first against Pi's Markdown component, then against rows produced by Rust for the same render requests. The second pass uses the native renderer and never calls Pi to produce an answer. The comparisons cover nested lists, tables, backslash escapes, LaTeX, links, styling and streaming fragments. Several upstream assertions trim padding or inspect selected text, so a pass proves the assertion as written.

The transform-cache case is still open. Pi invokes the supplied callback with the available width and caches the transformed text. For the first render Pi returns `source 76` and the native adapter returns `source`. Public extension-host construction, raw row padding, and background styling require separate comparisons.

To replay from a checkout with Rust dependencies and the built, pinned Pi checkout available, set `PI_UPSTREAM` to that checkout and `PI_BINARY` to the official executable and run

```sh
python3 tests/reference/run-reviewed-suites.py \
  --upstream "$PI_UPSTREAM" --pi "$PI_BINARY" \
  --output /tmp/pi-markdown-review D3
```

The replay checks the recorded per-case verdicts and fails if they change. Run `markdown-suite.py` with `--result` to save its detailed results. Regenerating the checked-in receipt requires an explicit `--output`.

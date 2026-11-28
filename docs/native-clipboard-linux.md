# Native Linux clipboard (X11) — verification

This branch adds the Linux arm of Pi's native clipboard fallback:
`src/clipboard_native_linux.rs` is a safe-Rust X11 client that reads the
`CLIPBOARD` selection directly, with no Node host, shared library, prebuilt
`.node`, or `unsafe` code. It is reached only after the existing external
commands fail, preserving Pi's Linux order:

1. `termux-clipboard-get`, `wl-paste`, `xclip`, `xsel` (unchanged), then
2. native X11 fallback for text and images.

The specification is the pinned upstream helper
`packages/tui/native/linux/src/linux-platform-x11.c` and its acceptance suite
`packages/tui/test/native-clipboard-linux.test.ts` at tag `v1.0.0`
(`a13d35a742c6ef8462812a28fbe1d8c8b7431c32`, MIT, Copyright (c) 2025 Mario
Zechner). The upstream C fixture and helper headers are copied verbatim under
[`tests/fixtures/upstream-tui/`](../tests/fixtures/upstream-tui/README.md) for
the acceptance test only; the runtime never links or compiles them.

## Environment

All runs below used the isolated Debian 12 **aarch64** container
`df92-native-linux-clipboard` (Rust 1.92), with the worktree bind-mounted at
`/workspace`, `CARGO_TARGET_DIR=/tmp/pi-target-df92`, and no Node in the image.
The container provided `cc`, XCB headers, `Xvfb`, `xclip`, `xsel`, `wl-copy`,
`wl-paste`, and Weston 10. Weston's headless backend has no seat and cannot
serve `wl-copy`, so the Wayland test runs Weston's X11 backend inside a private
Xvfb.

## Rust acceptance test

[`tests/clipboard_native_linux.rs`](../tests/clipboard_native_linux.rs) starts a
private Xvfb and, where needed, Weston; writes selections with real `xclip`, the
verbatim upstream C owner, or real `wl-copy`; and reads them through a
re-executed child that includes the production module. It never mocks the
clipboard and does not add a production debug hook. Missing display
dependencies are reported and skipped, or fail when
`PI_CLIPBOARD_ACCEPTANCE_REQUIRED=1`.

Command (container, three consecutive runs):

```sh
CARGO_TARGET_DIR=/tmp/pi-target-df92 \
PI_CLIPBOARD_ACCEPTANCE_REQUIRED=1 \
cargo test --locked --test clipboard_native_linux -- --nocapture
```

Result: **13 passed, 0 failed, 1 ignored** (the ignored item is the child
helper), stable across three runs, about 4.6 s each.

The coordinator reran the display suite on Linux arm64 with display dependencies required. It passed 15 tests, including the new 50 MiB boundary and recovery checks. The one ignored entry is the subprocess entry point used by the tests.

| Upstream case | Rust evidence |
| --- | --- |
| X11 incremental metadata validation | `clipboard_native_linux::tests::validates_incremental_property_metadata_before_accumulating`; upstream C fixture `metadata` prints `validated` |
| Latin-1 `STRING` | `reads_utf8_latin1_and_large_incremental_text_and_images` |
| `TARGETS` refused, text fallback | `reads_utf8_string_when_targets_is_refused` (upstream `direct-text` owner) |
| Empty / text-only selections have no image | `empty_selections_and_text_only_selections_have_no_image` |
| Unicode + 4 MiB incremental text/image | `reads_utf8_latin1_and_large_incremental_text_and_images` |
| Transfer disconnect / timeout are errors | `transfer_timeout_and_disconnect_are_errors_within_the_deadline` |
| Partial transfer timeout, text and image | `partial_incremental_transfer_times_out_and_the_next_read_recovers` |
| Invalid metadata after partial data, text and image | `invalid_incremental_metadata_is_an_error_and_the_next_read_recovers` |
| Stalled connection setup stays bounded | `stalled_connection_setup_is_unavailable_within_the_deadline` (real TCP X11 setup, 2 s deadline) |
| Native unavailable without a display | `native_available_requires_display` |
| Wayland command path still works and native stays off | `wayland_external_commands_read_private_selections_without_native_x11` (private Weston, real `wl-copy`/`wl-paste`) |

All X11 reads assert the native backend was available; the Wayland reads assert
it was unavailable, so external commands remain the Wayland path.

## Upstream C suite (reference)

The verbatim upstream suite was also run in the same container with Node
v24.22.3 and the published linux-arm64 prebuilt `.node`:

```sh
cd /tmp/upstream-tui
node --test --test-reporter=spec test/native-clipboard-linux.test.ts
```

Result: **16/16 passed**, including the cases with no synchronous Rust
analogue: concurrent reads, process exit, worker-thread exit, and JS
event-loop responsiveness. This confirms the reference implementation and the
container's display stack, not that the Rust port implements Node worker
semantics.

## Existing Rust tests

```sh
CARGO_TARGET_DIR=/tmp/pi-target-df92 cargo test --locked --bin pi-port clipboard
```

covers the clipboard image/text decision logic and the native module unit tests
(**33 passed, 0 failed**, 663 filtered out).

## Known gaps

- **Node worker semantics are not ported.** Rust reads synchronously; concurrent
  reads, process-exit cleanup, worker-exit cleanup, and JS event-loop
  responsiveness have no analogue here. DF93 owns async paste scheduling and
  input-loop changes. The Rust deadline tests cover the transfer itself.
- **Wayland is intentionally external-command only.** Upstream's native helper
  is X11-only; `wl-paste` remains the Wayland path.
- **Unix-socket connect is not deadline-bounded.** The TCP setup path uses
  `connect_timeout` and is tested with a stalled server; a local X11 Unix socket
  connect is expected to fail or succeed immediately, as with the xcb worker.
- **`~/.Xauthority` lookup is best-effort.** It reads `MIT-MAGIC-COOKIE-1`
  entries and matches the display number and common local/wild families, but
  does not resolve remote host addresses the way libxcb does. An empty
  `XAUTHORITY` is used as-is rather than falling back to `~/.Xauthority`, and
  the Unix socket path is `/tmp/.X11-unix/X{number}` only (no abstract socket
  or alternate socket directory). Xvfb tests use no authority.
- **Leak assertions have no direct analogue.** Upstream checks that partially
  received buffers are freed on invalid metadata and timeouts; Rust's `Vec`
  ownership makes that automatic, so the acceptance test asserts the error and
  recovery instead of measuring allocations.
- **50 MiB selection limit.** The incremental transfer accepts the last byte
  up to 50 MiB and rejects the next byte without changing the recorded size.
  On a private Xvfb display, a 50 MiB plus one byte selection returned an
  error. The same reader then read the following owner's text.
- **Only aarch64 was executed.** The module gates on x86_64/aarch64 like
  upstream, and the code is endian-checked for the little-endian setup reply,
  but an x86_64 display run was not available in this container.
- **Only the Linux backend changed.** macOS/Windows native paths, external
  command ordering, shells, stdin handling, and shared compatibility ledgers
  are untouched.

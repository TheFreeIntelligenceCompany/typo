# Upstream TUI clipboard fixtures

Test-only copies of the Pi 1.0.0 Linux clipboard helper and its X11 acceptance
fixture, kept verbatim so the Rust acceptance tests can drive the same X11
selection owner as `packages/tui/test/native-clipboard-linux.test.ts`.

- Upstream tag: `v1.0.0` (`a13d35a742c6ef8462812a28fbe1d8c8b7431c32`)
- Upstream paths:
  - `packages/tui/test/fixtures/clipboard-x11-test.c`
  - `packages/tui/native/linux/src/linux-platform-x11.c`
  - `packages/tui/native/linux/src/clipboard-worker.h`
  - `packages/tui/native/clipboard.h`
  - `packages/tui/native/napi.h`
- License: MIT, Copyright (c) 2025 Mario Zechner. The upstream notice is
  reproduced in [`LICENSE`](LICENSE); the repository's own `LICENSE` covers the
  Rust port.
- SHA-256:
  - `clipboard-x11-test.c`: `31ec958a65ccbac9d80fb58e15d95402baf04880e718b505de8671c29ba2398e`
  - `linux-platform-x11.c`: `4b355976f1e40c087a606689e218e9e2eb39b9caeb6c7318938ab1f9434759e7`
  - `clipboard-worker.h`: `a4a670338d49e97002e4ffb9c0e22e28e9536938ec182d7beb7fa8f69856cd81`
  - `clipboard.h`: `e9c420915ee63594eb42687364324b33d487e269a84aba58f7b1c1103dc9d2a2`
  - `napi.h`: `3ef7b32eb0b6f4227cea85a521a1dc4cb68f2db070c600bf845a3905bcfd8f13`

The Rust runtime does not link or compile this C code. `tests/clipboard_native_linux.rs`
compiles the fixture only in the opt-in Linux display acceptance test; without a
C compiler and XCB headers that test reports the missing dependency and skips.

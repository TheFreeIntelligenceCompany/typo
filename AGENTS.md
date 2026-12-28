# AGENTS.md

Instructions for AI coding agents working in this repository (`typo`).

## Ownership

**You own the codebase you are working on.**

- Take end-to-end responsibility for correctness, reliability, security, UX polish, and long-term maintainability—not just the minimum diff for the immediate prompt.
- Diagnose root causes instead of papering over symptoms. If a test fails, a command exits unexpectedly, or an invariant is broken in the area you touch, inspect why and fix it properly.
- Leave the code, tests, and structure cleaner and easier to reason about than you found them, while keeping changes focused and well-scoped.

## Documentation After Every Change

**After every change, update the documentation.**

Code and docs must stay in sync in the same commit/PR. Whenever you add, change, or remove behavior, check and update every applicable surface:

- **User guides & overview:** `README.md`, `docs/GETTING_STARTED.md`, `docs/CONFIGURATION.md`
- **Architecture & protocol docs:** `docs/ARCHITECTURE.md`, `docs/RPC_AND_EMBEDDING.md`, and relevant deep-dive specs under `docs/architecture/`
- **In-binary help & machine schemas:** `src/help.txt`, slash-command descriptions/completions (`src/editor_completion.rs`), tool schemas, and `typo --describe` (`src/lib.rs`)
- **Changelog / handoff notes** when cutting releases or shipping major milestones

Do not consider a task complete until the documentation accurately reflects the new behavior.

## Core Repository Standards

- **Memory safety:** `unsafe_code = "forbid"` in `Cargo.toml` — never introduce `unsafe` in `src/`.
- **Runtime model:** `typo` is intentionally `tokio`-free (OS threads, blocking I/O, `popol`/`rustix` polling, `curl` with `--config -` stdin so credentials never appear in `argv`).
- **Locked builds & tests:** Use `cargo build --locked` and `cargo test --locked`. Never commit untracked scratch artifacts or credentials.
- **Pi 1.0.0 parity:** Preserve compatibility across CLI flags, interactive TUI (regular & fullscreen), RPC JSONL, Pi v3 sessions, and JS/TS extensions.
- **Security & ToS compliance:**
  - Never scrape third-party OAuth tokens, spoof vendor headers, or bypass vendor Terms of Service (e.g., Google Antigravity Section 6 prohibits third-party harness access and must stay excluded).
  - Never pass secrets on command lines (`argv`); use `0600` files or scrubbed environment variables and reap spawned process groups cleanly.
- **Never simulate or mock anything:** no simulated, demo, fake or mock modes in the product, and no mocks, stubs or fake servers in tests or verification. Run the real thing: the real binary, real providers, real sandboxes and real processes. If a real dependency isn't available (not signed in, no key), say so and ask the user to connect it; do not substitute a simulation. Simulated runs make testing impossible because they pass while the real path is broken.
- **Interface:** every screen follows `docs/UX_RULES.md`. Read it before adding or changing a dialog, message or key.
- **Verification:** Run targeted and regression tests (`--lib` and relevant integration suites under `tests/`) after every change before committing or reporting completion.

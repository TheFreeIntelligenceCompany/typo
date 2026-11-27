# Pi 1.0.0 parity handoff

The goal is an independent Rust CLI owned by dennisonbertram, with credit to Mario Zechner and the Pi contributors. The reference is the upstream [Pi 1.0.0 tag](https://github.com/earendil-works/pi/tree/v1.0.0). Match observable behavior across the CLI, protocols, provider adapters, and JavaScript/TypeScript compatibility surface. Measure performance using the same inputs in release builds. Use upstream tests to guide the port and verify the Rust executable against the reference.

## Verified so far

- The full macOS Rust suite passed 674 tests before the agent-directory migration was added. A separate opt-in live OpenRouter text completion passed. The default Cargo run skips that live test.
- The previous Windows unit run passed 191 tests under Wine. Windows console and runtime checks performed under Wine cover individual behaviors. Native Windows still needs its own run.
- Direct Pi 1.0.0 comparisons verified OpenAI-compatible fresh text prompts, seven image cases, and resumed sessions with both legacy string messages and arrays of text blocks. The image checks covered transcript records and provider request bodies. Four upstream OpenAI Completions test files passed 21 tests on the TypeScript reference.
- An earlier macOS release benchmark measured median improvements of 30.2× for the version command, 21.1× for a validated HTML export, and 28.9× for RPC startup, get_state, and exit. These results cover those three workloads on that machine.
- The apparent difference with opening an explicit session path comes from a Pi startup migration. Pi moves legacy JSONL directly under the agent directory into the default per-project sessions folder. Files outside the agent directory reopen normally. A macOS comparison confirmed that the port moves the old transcript intact and matches Pi when opening the now-vacant old path. The Node build of Pi under Wine leaves the original file in place because upstream constructs an invalid Windows destination. A comparison under Wine confirmed the Rust implementation follows that behavior. The standalone Windows Pi binary hit a Bun startup failure under Wine.

## Remaining verification

1. **Finish verifying the startup migration.** Run the full suite on this snapshot and confirm repeat startup, filename collisions, malformed first records, custom session directories, and explicit paths. The regression fixture checks that migration happens before session lookup and that a colliding destination preserves both transcripts. Other test fixtures keep normal transcripts in subdirectories so they exercise resume, fork, RPC, editor, and export behavior without triggering legacy migration. Validate the Windows behavior on native Windows. Audit the other migrations in upstream `packages/coding-agent/src/migrations.ts` for uncovered compatibility behavior, The remaining migration inventory includes legacy OAuth and API keys, commands-to-prompts, managed binaries, keybindings rewrites, and deprecation warnings for old extension directories.
2. **Finish the platform matrix.** Run the full suite on native Linux and Windows, retaining macOS as a third gate. Compare both terminal modes and RPC on each platform. Cover subprocess cancellation, shell selection, terminal restoration, file URLs, drive and UNC paths, Ctrl+C, and resize and paste behavior. Where Wine or a PTY fixture covers an individual case, record the native platform result separately.
3. **Expand live provider checks.** Repeat OpenRouter with streaming, a tool round trip, and resume. Run representative direct OpenAI, Anthropic, and Gemini, then cover the other advertised provider transports as credentials and endpoints permit. Record model, scenario, and result. Use loopback fixtures for reproducible error, retry, cancellation, and request-shape tests. Use environment credentials for live calls.
4. **Close the upstream compatibility inventory.** Map tests in upstream `packages/coding-agent/test`, `packages/agent/test`, `packages/ai/test`, and `packages/tui/test` to Rust tests, differential runs, or an explicit reason a test exercises TypeScript internals. Prioritize full RPC event ordering and IDs, session migrations and branching, compaction and recovery, uncommon TUI/editor behaviors, extension hooks and custom rendering, package and SDK surfaces, MCP discovery and authentication, Code Mode, and provider-specific stream and tool handling. Use exact reference and candidate comparisons where behavior is deterministic.
5. **Repeat release benchmarks and audit the deliverable.** Re-run the CLI benchmarks against the official v1.0.0 binary after the final compatibility changes. Measure memory and end-to-end representative workloads before making broader speed claims. Verify attribution and distribution metadata, revision-pinned tests, cross-platform builds, and the published repository snapshot.

## Commands

```sh
cargo test --locked --no-fail-fast
cargo build --locked --release
python3 benchmarks/cli.py /path/to/pi-v1.0.0 target/release/pi-port
cargo test --locked --test openrouter_live -- --ignored
```

The live test reads `OPENROUTER_API_KEY` from the environment. Use an isolated Pi agent directory and throwaway transcripts for reference comparisons. On Windows, use the native executable from a Windows terminal and record the terminal and shell used.

The parity work keeps Pi’s JavaScript/TypeScript compatibility in scope. Branding changes, a Rust plugin ecosystem, and closer integration with model serving or cloud sandbox orchestration are future projects.

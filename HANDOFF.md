# Pi 1.0.0 parity handoff

The goal is an independent Rust CLI owned by dennisonbertram, with credit to Mario Zechner and the Pi contributors. The reference is the upstream [Pi 1.0.0 tag](https://github.com/earendil-works/pi/tree/v1.0.0). Match observable behavior across the CLI, protocols, provider adapters, and JavaScript/TypeScript compatibility surface. Measure performance using the same inputs in release builds. Use upstream tests to guide the port and verify the Rust executable against the reference.

## Verified so far

- The full macOS Cargo suite passed 685 tests at revision `da99663`, including all 125 RPC tests. Both ignored live OpenRouter tests passed in a separate run at the same revision. The expanded repeat-start migration regression passed separately. The opt-in live OpenRouter smoke test passed earlier. After the migration, both the Rust port and the standalone Pi 1.0.0 reference passed a live OpenRouter run with `openai/gpt-4o-mini` covering streaming, a read-tool round trip, and resume. The same live streaming, file-read tool, and resume scenario passed both CLIs with OpenRouter models `google/gemini-2.5-flash` and `anthropic/claude-haiku-4.5`. The streaming and resume scenario is an opt-in Rust integration test, and the default Cargo suite skips live calls.
- The full Linux arm64 Cargo suite passed 681 tests at revision `0f49246` in a Debian Bookworm container with Rust 1.92, Node.js 24.11.1, and ripgrep. Two live-provider tests were ignored by design.
- The full Linux x86-64 Cargo suite also passed 681 tests at revision `0f49246`. A native arm64 toolchain cross-built the x86-64 binaries, which ran under QEMU user emulation. Python, Node.js and the shell fixtures ran in the arm64 container. A separate build using an emulated GCC driver failed inside that driver.
- The Windows build passed all 191 unit tests under Wine after the session migration change. Windows console and runtime checks performed under Wine cover individual behaviors. Native Windows still needs its own run.
- Direct Pi 1.0.0 comparisons verified OpenAI-compatible fresh text prompts, seven image cases, and resumed sessions with both legacy string messages and arrays of text blocks. The image checks covered transcript records and provider request bodies. Four upstream OpenAI Completions test files passed 21 tests on the TypeScript reference.
- With the startup compatibility changes, the macOS release benchmark measured medians of 307.64 ms → 9.57 ms for the version command (32.2×), 347.17 ms → 18.31 ms for validated HTML export (19.0×), and 345.47 ms → 11.52 ms for RPC startup, get_state, and exit (30.0×). The separate peak RSS pass measured 121.50 → 7.06 MiB, 128.62 → 10.80 MiB, and 133.00 → 13.09 MiB, respectively. Each workload used 11 measured samples per CLI.
- The apparent difference with opening an explicit session path comes from a Pi startup migration. Pi moves legacy JSONL directly under the agent directory into the default per-project sessions folder. Files outside the agent directory reopen normally. A macOS comparison confirmed that the port moves the old transcript intact and matches Pi when opening the now-vacant old path. The Node build of Pi under Wine leaves the original file in place because upstream constructs an invalid Windows destination. A comparison under Wine confirmed the Rust implementation follows that behavior. The standalone Windows Pi binary hit a Bun startup failure under Wine.
- The global and project legacy `commands/` directories now migrate to `prompts/` and work with normal prompt discovery. The Rust regression verified migration, symlinks, and preservation when a destination exists. Reference comparisons verified the migrations on macOS and under Wine.

- Pi and Rust both moved legacy managed binaries to `bin/`, preserved installed copies, and left custom tools alone across repeated startups on macOS. All 66 Rust resource tests passed after this change.

- The Pi 1.0.0 and Rust CLIs produced byte-identical migration output for all 59 legacy keybinding names in a macOS fixture with a BOM, custom bindings, and conflicting current names. All 41 terminal tests and 66 resource tests passed.

- The legacy credential migration matches Pi on macOS for mixed sources, existing auth, malformed OAuth, and empty source settings. The Rust port publishes the new credential file before cleaning up the legacy sources. Auth command, resource, and terminal tests passed.

- The legacy extension-directory warnings and single-key acknowledgment matched Pi in a macOS pseudoterminal. The Rust regression verifies terminal input flags after exit. All 42 terminal tests and 66 resource tests passed, and the Windows target cross-built.

- Fresh-profile auth storage matched Pi in ten macOS command scenarios, including a failed session lookup and read-only auth checks. Both Windows CLIs created the same empty auth file under Wine. The Rust implementation uses its existing locked writer to publish the file without replacing credentials.
- Five upstream TypeScript test files passed 45 tests. Six additional upstream Anthropic provider files passed 46 tests with one skipped. Rust provider integration filters passed 12 Anthropic, three Google, and four Gemini tests on macOS. These are local fixture results. These covered auth storage, auth checks, keybinding names, configuration values, and session migration. The Rust CLI coverage in those areas includes credential and startup tests in `tests/auth_command.rs`, transcript upgrades in `tests/sessions.rs`, and the keybinding migration regression in `src/keybinding_config.rs`. A CLI differential matched all five credential inputs with and without refresh, including literal uppercase values, environment references, and command references. The read-only check returns stored command references verbatim and matched Pi across six malformed credential shapes. Refresh-enabled checks now match the six tested malformed credential shapes, including non-string API keys and an OAuth grant without an expiry. A further eight malformed expiry cases matched Pi in a macOS differential run. Eight nested-array and numeric-string expiry cases also matched Pi. Continue auditing other malformed refresh inputs. Upstream API-level lock cancellation and shared-read semantics still need a case-by-case compatibility audit.

## Remaining verification

1. **Finish the startup migrations.** The session regression covers repeat startup, filename collisions, malformed first lines, and unrelated JSONL files. Confirm session and prompt migration on native Windows. Verify legacy credential migration on native Windows. Verify the interactive legacy extension-directory acknowledgment on native Windows.
2. **Finish the platform matrix.** Run on native Windows and retain the macOS and Linux arm64 gates. Repeat the Linux suites after compatibility changes and run on a native x86-64 host. Compare both terminal modes and RPC on each platform. Cover subprocess cancellation, shell selection, terminal restoration, file URLs, drive and UNC paths, Ctrl+C, and resize and paste behavior. Where Wine or a PTY fixture covers an individual case, record the native platform result separately.
3. **Expand live provider checks.** Run representative direct OpenAI, Anthropic, and Gemini, then cover the other advertised provider transports as credentials and endpoints permit. Record model, scenario, and result. Use loopback fixtures for reproducible error, retry, cancellation, and request-shape tests. Use environment credentials for live calls.
4. **Close the upstream compatibility inventory.** Map tests in upstream `packages/coding-agent/test`, `packages/agent/test`, `packages/ai/test`, and `packages/tui/test` to Rust tests, differential runs, or an explicit reason a test exercises TypeScript internals. Prioritize full RPC event ordering and IDs, session migrations and branching, compaction and recovery, uncommon TUI/editor behaviors, extension hooks and custom rendering, package and SDK surfaces, MCP discovery and authentication, Code Mode, and provider-specific stream and tool handling. Use exact reference and candidate comparisons where behavior is deterministic.
5. **Repeat release benchmarks and audit the deliverable.** Re-run the CLI benchmarks against the official v1.0.0 binary after the final compatibility changes. Measure memory and end-to-end representative workloads before making broader speed claims. Verify attribution and distribution metadata, revision-pinned tests, cross-platform builds, and the published repository snapshot.

## Commands

```sh
cargo test --locked --no-fail-fast
cargo build --locked --release
python3 benchmarks/cli.py /path/to/pi-v1.0.0 target/release/pi-port
cargo test --locked --test openrouter_live -- --ignored
```

Pass `--peak-rss` to the CLI benchmark for an instrumented memory run. Linux requires GNU time at `/usr/bin/time`. Run without the flag for wall-time measurements without the timing wrapper.

The live test reads `OPENROUTER_API_KEY` from the environment. Use an isolated Pi agent directory and throwaway transcripts for reference comparisons. Install Node.js and ripgrep for the full Linux fixture run, along with the build and HTTP dependencies. On Windows, use the native executable from a Windows terminal and record the terminal and shell used.

The parity work keeps Pi’s JavaScript/TypeScript compatibility in scope. Branding changes, a Rust plugin ecosystem, and closer integration with model serving or cloud sandbox orchestration are future projects.

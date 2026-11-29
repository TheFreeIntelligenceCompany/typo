# Typo

**Typo** is a fast, lightweight, standalone Rust coding-agent harness (MIT licensed).

> **Origin & Attribution:** Typo started as an independent Rust port of [Pi 1.0.0](https://github.com/earendil-works/pi/tree/v1.0.0) by Mario Zechner and the Pi contributors — in our view, the best harness design in the TypeScript ecosystem. We used Pi's battle-tested session format, provider adapters, RPC protocol, and compatibility surface as the v1 foundation for a new Rust harness built for speed, portability, and massive concurrency. See [LICENSE](LICENSE) and upstream notices under `vendor/`, `assets/`, and `tests/reference/LICENSE`.

---

## Vision & Purpose

The future of AI software engineering doesn't match the harnesses we have today. Tomorrow's machines and clusters will run **thousands of subagents simultaneously at extreme speeds**, powered by models serving **thousands of tokens per second**.

Today's agent harnesses are not built for that world:
- They are too heavy on their own, consuming hundreds of megabytes of RAM and hundreds of milliseconds just to boot.
- They aren't engineered for ultra-low-latency, high-throughput inference loops or ephemeral harnesses spun up per micro-task.

People often argue that harness speed doesn't matter because LLM latency dominates. **We believe that assumption is temporary.** As inference speeds approach ordinary API latency and models emit dense, rapid decision streams, harness overhead becomes the bottleneck — especially when spinning up ephemeral agents across embedded devices, cloud sandboxes, and high-density servers.

**Typo is built for that future:**
- **v1 (Now):** A complete, fast, low-memory Rust port of Pi 1.0.0 — portable across macOS, Linux, Windows, and ARM/embedded targets, with ~8 ms startup, ~7–14 MiB RSS, full-screen themed TUI (`obsidian` pure-black/off-white default + `ember`, `nord`, `paper`, `system`), interactive `/provider` & `/setup` wizards, and an **embeddable in-process Rust library SDK** (`typo::AgentBuilder`, `typo::AgentSession`, `typo::CustomTool`).
- **Next on the Roadmap:**
  - **Native peer-to-peer harness messaging:** Transparent harness-to-harness communication across sandbox infrastructure and separate machines so swarms of Typo instances can coordinate large bodies of work directly.
  - **Cross-language native bindings:** Thin `napi-rs` (Node/Bun/TS), `PyO3` (Python), and C FFI bindings on top of Typo's Rust SDK alongside today's `--mode rpc` process embedding.
  - **Lean sandbox builds & native Rust extensions:** Make the Node.js/JS compatibility layer optional and grow the first-class native Rust tool/extension ecosystem.

---

## Key Capabilities

- **Single native binary, zero async runtime bloat:** Written in Rust (`unsafe_code = "forbid"` in the root crate) with ~8 ms cold start and ~7–14 MiB RSS on small/RPC workloads.
- **Four execution modes:** Fullscreen & regular interactive TUI, single-shot `-p` print mode, `--mode json` event stream, and `--mode rpc` duplex JSONL server for embedding in orchestrators and sandboxes.
- **Multi-provider out of the box:** OpenAI Responses & Codex WebSocket, OpenAI-compatible Chat Completions, Anthropic Messages, Google Gemini & Vertex AI, Amazon Bedrock ConverseStream, Azure OpenAI Responses, Mistral, OpenRouter, Cloudflare Workers AI, OpenCode, GitHub Copilot, Kimi, xAI, Meta, and Radius.
- **Built-in coding tools + MCP + Code Mode:** `read`, `write`, `edit` (jsdiff-aligned), `bash`/`powershell`, `grep`/`find`/`ls`, stdio & Streamable HTTP MCP with OAuth and `tool_search`, plus sandboxed QuickJS WASM Code Mode.
- **Tree-structured JSONL sessions:** Persistent branching, `/fork`, `/clone`, `/tree`, automatic & manual context compaction, and self-contained HTML transcript export.

---

## Quick Start

### Prerequisites
- **Rust 1.89+**
- **`curl`** on `PATH` for HTTPS transport
- *(Optional)* **Node.js 24+** only if running JS/TS extensions or Code Mode scripts

### Build & Run

```sh
cargo build --locked --release
```

Run an interactive terminal session or a single-shot prompt:

```sh
export OPENROUTER_API_KEY="your-key"

# Interactive fullscreen TUI
./target/release/typo

# Single-shot print mode
./target/release/typo -p --provider openrouter --model openai/gpt-4o-mini "Summarize this repository"

# Streaming JSONL events
./target/release/typo --mode json --no-session @README.md "List the main CLI modes"

# Duplex RPC mode (for orchestrators / sandboxes)
./target/release/typo --mode rpc
```

You can also use `OPENAI_API_KEY` (`--model openai/gpt-5.5`), `ANTHROPIC_API_KEY` (`--model anthropic/claude-opus-4-8`), `GEMINI_API_KEY` (`--model google/gemini-3.1-pro-preview`), `MISTRAL_API_KEY`, or configure any custom OpenAI-compatible endpoint in `~/.typo/agent/models.json`.

---

## Documentation

| Guide | What It Covers |
|---|---|
| [Getting Started](docs/GETTING_STARTED.md) | Installing, authenticating providers (`/login` & API keys), interactive shortcuts, slash commands, and sessions |
| [Configuration Reference](docs/CONFIGURATION.md) | `TYPO_AGENT_DIR` (`~/.typo/agent`), `settings.json`, `models.json`, `mcp.json`, `keybindings.json`, project trust, context files, prompts, and skills |
| [RPC & Embedding Guide](docs/RPC_AND_EMBEDDING.md) | Driving Typo programmatically via `--mode rpc` and `--mode json` for automation and cloud sandboxes |
| [Architecture Overview](docs/ARCHITECTURE.md) | Rust module layout, tool scheduler, session tree, provider transports, and the current JS extension boundary |
| [Runnable Examples](examples/README.md) | Self-contained offline & live examples covering print mode, tools, JSON streaming, RPC, sessions, HTML export, MCP, and extensions |

For historical Pi 1.0.0 parity tracking and verification evidence, see [HANDOFF.md](HANDOFF.md), [RELEASE_AUDIT.md](RELEASE_AUDIT.md), and [docs/upstream-case-reconciliation.md](docs/upstream-case-reconciliation.md).

---

## Performance

Measured on Apple Silicon macOS against the official standalone Pi 1.0.0 binary using isolated profiles and strict output validation (`benchmarks/cli.py` and `benchmarks/extended.py`):

| Workload | Pi 1.0.0 (Reference) | Typo Release | Improvement |
|---|---:|---:|---:|
| `--version` (median of 11) | 256.12 ms / 123.05 MiB | **8.15 ms / 7.19 MiB** | **31.4× faster / 17.1× less RAM** |
| Export 1,000-msg session to HTML (11 runs) | 260.88 ms / 129.89 MiB | **12.48 ms / 12.11 MiB** | **20.9× faster / 10.7× less RAM** |
| RPC start + `get_state` + exit (11 runs) | 308.51 ms / 139.59 MiB | **11.04 ms / 14.17 MiB** | **28.0× faster / 9.9× less RAM** |
| End-to-end loopback agent + `read` tool (5 runs) | 352.12 ms / 147.75 MiB | **42.71 ms / 12.98 MiB** | **8.2× faster / 11.4× less RAM** |
| 20,000-msg session resume + `get_messages` (5 runs) | 355.04 ms / 180.88 MiB | **121.23 ms / 118.00 MiB** | **2.9× faster / 1.5× less RAM** |

> *Note:* None of the workloads above spawn the optional Node.js extension host. Re-run benchmarks on your hardware with `python3 benchmarks/cli.py /path/to/pi target/release/typo` and `python3 benchmarks/extended.py /path/to/pi target/release/typo`.

### Sandbox Lifecycle Benchmarks (Startup & Close-Out)

For ephemeral cloud sandboxes and high-density subagent swarms, both **time-to-ready (startup)** and **clean teardown (close-out)** directly bound how fast harnesses can be spun up and reclaimed. Measured on Apple M1 Pro (macOS, `rustc 1.92.0`, `target/release/typo` with `--no-extensions --offline --no-session`) via `python3 benchmarks/lifecycle.py target/release/typo`:

| Lifecycle Metric | Runs | Median | p95 | Min | Notes |
|---|---:|---:|---:|---:|---|
| CLI cold process (`--version`, spawn → exit) | 20 | **6.43 ms** | 7.39 ms | 5.84 ms | Full process spawn + stdout + exit |
| Headless RPC startup (spawn → `get_state` ready) | 20 | **8.53 ms** | 17.87 ms | 7.85 ms | Peak RSS **11.91 MiB** |
| Headless RPC close-out (stdin EOF → clean exit `0`) | 10 | **1.32 ms** | 3.94 ms | 1.30 ms | Runs `session_shutdown` + flush |
| Headless RPC close-out (`SIGTERM` → clean exit) | 10 | **1.37 ms** | 3.43 ms | 1.12 ms | Graceful signal unwind |
| **10× parallel RPC swarm** — all 10 ready | 5 | **30.18 ms** | 30.56 ms | 27.04 ms | ~3.0 ms amortized startup / agent |
| **10× parallel RPC swarm** — all 10 close-out (EOF) | 5 | **2.94 ms** | 3.00 ms | 2.36 ms | Full 10-agent lifecycle: **33.12 ms** |
| Fullscreen TUI startup (PTY → prompt ready) | 10 | **110.70 ms** | 112.32 ms | 110.21 ms | Includes 100 ms OSC terminal palette probe |
| Fullscreen TUI close-out (`/exit` → terminal restored) | 10 | **2.08 ms** | 2.73 ms | 1.65 ms | Exits alt-screen, pops Kitty stack, exit `0` |

> Re-run on your machine or sandbox image with `python3 benchmarks/lifecycle.py target/release/typo`.

---

## Testing & Verification

```sh
# Full offline Rust unit + integration suite (~1,390 tests; requires Python 3 for PTY fixtures)
cargo test --locked --no-fail-fast

# Run the offline in-process Rust SDK embedding example (native Rust tool, zero Node.js)
cargo run --locked --example rust_embed

# Run all self-contained offline CLI/RPC/MCP/extension examples end-to-end
python3 examples/run_all.py

# Opt-in live OpenRouter end-to-end test (requires network + OPENROUTER_API_KEY)
cargo test --locked --test openrouter_live -- --ignored
```

---

## Attribution & Licenses

- **Typo** is © 2026 `dennisonbertram`, licensed under the [MIT License](LICENSE).
- Originally ported from **Pi 1.0.0** (`@earendil-works/pi-coding-agent`, `@earendil-works/pi-ai`, `@earendil-works/pi-tui`, MIT License) by Mario Zechner and the Pi contributors.
- Edit diff alignment adapts `jsdiff` 8.0.4 (BSD 3-Clause, [src/edit/JSDIFF-LICENSE](src/edit/JSDIFF-LICENSE)).
- HTML export viewer bundles Marked and Highlight.js under their respective licenses in `assets/export/vendor/`.
- Vendored Rust crates in `vendor/` retain their upstream licenses.

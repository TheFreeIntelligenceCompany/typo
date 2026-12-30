<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/wordmark-dark.svg">
    <img src="docs/brand/wordmark-light.svg" alt="typo" width="260">
  </picture>
</p>

<p align="center">
  <a href="https://thefreeintelligencecompany.github.io/typo/">Website</a> ·
  <a href="https://thefreeintelligencecompany.github.io/typo/docs/">Docs</a>
</p>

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
- **v1 (Now):** A complete, fast, low-memory Rust port of Pi 1.0.0 — portable across macOS, Linux, Windows, and ARM/embedded targets, with ~8 ms startup, ~7–14 MiB RSS, full-screen themed TUI (`obsidian` pure-black/off-white default + `ember`, `nord`, `paper`, `freepi`, `freepi-day`, `dark`, `light`, `system`), interactive `/provider` setup for API keys, custom endpoints and models, several keys per provider, plus guided key repair, and an **embeddable in-process Rust library SDK** (`typo::AgentBuilder`, `typo::AgentSession`, `typo::CustomTool`).
- **Next on the Roadmap:**
  - **Native peer-to-peer harness messaging:** Transparent harness-to-harness communication across sandbox infrastructure and separate machines so swarms of Typo instances can coordinate large bodies of work directly.
  - **Cross-language native bindings:** Thin `napi-rs` (Node/Bun/TS), `PyO3` (Python), and C FFI bindings on top of Typo's Rust SDK alongside today's `--mode rpc` process embedding.
  - **Lean sandbox builds & native Rust extensions:** Make the Node.js/JS compatibility layer optional and grow the first-class native Rust tool/extension ecosystem.

---

## Key Capabilities

- **Single native binary, zero async runtime bloat:** Written in Rust (`unsafe_code = "forbid"` in the root crate) with ~8 ms cold start and ~7–14 MiB RSS on small/RPC workloads.
- **Five execution modes + MCP server:** Fullscreen & regular interactive TUI, single-shot `-p` print mode, `--mode json` event stream, `--mode rpc` duplex JSONL server, **`typo acp` / `--mode acp`** (inbound Agent Client Protocol JSON-RPC 2.0 server for Zed/JetBrains/Neovim), and **`typo mcp serve`** (general-purpose inbound stdio MCP server).
- **Multi-provider out of the box:** **FreePi (`free-pi`, `free-pi-defense`, `free-pi-private`)**, OpenAI Responses & Codex WebSocket, OpenAI-compatible Chat Completions, Anthropic Messages, Google Gemini & Vertex AI, Amazon Bedrock ConverseStream, Azure OpenAI Responses, Mistral, OpenRouter, Cloudflare Workers AI, OpenCode, GitHub Copilot, Kimi, xAI, Meta, and Radius. See [docs/FREEPI.md](docs/FREEPI.md) for FreePi API auth, credits, ads, server-backed tools, and slash commands.
- **[Terminal media](docs/GETTING_STARTED.md#in-terminal-media-preview)** lets you compare images, inspect video frames, play audio with a waveform and rotate OBJ or STL models. Run `typo preview` on a project file or use `/preview` in chat. See the [FreePi feature list and parity checks](docs/FREEPI_PARITY.md).
- [FreePi guides](docs/FREEPI.md#skill-guides) load on demand with `/skill:<id>` or through the model’s `find_skill` tool. Local skills take priority.
- [FreePi session review](docs/FREEPI.md#reviewing-past-sessions) runs in the background with `/dream`. You can keep working and review suggested instruction and skill updates before saving them.
- **Built-in coding tools + MCP + Code Mode:** `read`, `write`, `edit` (jsdiff-aligned), `bash`/`powershell`, `grep`/`find`/`ls`, stdio & Streamable HTTP MCP with OAuth and `tool_search`, plus sandboxed QuickJS WASM Code Mode, whose scripts the agent can save and reuse as tools (`/codemode`).
- **Response stats & live account model discovery:** Displays tokens/sec (`tok/s`), elapsed duration, and local finish timestamp under completed responses (`showResponseStats`), and queries authenticated provider endpoints via `/model refresh [provider]` or `typo update --models` so your picker reflects exact account entitlements.
- **Task tracking, verified goals & in-session loops:** Native `todo` tool & `/todo` checklist persisted in Pi v3 sessions, `/goal [--max N] <objective>` autonomous completion + verification loops, and `/loop` + `cron_create`/`cron_list`/`cron_update`/`cron_delete` interval and 5-field cron scheduling.
- **A live document panel** keeps a file beside the conversation while Typo works: `/doc <path>` opens it, `Shift+↑↓` scrolls, `→` leaves an inline comment on the current line, `/doc save` writes the comment's edits to the file (until then they stay in Typo: opening something else, `/new` or `/reload` keeps them, `/doc <path>` shows them again, and leaving Typo asks first), and `Alt+X` or `/doc close` closes it. The `share_document` tool lets a model open one for you.
- **One control panel:** `/panel`, `Ctrl+R` or `typo panel` shows what needs you, agents, git changes, scheduled prompts, MCP servers, skills, permissions and usage on one screen, with keys or the mouse, also while Typo is answering.
- **First-class decision models & 3-layer permissions:** Native `classify` tool and `typo classify` batch JSONL CLI powered by System-1 classifiers (`typesafe/jev-latest`, Cloudflare System One, or local `llama-cpp-classify`), plus `/permissions` (`unrestricted`, `ask`, `auto`, `read-only`; a new install asks once which way to start) combining deterministic rules (`permissions.json`), hard safety floors, and fail-closed System-1 auto-approval.
- [Idle compaction](docs/CONFIGURATION.md#idle-compaction) saves a local work log and reduces large terminal sessions before a known prompt cache expiry. It is on by default and can be disabled in `/settings`.
- **Tree-structured JSONL sessions:** Persistent branching, `/fork`, `/clone`, `/tree`, automatic & manual context compaction, and self-contained HTML transcript export.
- **Optional spending limit:** set **Spending limit per session** in `/settings`, or pass `--spend-limit 5`. Typo pauses and asks when a session has spent that much. There is no limit unless you set one ([details](docs/CONFIGURATION.md#spending-limit-sessionspendlimit)).
- **Minimal Freehand mode (`--freehand` / `/freehand`):** Inspired by Microsoft Research's *Freehand* (`arXiv:2612.02442`) — toggles Typo into a minimal harness with a ~160-word runtime-only prompt, a single shell tool (`bash`/`powershell`), self-managed editable `<session>.freehand.json` context with automatic rollback on API rejection, and a one-line per-turn `[harness]` token/cost meter.

---

## Quick Start

Typo supports FreePi and personal accounts in one binary. On first launch, choose **Free models with FreePi** (conversations may be used for training) or **My own account or API key**. Use `/login free-pi` for FreePi or `/provider` for a personal account. Selecting a personal model keeps FreePi hosted tools and background refreshes out of that session, except web search: once you have signed in to Freepi with `/login`, [every model can search the web and look up docs](docs/FREEPI.md#web-search-with-any-model). Only the query is sent to Freepi. You can leave **Free Mode at startup** on. Change the default in `/settings` or switch the current session with `/free`. See [provider selection](docs/CONFIGURATION.md#free-mode-at-startup).

### Install (Prebuilt Binary)

**macOS & Linux** (managed `releases-v1` install with built-in `typo update --self`):

```sh
curl -fsSL https://raw.githubusercontent.com/TheFreeIntelligenceCompany/typo/main/install.sh | sh
```

**Windows (PowerShell)**:

```powershell
irm https://raw.githubusercontent.com/TheFreeIntelligenceCompany/typo/main/install.ps1 | iex
```

**Homebrew (macOS & Linux)**:

```sh
brew install TheFreeIntelligenceCompany/tap/free-typo-code
```

**npm** (downloads the prebuilt program):

```sh
npm i -g free-typo-code
```

**Cargo** (from a source checkout):

```sh
cargo install --locked --path .
```

The package is named `free-typo-code` and installs the `typo` command. Prebuilt
builds cover Apple Silicon macOS and Linux (x86-64 and ARM64). Intel
Macs need to build from source.

### Build from Source

Prerequisites: **Rust 1.89+**, **`curl`** on `PATH`, and *(optional)* **Node.js 24+** only if running JS/TS extensions or Code Mode scripts.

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
./target/release/typo --mode rpc --subagents --peer-bus
```

You can also use `OPENAI_API_KEY` (`--model openai/gpt-5.5`), `ANTHROPIC_API_KEY` (`--model anthropic/claude-opus-4-8`), `GEMINI_API_KEY` (`--model google/gemini-3.1-pro-preview`), `MISTRAL_API_KEY`, or configure any custom OpenAI-compatible endpoint in `~/.typo/agent/models.json`.

To use Claude on your Claude subscription, install Claude Code, run `claude auth login` and choose one of its models in `/model` (`--model claude-code/opus`), where `Shift+Tab` sets how much it thinks. Typo keeps its own prompt, tools and permissions. Typo starts `claude` only when it is installed and you have chosen a Claude Code model: to send your message, or, while `/provider` is open, to read how much of your limits is left; it never picks Claude Code by itself.

You can keep several Claude or Codex subscriptions, for example a personal and a work one. On `/provider`, open one and choose **Add another account**. Each account then has its own row with what is left, and **Use this account** switches with one key. Typo never switches by itself. When the account in use reaches its limit, the message offers another account that still has some left. See [Several accounts](docs/CONFIGURATION.md#several-accounts).

---

## Native Subagents & Secure Inter-Agent Messaging

Typo ships with a native, `#![forbid(unsafe_code)]` Rust subagent runtime (`src/subagent.rs`), a cryptographically authenticated messaging bus (`src/bus.rs`), and the Agents section of `/panel` (`/tasks`, alias `/subagents`) for watching and controlling agents.

- **Built-in orchestration tools** (enabled by default in interactive TUI; opt-in via `--subagents` / `--peer-bus` in headless `--mode rpc`, `--mode json`, `-p`, or `AgentBuilder::with_subagents(...)` in the Rust SDK):
  - `subagent` — spawn focused child agents concurrently in parallel (`parallel_tool_batch`) or asynchronously (`background: true`), with real-time `tool_execution_update` & `subagent_update` streaming.
  - [Delegate a group](docs/FREEPI.md#subagent-delegation) with up to 100 parallel tasks. For steps in order, or a larger goal that a planner divides and a reviewer checks, use a [workflow](src/guide/subagents.md#workflows). The parent controls permissions and can cancel the group.
  - `send_message` — send authenticated messages to another subagent (`handle` / `id`), `"coordinator"`, `"siblings"`, `"tree"`, `"session:<id>"` (same-folder peer session), or `"workspace"`.
  - `list_peers` — inspect active/completed subagents in the tree plus discovered same-folder peer sessions.
  - `wait_subagent` — await, inspect, or abort background subagents.
- **Dual transports (`SubagentTransportKind`)**:
  - `LocalRpcProcess` (default): spawns isolated `typo --mode rpc --no-extensions` children over an authenticated Unix Domain Socket Tree Bus (`0700` UID-verified runtime dir, `0600` sockets). Capability tokens and inherited API keys are passed strictly via private environment variables — never on CLI argv. While agents are running, in the turn or in the background, one `Esc` only asks: Typo shows `Press Esc again to stop 3 agents` and the turn goes on. A second `Esc` within five seconds stops the turn and the agents; after that the offer is withdrawn. With no agents running, one `Esc` stops the turn. `X` inside `/tasks` stops one, and RPC `abort` stops them all at once. When the last background agent finishes, Typo says so; the main agent reads results when it calls `wait_subagent`.
  - `InProcess`: runs child agents directly in-process over `InProcessBus` via `typo::sdk::AgentBuilder` for ultra-low-latency Rust embedding.
- **Recursion depth & monotonic safety budgets**:
  - Enforces `--max-subagent-depth` (default `3`), max concurrency (`maxSubagents`, `100`), and tree-wide spawn caps (`maxSubagentsTotal`, `1000`) to prevent fork bombs.
  - In Ask me first and Ask when risky, Typo answers its own agents' routine questions (an in-folder edit, `cargo test`, `git commit`) with the session's model, and asks you about anything risky or unclear: pushing, deleting, settings, credentials, hidden files, instruction and build files, git hooks, the network, files outside the folder, or a command or option it does not know. `cargo test` and builds run the project's own code. Its answers are listed under "Typo answered" in the agent's details. See [Tool Permissions](docs/CONFIGURATION.md#tool-permissions--system-1-auto-approve-permissionsjson).
  - Every subagent starts with the rights of its parent session unless the parent restricts it. Native children inherit the active permission mode, tool exclusions and `--no-context-files`. A read-only parent cannot start a coding child. Leaf agents can only use messaging tools that the parent permits. The built-in coordinator may delegate tools enabled for its session, while custom agents are limited to their own tool list.
- **Two local security domains + network-ready seam (`MessageTransport` / `RemoteStreamCodec`)**:
  - **Tree Bus**: ephemeral `0600` UDS + 256-bit random capability token + RFC 2104 HMAC-SHA256 envelopes + `ReplayGuard` + `RateLimiter` + 256 KiB payload cap + sender-identity binding.
  - **Same-Folder Workspace Peer Bus** (`--peer-bus` or `/peers on`): scoped to `ws-<sha256(canonical_cwd)>` with atomic `0600` `workspace.key` and `flock`-locked, stale-PID-pruned `peers.json`. Incoming peer-session messages are forcefully tagged `trust_tier = "workspace_peer"` and wrapped in untrusted-peer framing before LLM injection.
- **Kimi-inspired Visual TUI**:
  - `/tasks` (alias `/subagents`): one row per agent in start order (number, short task name, `working` / `finished` / `stopped` / `failed`, current step or first line of the answer, time) and the selected agent's task, your messages (`waiting, read after this step`, `read`, or `not read: …` with why: `stopped first`, `it failed first` or `it finished first`), recent steps and answer. `Enter` shows everything, `M` messages, `X` stops one and `Shift+X` (or `S`) stops all working agents, both after a confirmation; `PgUp`/`PgDn` or the mouse wheel scroll it, `i` shows internals, `F` filters and `Esc` goes back one step. A message to a finished agent continues its conversation. Side by side from 100 columns, stacked below that.
  - A live panel above the prompt with one row per agent (five, then `+N more · /panel`, working ones first), using the same counts as the footer. Press `Esc` twice to stop all agents. Stopping all agents also stops a running workflow. `/workflow run build goal="..."` has a planner split a goal, workers do it and a reviewer check it; the reviewer can send work back up to 3 times before the session accepts it. Rows lead with the agent's given name or role. Asking to start agents shows one line per task, and a finished group shows one line per agent. It stays for a few seconds after the last agent ends. Inline agent cards remain in the transcript (`Ctrl+O` expand).
  - `/peers [on|off|ui]` to inspect or toggle same-folder peer session discovery.
  - `/shells [start <cmd>|stop <id|all>]` — `/shells` opens the panel's Now section: running commands with their output (`X` stops one, after asking), and ended ones below. Output that is not valid UTF-8 is shown with replacement characters. A background command keeps its last 2000 lines and at most 1 MiB, and the last 16 KiB of a longer line; the `background_shell` tool returns at most the last 50 KB. Models can also launch background shell jobs directly via `bash`/`powershell` with `background: true` and optional `label`; running shells surface as `· N background commands still running` in turn summaries and in the footer. When one ends while you are at the prompt, the footer updates and Typo prints its status and last line of output. A subagent cannot leave a background command behind: commands still running when it finishes are ended, and its answer lists them.
- **Provider Fast & Ultrafast Modes (`/fast`, `--fast`, `--service-tier`)**:
  - **OpenAI & Codex (`openai-responses` / `openai-codex-responses`)**: supports `service_tier` values `fast`, `ultrafast`, `priority`, and `flex`, plus `/fast spark` to quick-switch to `gpt-5.3-codex-spark`.
  - **Anthropic (`anthropic-messages`)**: enables Fast Mode (`"speed": "fast"` + `anthropic-beta: fast-mode-2026-02-01`) when set to `fast`/`priority`/`ultrafast`.
  - Configurable live via `/fast [off|fast|ultrafast|priority|flex|spark]`, `/settings` (`Service tier / Fast mode`), CLI `--fast` / `--service-tier`, or per-child `subagent` tool `service_tier` parameter, with a live `⚡ fast` / `⚡⚡ ultrafast` status-bar badge.

```sh
# Node.js orchestrator driving Typo --mode rpc --subagents with live nested streaming
node examples/07_subagents_streaming.mjs

# Two independent Typo sessions in the same folder discovering & messaging each other
python3 examples/08_same_folder_peers.py

# Embedded Rust SDK with InProcess streaming subagents & bus events
cargo run --locked --example rust_subagents
```

---

## Extensions

Add your own tools, slash commands and checks in TypeScript or JavaScript. The API is Pi 1.0.0's, and Node.js 24 or newer runs them.

```sh
typo extension new hello     # a working starter
typo extension check hello   # what it registers, or why it fails
```

See [docs/EXTENSIONS.md](docs/EXTENSIONS.md).

---

## Documentation

| Guide | What It Covers |
|---|---|
| [Getting Started](docs/GETTING_STARTED.md) | Installing, authenticating providers (`/login` & API keys), interactive shortcuts, slash commands, and sessions |
| [Extensions](docs/EXTENSIONS.md) | Write your own tools, slash commands and tool-call checks in TypeScript: `typo extension new NAME`, the full API, recipes and troubleshooting |
| [Configuration Reference](docs/CONFIGURATION.md) | `TYPO_AGENT_DIR` (`~/.typo/agent`), `settings.json`, `models.json`, `mcp.json`, `keybindings.json`, project trust, context files, prompts, and skills |
| [RPC & Embedding Guide](docs/RPC_AND_EMBEDDING.md) | Driving Typo programmatically via `--mode rpc` and `--mode json` for automation and cloud sandboxes |
| [Cloud Testing](docs/CLOUD_TESTING.md) | The cloud environment and the scheduled tasks that test each release and fuzz one part a week |
| [Architecture Overview](docs/ARCHITECTURE.md) | Rust module layout, tool scheduler, session tree, provider transports, and the current JS extension boundary |
| [Runnable Examples](examples/README.md) | Self-contained offline & live examples covering print mode, tools, JSON streaming, RPC, sessions, HTML export, MCP, and extensions |
| [Typo Chromatic](examples/chromatic/README.md) | Game Boy Color ROM and Apple silicon Mac app with local dictation, editable prompts and FreePi QR sign-in |

For historical Pi 1.0.0 parity tracking and verification evidence, see [HANDOFF.md](HANDOFF.md), [RELEASE_AUDIT.md](RELEASE_AUDIT.md), and [docs/upstream-case-reconciliation.md](docs/upstream-case-reconciliation.md).

---

## Performance

See the [evaluation reports](docs/evaluation/README.md) for graded, concurrent engineering workloads and the conditions under which memory savings translate into throughput.

Measured on Apple Silicon macOS against the official standalone Pi 1.0.0 binary using isolated profiles and strict output validation (`benchmarks/cli.py` and `benchmarks/extended.py`):

| Workload | Pi 1.0.0 (Reference) | Typo Release | Improvement |
|---|---:|---:|---:|
| `--version` (median of 11) | 256.12 ms / 123.05 MiB | **8.15 ms / 7.19 MiB** | **31.4× faster / 17.1× less RAM** |
| Export 1,000-msg session to HTML (11 runs) | 260.88 ms / 129.89 MiB | **12.48 ms / 12.11 MiB** | **20.9× faster / 10.7× less RAM** |
| RPC start + `get_state` + exit (11 runs) | 308.51 ms / 139.59 MiB | **11.04 ms / 14.17 MiB** | **28.0× faster / 9.9× less RAM** |
| End-to-end loopback agent + `read` tool (5 runs) | 352.12 ms / 147.75 MiB | **42.71 ms / 12.98 MiB** | **8.2× faster / 11.4× less RAM** |
| 20,000-msg session resume + `get_messages` (5 runs) | 355.04 ms / 180.88 MiB | **121.23 ms / 118.00 MiB** | **2.9× faster / 1.5× less RAM** |

> *Note:* None of the workloads above spawn the optional Node.js extension host. Re-run benchmarks on your hardware with `python3 benchmarks/cli.py /path/to/pi target/release/typo` and `python3 benchmarks/extended.py /path/to/pi target/release/typo`.

### Sandbox & Subagent Lifecycle Benchmarks (Startup, Messaging & Close-Out)

For ephemeral cloud sandboxes and high-density subagent swarms, **time-to-ready (startup)**, **inter-agent messaging RTT**, **parallel subagent fan-out**, and **clean teardown (close-out)** directly bound how fast harnesses can be spun up and reclaimed. Measured on Apple M1 Pro (macOS, `rustc 1.92.0`, `target/release/typo` with `--no-extensions --offline --no-session`) via `python3 benchmarks/lifecycle.py target/release/typo`:

| Lifecycle Metric | Runs | Median | p95 | Min | Notes |
|---|---:|---:|---:|---:|---|
| CLI cold process (`--version`, spawn → exit) | 20 | **6.23 ms** | 6.54 ms | 5.68 ms | Full process spawn + stdout + exit |
| Headless RPC startup (spawn → `get_state` ready) | 20 | **8.40 ms** | 8.88 ms | 8.13 ms | Peak RSS **12.72 MiB** |
| Headless RPC close-out (stdin EOF → clean exit `0`) | 10 | **1.32 ms** | 1.33 ms | 1.30 ms | Runs `session_shutdown` + flush |
| Headless RPC close-out (`SIGTERM` → clean exit) | 10 | **1.33 ms** | 1.36 ms | 1.12 ms | Graceful signal unwind |
| **10× parallel RPC swarm** — all 10 ready | 5 | **28.87 ms** | 29.63 ms | 27.34 ms | ~2.9 ms amortized startup / agent |
| **10× parallel RPC swarm** — all 10 close-out (EOF) | 5 | **3.45 ms** | 3.49 ms | 2.68 ms | Full 10-agent lifecycle: **32.32 ms** |
| **Workspace Peer Bus round-trip** (UDS + HMAC-SHA256) | 20 | **13.98 ms** | 15.10 ms | 12.02 ms | Two independent `--peer-bus` RPC sessions |
| **1× `LocalRpcProcess` subagent** (spawn + turn + reap) | 5 | **72.14 ms** | 78.74 ms | 66.15 ms | Tree Bus auth + loopback turn + clean teardown |
| **3× parallel `LocalRpcProcess` subagents** (fan-out + reap) | 5 | **94.38 ms** | 95.26 ms | 72.22 ms | +22 ms over 1× for 3 concurrent child processes |
| Fullscreen TUI startup (PTY → prompt ready) | 10 | **111.28 ms** | 114.37 ms | 110.74 ms | Includes 100 ms OSC terminal palette probe |
| Fullscreen TUI close-out (`/exit` → terminal restored) | 10 | **1.92 ms** | 2.19 ms | 1.59 ms | Exits alt-screen, pops Kitty stack, exit `0` |

> Re-run on your machine or sandbox image with `python3 benchmarks/lifecycle.py target/release/typo`.

---

## Testing & Verification

```sh
# Full offline Rust unit + integration suite (~2,500 tests; requires Python 3 for PTY fixtures)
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

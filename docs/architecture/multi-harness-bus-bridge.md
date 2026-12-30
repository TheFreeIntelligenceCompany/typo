# Multi-Harness Official CLI Driver & Cross-Harness Tree Bus Bridge

Typo can orchestrate official first-party coding-agent CLIs—**Claude Code (`claude`)**, **OpenAI Codex (`codex`)**, **OpenCode (`opencode`)**, **Gemini CLI (`gemini`)**, and any custom **ACP** or CLI agent—while connecting every spawned subagent to Typo's authenticated HMAC-SHA256 **Tree Bus** via **`typo mcp bus-bridge`**.

---

## Terms of Service & Compliance Boundaries

- **Zero credential scraping or header spoofing**: Typo never reads `~/.claude/.credentials.json`, `~/.codex/auth.json`, `~/.local/share/opencode/auth.json`, or OS keychains, and never spoofs vendor HTTP headers or OAuth client IDs. Each official CLI runs its own binary and manages its own credentials.
- **Google Antigravity (`agy acp`) is intentionally excluded**: Section 6 of the *Google Antigravity Additional Terms of Service* explicitly prohibits accessing Antigravity via third-party software, tools, or harnesses (*"Using third party software, tools, or services to access the Service ... is a breach of this Agreement. Such actions may be grounds for suspension or termination of your Antigravity and/or Gemini CLI accounts."*). Google's guidance directs third-party harnesses to use standard API keys (`GEMINI_API_KEY` / Google AI Studio / Vertex AI) instead. Therefore Typo does **not** ship an Antigravity preset.
- **Consumer vs. Commercial/API-key terms**: Provider terms vary on automated multi-agent orchestration under individual consumer plans (for example, Anthropic distinguishes Consumer Plans from Commercial/API-key usage for automated orchestration, and Google requires API keys/Vertex AI for third-party Gemini CLI loops). For heavy automated pipelines, CI, or commercial workflows, authenticate each CLI with standard API keys (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, Vertex/Bedrock, OpenRouter, or OpenCode with your own keys/local models).

---

## Claude Code as the Model of a Session

A `claude-code/<model>` model does not use the bridge or the harness driver. Claude Code is then a transport (`src/claude_code.rs`), called from `provider.rs` like the HTTP ones, and the normal agent loop runs the session:

- One `claude -p` process per session, started with the first message and ended on exit, `/new`, a session switch or a change of provider. Typo starts `claude` only when it is installed and you have chosen a Claude Code model and sent a message; it never picks Claude Code by itself.
- `loadout` is the one function that decides Claude's system prompt, built-in tools, settings and MCP servers. All of Claude Code's own are off. Typo's prompt goes over stdin in `initialize`, and Typo's tools are an in-process MCP server on the same stdin and stdout (`control_request` / `mcp_message`): no socket, no second Typo.
- A reply that calls tools ends for the loop at its `message_stop`. Claude Code waits while Typo checks permissions and runs the tools, in parallel where Typo allows it, and gets the results with the loop's next request.
- `Known` records how far Claude's conversation has come in Typo's, as a count and a digest of the messages. When they still match, only the new messages are sent. When they do not (compaction, another branch, a turn with another model), a new Claude conversation starts and the history is handed over as text. The record is also a `claude-code-session` entry in the session file, for `--resume`.
- A changed prompt, model or thinking level restarts the process with `--resume`. A changed tool list is announced to the running one.
- An agent started from such a session is a normal Typo agent with its own `claude` process.

---

## Why Official Harnesses + Tree Bus Bridge?

- **Cross-harness collaboration**: Different official CLIs normally live in isolated silos. By injecting **`typo mcp bus-bridge`** (a lightweight, pure-Rust stdio MCP server backed by `crate::bus::LocalUdsTransport`), a Claude Code subagent, an OpenAI Codex subagent, an OpenCode/ACP subagent, and a native Typo subagent can discover each other (`list_peers`) and exchange authenticated critiques (`send_message`, `poll_messages`, `wait_for_message`) mid-run.
- **Unified UX & safety**: Live text deltas, thinking indicators, tool traces, token/cost usage, transcript cards, `/tasks` inspection, monotonic `read_only` sandboxing, and process-group abort (`Esc` / `/tasks` `X`) all work uniformly across native and external harnesses with zero `unsafe` Rust.

---

## Quick Start

### 1. Check installed harnesses & sign in

From the terminal:
```bash
typo harnesses list
typo harnesses check --json
```

Or interactively inside Typo:
```text
/provider harnesses
```

The interactive hub runs a bounded parallel probe (`--version` + each vendor's official auth status command) and lets you:
- Launch official CLI sign-in (`claude auth login`, `codex login`, `opencode auth login`, `gemini`).
- Enable or disable individual harnesses.
- Set a default model per harness, and whether it gets the same rights as your session (the default) or only plans.
- Register custom ACP or CLI harnesses in `~/.typo/agent/harnesses.json`.

### 2. Spawn subagents on different harnesses

The coordinator LLM (or your own prompts) can invoke `subagent` with `harness`:

```json
{
  "harness": "claude",
  "handle": "claude-auditor",
  "role": "Security Auditor",
  "mode": "read_only",
  "background": true,
  "task": "Audit src/auth.rs for token validation bugs and message codex-reviewer with your findings."
}
```

Provider/model shorthand is also supported:
- `provider: "harness:claude"`
- `model: "harness:codex/gpt-5.3-codex"`
- `harness: "opencode"`

### 3. Define reusable multi-harness Agent Modes (`.pi/agents/*.md`)

Create specialized personas in `.pi/agents/` (trusted project) or `~/.typo/agent/agents/` (global):

**`.pi/agents/claude-reviewer.md`**
```markdown
---
name: claude-reviewer
description: Adversarial security & logic reviewer on Claude Code CLI
harness: claude
model: claude-sonnet-4-6
mode: read_only
---
Focus on edge cases, auth bypasses, race conditions, and silent failures.
Use `typo_bus` (`list_peers`, `send_message`, `wait_for_message`) to debate
findings with sibling reviewers before delivering your verdict.
```

**`.pi/agents/codex-reviewer.md`**
```markdown
---
name: codex-reviewer
description: Implementation & performance reviewer on OpenAI Codex CLI
harness: codex
mode: read_only
---
Verify algorithmic complexity, error handling, and test coverage.
Share concrete counter-arguments with `claude-reviewer` over `typo_bus`.
```

**`.pi/agents/opencode-synthesizer.md`**
```markdown
---
name: opencode-synthesizer
description: Architecture synthesizer on OpenCode ACP
harness: opencode
mode: read_only
---
Collect critiques from sibling reviewers via `wait_for_message`, resolve
disagreements against the actual code, and produce a prioritized action plan.
```

Then ask Typo:
> "Run a 3-model adversarial review of our latest PR using `claude-reviewer`, `codex-reviewer`, and `opencode-synthesizer` in parallel and have them debate findings over the bus."

---

## Supported Protocols & Zero-Secret MCP Injection

| Harness ID | Official CLI / Protocol | Auth Check / Login | Tree Bus MCP Injection (Zero Argv Secrets) | Read-Only Enforcement |
|---|---|---|---|---|
| `claude` | `claude -p --output-format stream-json --verbose --include-partial-messages` | `claude auth status --json` / `claude auth login` | `0600` temp `--mcp-config` in `bus::runtime_root()` (RAII-deleted on exit) | `--permission-mode plan --disallowedTools Edit Write NotebookEdit Bash` |
| `codex` | `codex exec --json --ephemeral --skip-git-repo-check -` | `codex login status` / `codex login` | `-c mcp_servers.typo_bus.env_vars=[...]` + private `Command::env(...)` | `--sandbox read-only` |
| `opencode` | `opencode acp` (ACP) or `opencode-run` (`opencode run --format json`) | `opencode auth list` / `opencode auth login` | ACP `session/new` inline `mcpServers` over stdin (or `OPENCODE_CONFIG_CONTENT`) | ACP `session/request_permission` denies mutating tools |
| `gemini` | `gemini --experimental-acp` (ACP JSON-RPC 2.0; use `GEMINI_API_KEY` / Vertex AI) | `gemini --version` / `gemini` | ACP `session/new` inline `mcpServers` over stdin | ACP `session/request_permission` denies mutating tools |

---

## Architecture: `typo mcp bus-bridge` & Tree Bus Hardening

```text
                       Typo Coordinator (LocalUdsBusServer)
                      /tmp/typo-<uid>/tree-<hex>.sock (0600)
                        ▲               ▲               ▲
      HMAC-SHA256 UDS   │               │               │
                        │               │               │
             ┌──────────┴───┐   ┌───────┴──────┐   ┌────┴─────────┐
             │ typo mcp     │   │ typo mcp     │   │ typo mcp     │
             │ bus-bridge   │   │ bus-bridge   │   │ bus-bridge   │
             └──────▲───────┘   └──────▲───────┘   └──────▲───────┘
                    │ stdio MCP        │ stdio MCP        │ stdio MCP
             ┌──────┴───────┐   ┌──────┴───────┐   ┌──────┴───────┐
             │ Claude Code  │   │ OpenAI Codex │   │ OpenCode ACP │
             │ (claude -p)  │   │ (codex exec) │   │ (opencode)   │
             └──────────────┘   └──────────────┘   └──────────────┘
```

### Exposed `typo_bus` MCP Tools
External harnesses receive **messaging and discovery tools only** (never `subagent` spawn, keeping depth, concurrency, and permission boundaries centralized in Typo):

1. `list_peers(include_completed?)` — lists coordinator, native Typo subagents, and external-harness peers with roles, models, statuses, and `harness:<id>` transports.
2. `send_message(to, message, topic?, reply_to?, expect_reply?, timeout_secs?)` — sends an HMAC-signed envelope and piggybacks any unread inbox messages in the response.
3. `poll_messages(limit?)` — non-blocking inbox drain with `<untrusted_peer_message>` isolation for workspace/remote peers.
4. `wait_for_message(from?, topic?, timeout_secs?)` — blocks until a matching message arrives (preserving non-matching messages) or unblocks immediately on coordinator `MessageKind::Abort`.

### Startup-Race & Reconnect Hardening (`src/bus.rs`)
- **Pre-registration + `pending_mailboxes`**: Before spawning any external harness, `SubagentManager` pre-registers the peer on `LocalUdsBusServer`. Messages sent before `typo mcp bus-bridge` finishes booting buffer (up to 64/peer; further direct messages are refused with an error) and flush automatically upon `auth_ok`. A peer that stops reading for 3 seconds is disconnected, and a direct message that reaches no one, including one to a peer that has finished or disconnected, returns an error to the sender.
- **Reconnect-safe sequence numbers**: `auth_ok` returns `"nextSeq"` from `ReplayGuard`, preventing false replay errors if a harness restarts its MCP server mid-run.
- **Pointer-safe disconnect cleanup**: Stale connection threads only remove their own writer entry (`Arc::ptr_eq`), never clobbering a freshly reconnected bridge.
- **Bounded authentication handshakes**: A connection that does not finish its initial auth frame within 5 seconds receives `auth_err` and is closed, so abandoned partial handshakes do not retain a connection thread indefinitely.

---

## Custom Harnesses (`harnesses.json`)

Add any ACP-compliant or custom CLI harness globally in `~/.typo/agent/harnesses.json` (or per trusted workspace in `.pi/harnesses.json`):

```json
{
  "harnesses": {
    "my-acp-agent": {
      "displayName": "Internal ACP Agent",
      "protocol": "acp",
      "command": "/usr/local/bin/my-agent",
      "args": ["acp", "--stdio"],
      "versionArgs": ["--version"],
      "loginCommand": ["/usr/local/bin/my-agent", "login"],
      "defaultModel": "internal-coder-v2",
      "permissionMode": "inherit",
      "enabled": true
    }
  }
}
```

### Security Invariants
- **Trust gating**: `.pi/harnesses.json` is ignored unless the workspace is trusted.
- **Global-only unsafe bypass**: `unsafeBypassPermissions` is NEVER honored from project-local `.pi/harnesses.json`—only from global `~/.typo/agent/settings.json` or `~/.typo/agent/harnesses.json`.
- **Rights follow the session**: a harness runs without permission checks only when the session that starts it is unrestricted, has `bash`, `edit` and `write`, and has no rules or hooks that check tool calls. A project file can set a harness to `"plan"`, but cannot loosen a limit the user set. See `typo guide subagents`.
- **Secret isolation**: Typo's `TYPO_SUBAGENT_API_KEY` and `TYPO_SUBAGENT_CUSTOM_*` environment variables are explicitly removed before spawning external harnesses.
- **Zero-orphan reaping**: Every external harness runs in its own Unix process group (`CommandExt::process_group(0)`). Aborting sends Tree Bus `Abort` → protocol cancel (`session/cancel` / stdin EOF) → PGID `SIGTERM` → PGID `SIGKILL`, reaping the CLI, its `typo mcp bus-bridge`, and any nested child commands cleanly.

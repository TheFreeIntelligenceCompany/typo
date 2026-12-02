# Typo (`pi-port`) Changelog

## Unreleased

- **Changed:** code blocks no longer show a language label or a side bar. They sit on a tinted band, so copying one gives exactly the code.
- **Added:** auto-update. An interactive Typo checks for a newer release at most every 12 hours and installs it where it owns the installation (the install script's layout, or a plain copy of the program); Homebrew, npm and Cargo installs get a notice with the upgrade command. `/reload` switches an open session to the new program. Control it with `autoUpdate` in settings.json or `TYPO_AUTO_UPDATE` (`off`, `notify`, `install`). `typo update --self` now also updates a plain copy.
- **Added:** `typo secret`, a private vault for tokens and passwords (`set` with a hidden prompt, `--stdin` or `--clipboard`; `list`, `rm`, `get`, `run`). `${NAME}` in `mcp.json`, `models.json` and `auth.json` templates falls back to the vault, the agent cannot read the vault, and the system prompt tells it never to ask for a secret in chat.
- **Added:** `typo guide [topic]`, Typo's own documentation built into the binary, and a pointer to it in the system prompt.
- **Added:** development hot-reload. With `TYPO_DEV_RELOAD=1`, a rebuilt executable is switched to automatically once the prompt is empty and no turn is running, keeping the session.

## 0.1.2

- **Changed:** `/reload` now also switches to a newer typo build, keeping the session and running subagents: a rebuilt or reinstalled file at the running path, a newer managed release, or a newer `typo` on `PATH`. Development builds and older releases are never switched to. `/reload-app` still forces a restart.
- **Changed:** cleaner terminal rendering. Code blocks show a language label and a side bar instead of raw backticks, headings drop their `#` marks, and table borders use the theme's border color. Tools without a dedicated renderer (MCP and extension tools) show one header line and a one-line result; Ctrl+O expands the output. Commands run with `!` get their own block with the output indented, collapsed to the last 10 lines. The editor border and text change color while the prompt starts with `!`.
- **Changed:** the website is now a two-column documentation site with a measured memory, startup and size comparison against Pi and OpenCode, and pages on running many agents and the project vision.

## 0.1.1

- **Changed:** ACP sessions now start in `ask` permission mode unless you configured one, so editors are asked before writes and shell commands. Set `"permissionMode": "unrestricted"` to keep the earlier behavior.
- **Install:** `typo-code` packaging for npm and crates.io. The npm package installs the native release build. See `packaging/registries.md`.
- **Added:** project website and documentation pages (`site/`), published with GitHub Pages.

## 0.1.0

- **Fix:** print mode exits successfully again when an extension replaces a failed turn with its own message.
- **Install:** prebuilt archives on GitHub Releases, `install.sh` / `install.ps1`, and `brew install TheFreeIntelligenceCompany/tap/typo-code`. The package is named `typo-code`; the command is `typo`.

Typo is an independent, `tokio`-free, memory-safe (`#![forbid(unsafe_code)]`) Rust coding-agent harness targeting Pi 1.0.0 parity plus native multi-harness, decision-model, permission, and server capabilities.

- **Core harness & Pi 1.0.0 parity:** Terminal TUI (regular & fullscreen with responsive padding), `--mode text|json|rpc`, Pi v3 branching JSONL sessions, HTML export, and full JS/TS extension + Code Mode compatibility.
- **Permissions & System-1 decision models:** 3-layer tool permission engine (`unrestricted`, `ask`, `auto`, `read-only`) with deterministic rules + fail-closed System-1 classifier auto-approve; first-class `classify` tool and `typo classify` batch JSONL CLI.
- **Autonomous workflows:** Session `todo` checklist (`/todo`), verified `/goal [--max N]` completion loop, `/loop` + `cron_create`/`cron_list`/`cron_update`/`cron_delete` scheduler, live authenticated `/model refresh` (`typo update --models`), and per-response `tok/s · duration · local datetime` stats.
- **Inbound ACP & MCP servers:** `typo acp` / `--mode acp` (ACP `protocolVersion: 1` with `configOptions`, `resource_link`, streaming `session/update`, inline `mcpServers`, and bidirectional `session/request_permission`) and `typo mcp serve` (general-purpose stdio MCP `2025-11-25` server with `typo_prompt`, `typo_classify`, `typo_todo`, `typo_sessions`, `typo_models`, workspace tools, resources/templates, prompts, logging, and completions).
- **Model-aware context budgets & transport reliability:** Unified `contextBudget` resolver scaling safely for 16K–32K local endpoints, complete outbound request measurement & task-aware tool preview budgeting, summarization fit checks, `exceed_context_size_error` bounded recovery, `shellToolTimeoutSeconds`, and private temp-file request bodies for large `curl` 7.x payloads.
- **Reproducible CI worker-density evaluation:** 5-harness historical repair benchmark (`benchmarks/ci_repairs/`, `docs/evaluation/`).

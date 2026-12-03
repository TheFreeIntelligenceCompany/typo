# ACP ecosystem and editor integrations: where `typo` can be added

Verified 2026-11-30 against live repos (GraphQL, raw files, shallow clones since deleted, vendor docs). Stars and dates are GitHub stars and last push date. UNVERIFIED marks anything not checked.

## 0. Bottom line

1. The one high-leverage PR is `agentclientprotocol/registry` (two new files). It is blocked today on: empty `authMethods`, no release or package, no icon.
2. Almost every client lets a user run `typo acp` today with config only. No PR is needed for basic use.
3. Cheapest PRs with no CI gate: the protocol docs agents list and clients list.
4. Package name `typo-code`: npm, PyPI and crates.io all returned 404 for `typo-code` (available). Neither `typo` nor `typo-code` is taken among the 46 registry IDs.

## 1. Official ACP registry (priority target)

- Repo: https://github.com/agentclientprotocol/registry . 482 stars, pushed 2026-11-30, Apache-2.0. CDN: https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json (46 agents live).
- PR touches only: `<id>/agent.json` and `<id>/icon.svg`. Effort: S for the PR, S/M for typo-side work.
- pi precedent: `pi-acp/agent.json` (npx `pi-acp@0.0.35`, third-party adapter by svkozak).

### 1.1 agent.json (`agent.schema.json`, `CONTRIBUTING.md`, `.github/workflows/build_registry.py`)
- Required: `id`, `name`, `version`, `description`, `license_url`, `distribution`. Optional: `repository`, `website`, `authors`, `license`, `preview`. Do not set `icon` (build sets it).
- `id`: `^[a-z][a-z0-9-]*$`, equals directory name, unique.
- `version`: plain `X.Y.Z`, must equal versions inside distribution URLs/package specs. `latest` is rejected.
- `license_url` must return 200 (also checked daily by `check-license-urls.yml`).

### 1.2 Distribution types (only these)
- `binary`: keys `darwin-aarch64`, `darwin-x86_64`, `linux-aarch64`, `linux-x86_64`, `linux-aarch64-musl`, `linux-x86_64-musl`, `windows-aarch64`, `windows-x86_64`. Each needs `archive` and `cmd`; optional `sha256` (recommended), `args`, `env`. Formats `.zip .tar.gz .tgz .tar.bz2 .tbz2` or raw binary; installer formats rejected. Missing an OS family only warns. Musl hosts must not fall back to the glibc key.
- `npx`: `{package, args, env}`. `uvx`: same shape. No cargo or Homebrew type.
- URLs/packages must be publicly reachable.

### 1.3 Authentication (hard gate)
- `AUTHENTICATION.md` + `verify_agents.py --auth-check` + `client.py`: `initialize` must return at least one `authMethods` entry of type `agent` or `terminal` (no `type` means `agent`). `env_var` methods alone do not count.
- CI sends `clientCapabilities: {terminal:true, fs:{...}, _meta:{terminal_output:true, "terminal-auth":true}}`. It does NOT send `clientCapabilities.auth.terminal`.
- The v1 spec (https://agentclientprotocol.com/protocol/v1/authentication) says a terminal method may be advertised only when `auth.terminal` is true. So gate on `auth.terminal || _meta["terminal-auth"]`. A strictly spec-gated agent fails registry CI.
- Terminal args conflict between docs: the spec says `args` are APPENDED to the base launch (`typo acp <args>`); registry `AUTHENTICATION.md` says they REPLACE them (`typo <args>`). Use a flag that works both ways (for example `--acp-login`, accepted by `typo` and `typo acp`).
- Zed-style compatibility: pi-acp also adds `_meta["terminal-auth"] = {command, args, label}` (https://github.com/svkozak/pi-acp/blob/main/src/acp/auth.ts).
- First line on stdout must be JSON (non-JSON fails the check). Sandbox: temp HOME, `TERM=dumb`, 120 s, 5 minute job, ubuntu-latest.

### 1.4 Icon (`validate_icon`)
- `icon.svg`, exactly 16x16 (width/height, or viewBox), square. FORMAT.md says "preferred", but the validator treats any other size as an error.
- Monochrome: every `fill`/`stroke` (attributes, inline style, `<style>`) is `currentColor`, `none` or `inherit`; at least one `currentColor`. No hex/named/rgb colours.
- No `<!-- -->` comments.

### 1.5 CI checks
ruff + pytest; `build_registry.py` (schema, id, version match, URL reachability, icon); auth check matrix over all non-quarantined agents. Local: `uv run --with jsonschema .github/workflows/build_registry.py --agents <id>` and `python3 .github/workflows/verify_agents.py --auth-check --agent <id>`. Also useful: https://github.com/agentclientprotocol/acp-tck (8 stars, experimental).
After merge, an hourly job bumps versions from npm, PyPI or GitHub Releases.

### 1.6 Contribution reality
- No written star/popularity bar, CLA, or issue-first rule found in CONTRIBUTING/README/AGENTS.
- Queue: 182 open PRs. New third-party agent entries merged Sept to Nov that I found: MiniMax (#586), Kimchi (#581), IBM Bob (#664), Kimi Code (#458, open 3.5 months), Muse Code (#755), Kiro (#33, open 9 months). These are mostly company-backed (observation, not a stated rule). Oh My Pi #301 has been open since 2026-05.
- First-time contributors wait for maintainer approval of CI (`action_required`): https://github.com/agentclientprotocol/registry/issues/821 , https://github.com/orgs/agentclientprotocol/discussions/2924 .
- Open precedents: omp-acp https://github.com/agentclientprotocol/registry/pull/703 ; rpi (Rust, binary, terminal auth with `--setup`) /pull/693 ; jetbrains-pi-acp /pull/691 ; Jcode (draft, blocked on authMethods) /pull/809. No existing `typo` PR.

### 1.7 typo-side blockers
1. `src/acp_server.rs:188` returns `authMethods: []`; line 194 answers any `authenticate` with success.
2. No non-TUI login: `typo auth` only checks/prints; login is `/login` in the TUI (`src/interactive.rs:1144`). Need a login-only entry that exits 0 on success and non-zero otherwise. Whether `session/new` without credentials returns `auth_required` is UNVERIFIED; check it.
3. No GitHub Release and nothing published.
4. Binary layout trap: `scripts/package_distribution.py` puts the binary at `typo-<version>-<target>/bin/typo`. The registry's updater rewrites `archive` and `sha256` but keeps `cmd` (`update_versions.py`, `_apply_resolved_assets`), so a versioned directory in `cmd` goes stale on the next release. Ship archives with a version-free internal path.
5. `distribution.yml` matrix shows no Intel macOS or Windows ARM64 target (warning-level only).
6. 16x16 monochrome icon (existence in the repo not checked).

### 1.8 `typo-code` naming implications
- Registry `id` is independent of the command. Recommend `id: "typo-code"`, `name: "Typo"` (matches the package; precedents `kimi-code`, `muse-code`, `minimax-code`). `typo` is also free. Pick once: clients key settings and icons on the id.
- `npx`: `typo-code@X.Y.Z`, `args:["acp"]`. Publish exactly one `bin` (`typo`), or if several, include one named `typo-code`, so `npx typo-code` resolves.
- `uvx`: the schema has no `--from`, so a PyPI wheel `typo-code` should expose a `typo-code` console script in addition to `typo`.
- `binary`: `cmd` stays `./.../typo`; package name does not matter.
- Local `Cargo.toml` already says `name = "typo-code"` (uncommitted).

## 2. Clients that pick up registry agents automatically (one PR covers them)

| Client | Repo / docs | Stars, last push | Evidence |
|---|---|---|---|
| Zed | https://zed.dev/docs/ai/external-agents (zed-industries/zed) | 96066, 11-30 | docs "Install from Registry" |
| JetBrains IDEs / Air | https://www.jetbrains.com/help/ai-assistant/acp.html | closed | docs; registry builds `registry-for-jetbrains*.json`; no AI subscription needed |
| Qt Creator 20+ | https://doc.qt.io/qtcreator/creator-how-to-use-acp-client.html | 3085, 11-30 | docs |
| DeepChat | ThinkInAIXYZ/deepchat | 6415, 11-30 | `src/main/agent/acp/catalog/acpRegistryConstants.ts` + bundled snapshot |
| codeg | spacering-net/codeg (was xintaofei) | 4774, 11-30 | `src-tauri/src/acp/remote_registry.rs` |
| AgentConnect | agentconnect-md/agentconnect | 1561, 11-30 | `packages/daemon/src/runtimes/registry.ts` |
| AgentRQ gateway | agentrq/agentrq | 1200, 11-30 | `backend/internal/controller/acpregistry/acpregistry.go` |
| Harnss | OpenSource03/harnss | 398, 11-10 | `src/lib/engine/acp-agent-registry.ts` |
| Vibex | vibex-ai/vibex | 336, 11-30 | `crates/desktop-runtime/src/agent_install.rs` |
| anycode | anycode-ade/anycode | 63, 11-15 | `anycode-backend/src/acp_registry.rs` |
| hydra-acp | smagnuso/hydra-acp | 54, 11-23 | `src/core/config.ts`, README |
| ACP Patchbay (VS Code) | solutionsunity/acp-patchbay | 19, 11-27 | `src/orchestrator/stores/acp-registry.ts` |
| hermes.nvim | Ruddickmg/hermes.nvim | 7, 11-15 | `src/nvim/api/agents.rs`, README `url = ...registry.json` |

Claimed in the protocol clients page, code not checked: Athas (3297, AGPL; its docs describe an own "Integrations catalog", so auto-pickup UNVERIFIED), Open Knowledge, littleguys, Zorvo, AcpAgent Client (archived), Threadlines, WrongStack. Embarcadero Kai documents registry support (search result only).
Not automatic: `formulahendry/vscode-acp` only lists registry names in a quick-pick (`src/extension.ts` browse command), no install. Martty ships a registry snapshot (refresh behaviour UNVERIFIED). Paseo hand-copies entries into its own catalog.

## 3. Use today without any PR

- **Via pi-acp**: pi-acp honours `PI_ACP_PI_COMMAND` (`src/acp/agent.ts`, `src/index.ts`) and spawns `<cmd> --mode rpc --no-themes`; typo accepts both flags. So `PI_ACP_PI_COMMAND=typo` makes every pi-acp client drive typo. Not tested end to end; pi-acp may look in pi's config/session directories (UNVERIFIED; try `PI_CODING_AGENT_DIR`).
- **Native** `typo acp` by client:
  - Zed: settings `agent_servers: {"Typo": {"type":"custom","command":"typo","args":["acp"]}}`
  - JetBrains: `~/.jetbrains/acp.json` `agent_servers` with command/args
  - Xcode 26.6+: Settings > Intelligence > Agents > Add an Agent (per https://docs.devin.ai/cli/acp/xcode)
  - Qt Creator: ACP Servers > Add > Template Custom
  - acpx: `acpx --agent 'typo acp' ...` or `agents` in `~/.acpx/config.json`
  - Toad: `toad acp "typo acp"`
  - avante.nvim: `acp_providers`; agentic.nvim: `acp_providers`; CodeCompanion: user-defined/extended ACP adapter; hermes.nvim: custom agent
  - agent-shell: add an `agent-shell-make-agent-config` entry to `agent-shell-agent-configs`
  - obsidian-agent-client: custom agent in settings
  - VS Code ACP Client: `acp.agents` setting; acp-ui: JSON agent config
  - DeepChat manual agent; codeg custom agent; Harnss custom agent
  - Paseo: `config.json` `agents.providers.<id> = {"extends":"acp","label":"Typo","command":["typo","acp"]}`
  - Nori CLI: `[[agents]]` with `distribution.local`
  - cc-connect: `type = "acp"`, `cmd`, `args`; Mitto: `acp_servers`; wechat-acp: `--agent "typo acp"`
  - Happy: `happy acp` has a custom command mode (`packages/happy-cli/src/index.ts`; exact syntax UNVERIFIED)
  - Intelligent Terminal: Settings > AI Agents > Add custom agent
  - Pulsar `agents` map; chrome-acp: `acp-proxy typo acp`; Sublime ACP and Unity clients: command settings

## 4. PR targets: clients with hardcoded agent lists

Pattern: wait for a release; none of these state a star bar for agents, but maintainers will likely weigh adoption.

| Target (stars, last push, licence) | pi already? | Files to touch | Effort | Policy / precedent | Typo-side need |
|---|---|---|---|---|---|
| **openclaw/acpx** (3486, 11-30, MIT) | yes, `src/agent-registry.ts`, `agents/Pi.md` | `src/agent-registry.ts`, `agents/Typo.md`, `agents/README.md`, `docs/agents.md`, `skills/acpx/SKILL.md`, `test/agent-registry.test.ts` | S | Bugs/fixes welcome, API changes discussed first; strict checks plus live proof. Merged https://github.com/openclaw/acpx/pull/862 (Octomind); closed #470 (Junie) | installable release |
| **avante-corp/avante.nvim** (18218, 11-30, Apache-2.0) | yes, `lua/avante/config.lua` `["pi"]` | `lua/avante/config.lua` | S | no agent-specific rules found. Merged https://github.com/avante-corp/avante.nvim/pull/3418 (pi-acp) and #3419 (hermes), both by members; older outside Kiro PRs #2957/#3006 closed | none |
| **olimorris/codecompanion.nvim** (6960, 11-29, Apache-2.0) | no pi-acp hit | `lua/codecompanion/adapters/acp/typo.lua`, `lua/codecompanion/config.lua`, `doc/configuration/adapters-acp.md`, `doc/index.md` | S/M | Discussion first; PR template with AI declaration; strict style; "omakase" selectivity. Merged /pull/3034 (KiloCode); /pull/3357 (Grok) still open; #3053 closed. Low odds while new | none |
| **carlos-algms/agentic.nvim** (670, 11-08, MIT) | yes, `lua/agentic/config_default.lua` | `config_default.lua`, `doc/agentic.txt`, `README.md`, icon in `.github/assets/images/` | S | New provider needs discussion first; draft PRs; no fully AI-generated PRs. Merged /pull/237 (Kiro); closed /pull/244 (Hermes+OMP), /pull/321 (MiniMax) | none |
| **xenodium/agent-shell** (2120, 11-30, GPL-3.0) | yes, `agent-shell-pi.el` | `agent-shell-typo.el`, `agent-shell.el`, `README.org`, test file | S/M | Feature request first; maintainer is selective. Merged /pull/878 (OpenClaw), /pull/232 (pi); /pull/567 (new small agent) closed | none |
| **RAIT-09/obsidian-agent-client** (2490, 11-17, Apache-2.0) | yes, `src/services/preset-agents.ts`, `docs/agent-setup/pi.md` | `preset-agents.ts`, `docs/agent-setup/typo.md` + about 12 doc files listed in `AGENTS.md`, test | M | Issue first for features. Merged /pull/426 (IBM Bob, outside); /pull/379 (MiniMax) closed. Popularity likely matters | none |
| **jupyter-ai-contrib/jupyter-ai-acp-client** (15, 11-19, BSD-3) | no | `jupyter_ai_acp_client/acp_personas/typo.py`, `pyproject.toml` entry point `jupyter_ai.personas`, README | S/M | no CONTRIBUTING found. Alternatively publish own package with that entry point (no PR) | `--version`, auth detection |
| **batrachianai/toad** (3520, 05-26, AGPL-3.0) | no | `src/toad/data/agents/<domain>.toml` | S | AI PRs need a maintainer-approved discussion; stale since May; /pull/310 open since Sept. Merged /pull/248 (Kiro) | install command, website domain for identity |
| **marimo-team/marimo** (23814, 11-30, Apache-2.0) | no | `frontend/src/components/chat/acp/state.ts` (union, `AGENT_CONFIG`, list), docs, icon | S code, hard to merge | CLA; issue labelled `ready` plus maintainer approval. Only 5 big agents listed; no custom option found. Expect rejection | runs via `stdio-to-ws` |
| **getpaseo/paseo** (26421, 11-30) | native pi provider | `packages/app/src/data/acp-provider-catalog.ts`, `.../assets/acp-provider-icons.ts`, `public-docs/supported-providers.md` | S | "Pull requests are closed by default"; discussion first. Open precedents /pull/8215, /pull/6032; #4631 closed. Very low odds | release |
| **aaif-goose/goose** (57168, 11-30, Apache-2.0) | yes, `crates/goose/src/providers/pi_acp.rs` | new `providers/typo_acp.rs`, `init.rs`, `mod.rs`, `inventory/registrations.rs`, tests, `documentation/docs/guides/acp-providers.md` | M | PRs without a "Ready" issue are closed. Generic custom ACP PR /pull/12044 closed; /pull/13587 (agy) open. Today: goose `pi-acp` provider with `PI_ACP_PI_COMMAND=typo` (untested) | adoption |
| **microsoft/intelligent-terminal** (2289, 11-30, MIT) | no hit | about 14 files incl. `tools/wta/src/agent_registry.rs`, `src/cascadia/inc/AgentRegistry.h`, settings UI, icon, policies (skill `.github/skills/add-acp-agent-support/`) | L | Issue/spec discussion first; CLA UNVERIFIED. Merged /pull/458 (OpenCode). Custom agent already works | popularity |
| **formulahendry/vscode-acp** (416, 05-16, MIT) | no | `package.json` `acp.agents` default, `README.md` | S | Stale since May; /pull/68, /pull/59 open unmerged. Low value | npx package |
| **formulahendry/wechat-acp** (856, 08-15, MIT) | yes, `src/config.ts` | `src/config.ts`, README | S | policy UNVERIFIED; quiet since August | none |
| **debjan/sublime-acp** (10, 11-25, MIT) | yes, `ACP.sublime-settings` | `ACP.sublime-settings`, `docs/configuration.md` | S | no CONTRIBUTING | none |
| **tilework-tech/nori-cli** (198, 11-30, Apache-2.0) | yes, `nori-rs/acp-host/src/registry.rs` | same file, `docs/agents.md` | M | policy UNVERIFIED; config entry works today | release |
| **jazzenchen/VibeAround** (539, 09-05, MIT) | yes, `src/resources/agents.json` | that file | S/M (other touchpoints UNVERIFIED) | policy UNVERIFIED | release |
| **generalaction/emdash** (6323, 11-30, Apache-2.0) | yes, `packages/plugins/src/agents/impl/pi/` | new `impl/typo/` plugin plus registration | M | no new-agent rule found. Custom-command support UNVERIFIED | PTY/ACP behaviour check |

## 5. Documentation list PRs (cheapest)

**agentclientprotocol/agent-client-protocol** (4784, 11-30). Files: `docs/get-started/agents.mdx` (typo as agent, alphabetical) and `docs/get-started/clients.mdx` "CLI and TUI" (typo also drives ACP agents as subagents, `src/harness/acp.rs`). Effort S. Plain PR; many small outside entries merged recently, e.g. https://github.com/agentclientprotocol/agent-client-protocol/pull/2994 (adds to both pages, merged next day). No star bar found. No auth requirement. Today's blocker is only that there is nothing to install. Pi is listed there via pi-acp.

## 6. Other clients: custom-config only or needing more checking

- AionUi (34587, 11-05), Orca (147126, 11-30): ACP clients per protocol page; custom ACP command support and agent-list files UNVERIFIED.
- Compozy (2925): custom `[providers.<name>]` with `command` (`packages/site/content/docs/agents/providers.mdx`).
- Codeg, DeepChat, Harnss, hydra: covered by registry plus custom entry.
- Mjolnir, Martty, Kettu, ACP UI, ACP Pro, Multicoder, Exo, Poolside Assistant, Ferngeist, Agmente, VACP, Zusia, SpurCode/SpurLab, Kangaroo, Kate/KateAI (https://github.com/orgs/agentclientprotocol/discussions/2880) and the long tail on the clients page: not individually audited. Most take any stdio command (UNVERIFIED per project).

## 7. Rejected

| Target | Reason |
|---|---|
| Zed agent-server extension (zed-industries/extensions) | deprecated; registry replaces it |
| Zed core, Qt Creator, JetBrains | no PR needed or closed; registry covers them |
| YishenTu/claudian (16138) | CONTRIBUTING: new provider PRs are not accepted |
| logancyang/obsidian-copilot (8062) | curated backends (OpenCode, Codex); no generic ACP entry found |
| coder/agentapi | archived |
| sidequery/duckdb-acp, DiscreteTom/juan, ClickPM/AcpAgentClient | archived |
| nuskey8/UnityAgentClient | no push since 2025-11; custom command already works |
| donivatamazondotcom/obsidian-agent-console (20) | small fork; nothing to gain over custom config |
| Xcode, JetBrains, Devin Desktop, Tidewave hosted parts | vendor-controlled lists (Xcode takes custom agents) |
| ACP SDKs (typescript/python/rust/kotlin/go) | libraries, no agent list to join |

## 8. Suggested order

1. typo: terminal auth + login-only flag + tests; version-free archive path; icon.
2. Publish a release and `typo-code` on npm (npx entry avoids the binary layout trap).
3. Registry PR (covers section 2).
4. Protocol docs agents + clients PR.
5. Document custom-config snippets (section 3) in typo's docs.
6. acpx, avante, agentic.nvim (discussion first); others once there is adoption.

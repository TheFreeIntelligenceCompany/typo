# typo support in GUI / desktop / web / mobile / chat-bot front-ends

Research date 2026-11-30. Read-only. Stars and dates come from the GitHub GraphQL API (date = default-branch head commit). Source facts come from raw files or tree listings at HEAD. Nothing was run against these apps: every "usable today" is read from code or docs, **not tested end to end**. Package name for install hints: `typo-code` (command stays `typo`).

## 0. Fix first on the typo side: version gating

`typo --version` prints `0.1.0` (checked on the installed binary; `src/lib.rs` ~417). Several front-ends compare that number with **Pi's** version scale:

| Consumer | Rule | Effect on typo 0.1.0 | Evidence |
|---|---|---|---|
| T3 Code | Pi `<0.84.3` = `broken` | **Hard refusal** before RPC discovery | `apps/server/src/provider/model-manifest.json` (`compatibility[driver=pi]`), `packages/provider-pi/src/server/status.ts` (`brokenVersionDetail`) |
| ccteam | `MIN_PI_VERSION (0,83,0)` | **Hard failure** ("unsupported; upgrade") | `crates/ccteam-harness/src/execution/pi_rpc/mod.rs` |
| Jean | `<0.80.4` assumed not to emit `agent_settled` | Run ends on `agent_end` (behavior change) | `jean-core/src/pi_cli/commands.rs`, `jean-core/src/chat/pi.rs` |
| Multica | MCP floor 0.99.0 (built-in runtime only; custom profiles exempt); task supplements need 1.4.0 | Managed MCP / steering unavailable | `server/pkg/agent/pi.go`, `version.go` |
| Codeg | warns below 0.81.0 | Advisory only | `src/lib/pi-config.ts` |

Recommendation: give typo an opt-in (or invoked-as-`pi`) way to report a Pi-compatible version (e.g. `1.0.0`) from `--version`, or document a wrapper script. This unlocks more than any single PR. The T3 policy would rate `1.x` as supported/recommended.

Second note: many import/history features hard-code `~/.pi/agent`. Users can set the app's `PI_CODING_AGENT_DIR` (typo falls back to it) or accept that history import will not see `~/.typo/agent`.

## 1. T3 Code (detailed)

- https://github.com/pingdotgg/t3code. 84,920 stars, pushed 2026-11-30, MIT (name/logo trademarked).
- **Architecture:** driver registry in `apps/server/src/provider/builtInDrivers.ts` (Codex, Claude, Cursor, Grok, FX, OpenCode, Antigravity, Kiro, **Pi**, Muse, **AcpRegistry**). Per-provider packages: `packages/provider-pi/src/{settings.ts,server/{driver,adapter,rpc,status,mcpInjection,...}.ts}`, `packages/provider-acp-registry/`, `packages/provider-acp/`. Guide: `docs/internals/adding-a-provider.md`.
- **Pi is fully supported** (first class, many merged fixes; `docs/user/providers-pi.md`). It spawns `<binaryPath> --mode rpc [--no-session | --session p] <launchArgs> [--offline] [--no-extensions] [--no-tools] [--extension t3-mcp.ts]`, also `--version` and `auth check --provider X --json --no-refresh`. typo's parser has all those flags, an `auth check` command, and the RPC commands I spot-checked (`get_state`, `get_available_models`, `get_commands`, `get_session_stats`, `clear_queue`, `get_entries`, `agent_settled`).
- **Usable today?**
  - Route A, ACP (should work now, untested): Settings > Providers > Add provider > Show more > **Local ACP command**: `typo`, args `acp` (`docs/user/providers-acp.md`). No version gate seen. T3 picks "the first agent-managed auth method"; typo advertises none, so verify it connects.
  - Route B, Pi provider with **Binary path** = typo (richer: rewind, skills, permission modes): **blocked** by the 0.84.3 floor unless a wrapper reports >=0.84.3.
- **Contribution policy (`CONTRIBUTING.md`):** outside feature PRs not wanted; **"New providers" are auto-closed**, even for vouched contributors (`.github/VOUCHED.td`). Only bug fixes; 3 open PRs per person; ideas go to Discussions; some models' code is refused (Gemini other than Gemini 4 Neon, Muse Wonder other than Full).
- **Precedents (negative):** omp provider PR https://github.com/pingdotgg/t3code/pull/42773 (closed); omp-as-Pi-binary bug https://github.com/pingdotgg/t3code/issues/19490 closed "unsupported swap" (cites #8985). Open ideas: https://github.com/pingdotgg/t3code/discussions/6814 (omp, 46 votes), https://github.com/pingdotgg/t3code/discussions/35835.
- **Verdict:** no PR. Fix version reporting, document both routes. Effort for typo-side: S.

## 2. PR candidates, ranked

### A. Small registry/preset PRs with a realistic path

**openclaw/acpx** — https://github.com/openclaw/acpx. 3,486 stars, 2026-11-27, MIT. Headless ACP client used by OpenClaw.
- Integrates: ACP; `pi` = `pi-acp` adapter. No typo.
- Files: `src/agent-registry.ts` (`AGENT_DEFINITIONS`: `typo: {name:"typo", argv:["typo","acp"]}`), new `agents/Typo.md`, `agents/README.md`, `skills/acpx/SKILL.md`, `docs/agents.md`, `test/agent-registry.test.ts`. S.
- Policy: bugs/focused fixes welcome, discuss larger changes in an issue; read `VISION.md`; PR template wants real evidence; live test `ACPX_LIVE_AGENTS`; no CLA seen. No popularity bar written.
- Precedent: https://github.com/openclaw/acpx/pull/862 (Octomind, merged 2026-10-06), /561 (fx), /610 (Junie).
- Today: `acpx --agent 'typo acp' ...`, `~/.acpx/config.json` `agents.typo.argv`, or `PI_ACP_PI_COMMAND=typo acpx pi ...`.
- Blockers: needs an installable release; `pnpm run test:live` expects the built-in to answer.

**slopus/happy** — https://github.com/slopus/happy. 24,913 stars, 2026-11-30, MIT. Mobile/web remote.
- Integrates: native wrappers plus generic ACP (`happy acp`). No Pi support found by path; open request https://github.com/slopus/happy/issues/1417.
- Files: `packages/happy-cli/src/agent/acp/acpAgentConfig.ts` (`KNOWN_ACP_AGENTS`), `packages/happy-cli/README.md`. S (only a command alias; app icons/flavor would be M).
- Policy (`docs/CONTRIBUTING.md`): PRs welcome, show video/screenshot proof, resolve bot review; core changes need discussion; new features are third priority.
- Today: `happy acp -- typo acp`.
- Precedent: Hermes ACP PR https://github.com/slopus/happy/pull/1702 (open since 08-16), /1322 (closed). Expect slow review.

**RAIT-09/obsidian-agent-client** — https://github.com/RAIT-09/obsidian-agent-client. 2,490 stars, 2026-11-15, Apache-2.0. (Obsidian GUI; overlaps editor category.)
- Integrates: ACP; 11 presets including Pi (via pi-acp) plus custom agents.
- Files: `src/services/preset-agents.ts`, `src/types/agent.ts` (verify), new `docs/agent-setup/typo.md`. S.
- Policy: **open an issue first** for new features. Niche agents may be declined (no written bar).
- Precedent: Pi preset https://github.com/RAIT-09/obsidian-agent-client/pull/405, IBM Bob /426, Grok /419 (merged).
- Today: custom agent `typo` args `acp`.

**multica-ai/multica** — https://github.com/multica-ai/multica. 58,503 stars, 2026-11-30, source-available (modified Apache; contributions accept license condition 2, maintainer may relicense).
- Integrates: Go backends per protocol family; `pi` family (`-p --mode json`, or `rpc`); **fork registry** designed for exactly this: "Adding a new compatible fork ... is a descriptor entry".
- Files: `server/pkg/agent/builtin_runtimes.go` (new entry: ID typo, ProtocolFamily pi, `MULTICA_TYPO`, `.typo/skills`), `scripts/agent-cli-command-names.txt`, install/provider docs under `apps/docs/content/docs/`, model discovery/icon. S-M. A reviewer will test session resume and MCP.
- Policy: PR template (Problem/Goal/Proposal...), screenshots for UI. Open to runtimes; review is demanding.
- Precedents: omp merged https://github.com/multica-ai/multica/pull/6514; Prime Agent pi-family closed with review notes https://github.com/multica-ai/multica/pull/7876 ("interested", stale + resume broken); Command Code open /7963.
- Today: `MULTICA_PI_PATH=typo` (env naming inferred from the probe/`MULTICA_<ID>_PATH` convention; verify) or a custom runtime profile with protocol family pi and command `typo`.
- Blockers: version floors above; popularity not written down but likely judged.

**generalaction/emdash** ("Emdash Classic") — https://github.com/generalaction/emdash. 6,323 stars, 2026-11-30, Apache-2.0.
- Integrates: PTY terminal agents defined as plugins, with hook extension; `pi` and `oh-my-pi` supported.
- Files: new `packages/plugins/src/agents/impl/typo/{index.ts,icon.ts,plugin-file.ts}`, `packages/plugins/src/agents/registry.ts`. S-M.
- Policy (`CONTRIBUTING.md`): small focused PRs; no CLA or bar found in the sections searched. "Classic" naming suggests a successor product: UNVERIFIED how long providers will be accepted (a provider merged 11-23).
- Precedents: https://github.com/generalaction/emdash/pull/3443 (IBM Bob, merged 11-23), /844 (Pi).
- Today: per-agent command override UNVERIFIED; running `typo` in a terminal works.
- Blocker: `hostDependency` is `npmDependency`; typo needs an npm package (`typo-code`) or a different dependency type.

**ParadevAI/Paradev** (formerly superset-sh/superset) — https://github.com/ParadevAI/Paradev. 17,002 stars, 2026-11-30, MIT.
- Integrates: terminal agent presets + wrapper/hook scripts; Pi and omp supported (`packages/agent-setup/src/agent-wrappers-pi.ts`).
- Files: `packages/shared/src/builtin-terminal-agents.ts`, `agent-catalog.ts`, `packages/agent-setup/src/agent-wrappers-typo.ts` (+ `agent-wrappers.ts`, targets, template). M.
- Policy: **issue first** for features; **CLA** bot; screenshots.
- Today: custom/overridden terminal preset command (`packages/shared/src/agent-custom.ts` allows `command` override).

**stablyai/orca** — https://github.com/stablyai/orca. 147,138 stars (as returned by API), 2026-11-30, MIT.
- Integrates: PTY TUI agent catalog + hooks, some structured/ACP chat; Pi and omp supported.
- Files: `src/shared/agent-launch/catalog/{tui-agent.ts,tui-agent-config.ts,tui-agent-display-names.ts,tui-agent-detection-commands.ts}`, `src/renderer/src/lib/agent-catalog/agent-catalog-entries*.ts`, `mobile/src/agents/*`. M.
- Policy (`.github/CONTRIBUTING.md`): **linked issue required** for outsiders, full PR template. Many "add agent" PRs sit open for months (e.g. https://github.com/stablyai/orca/pull/7857 since July, /49420, /51966): low merge odds.
- Today: per-agent command override (`agentCmdOverrides`, `.../startup/tui-agent-launch-command-override.ts`) set Pi to `typo`; README: any CLI agent runs.

**agent-of-empires/agent-of-empires** — 5,202 stars, 2026-11-30, MIT. TUI + web dashboard.
- Integrates: tmux detection manifests, hooks, ACP; Pi and omp.
- Files (from `docs/development/adding-agents.md`): `src/agents.rs`, `src/tmux/detect/manifests/typo.toml`, `status_detection.rs`, `src/acp/{agent_registry,agent_profiles,install_hints}.rs`, `docker/Dockerfile`, docs. M.
- Policy: discuss significant features in an issue; "simple core"; disclose AI use; no generated replies to reviewers.
- Today (config only): `session.agent_command_override = {pi="typo"}`, or `custom_agents={typo="typo"}`, `agent_detect_as={typo="pi"}`, `agent_acp_cmd={typo="typo acp"}`.

**tiann/hapi** — https://github.com/tiann/hapi. 5,477 stars, 2026-11-30, AGPL-3.0. Mobile/web.
- Integrates: `pi --mode rpc --extension` (`cli/src/pi/`).
- Best small PR: add `HAPI_PI_PATH` override in `cli/src/agent/agentLaunchCommand.ts` (+ test, docs); overrides exist only for claude/copilot/dsh. S. A full typo flavor would be L.
- Policy: welcome; issue first for significant features; disclose AI model.
- Precedents: Pi support https://github.com/tiann/hapi/pull/862, Copilot ACP /1245.
- Today: only by putting a `pi` symlink to typo earlier on PATH (untested).

**coollabsio/jean** — https://github.com/coollabsio/jean. 1,444 stars, 2026-11-30, Apache-2.0.
- Integrates: `pi --mode rpc` / `--mode json` backend.
- Best PR: custom Pi binary path preference (`jean-core/src/pi_cli/config.rs` + preferences UI; `src/services/pi-cli.ts`, `src/types/pi-cli.ts`). S-M. Separate backend: L (precedent https://github.com/coollabsio/jean/pull/398).
- Policy: plain fork/PR, `bun run check:all`; no CLA seen.
- Today: set Pi source to "path" and symlink `pi`->typo on PATH (version caveat above).

**svkozak/pi-acp** — 799 stars, 2026-11-21, MIT. Adapter used by acpx, Codeg, OpenAB, Obsidian, AoE and others.
- Already supports `PI_ACP_PI_COMMAND` (`src/index.ts`, `src/pi-rpc/command.ts`). Small bug PR: `src/acp/agent.ts` calls literal `pi --version` and suggests upstream npm package even when overridden. S. No CONTRIBUTING found in tree. Not needed for typo itself (it has native `acp`).

### B. Possible, lower value or higher friction

| Target | Stars / date / license | Integration; today | PR files; effort | Policy / odds |
|---|---|---|---|---|
| [getpaseo/paseo](https://github.com/getpaseo/paseo) | 26,421 / 11-30 / custom (NOASSERTION) | Built-in Pi RPC, omp, ACP catalog, plugins. **Today, documented for Pi forks**: config provider `{"extends":"pi","command":["typo"],"options":{"sessionDir":"~/.typo/agent/sessions"}}` (`docs/custom-providers.md`), or `extends:"acp"`, command `["typo","acp"]` | `packages/app/src/data/acp-provider-catalog.ts`, `acp-provider-icons.ts` + svg; S. Alternative with no PR: publish a plugin | **PRs closed by default**, features via Discussions, QA video required. Catalog PRs: merged /3471, many closed |
| [siteboon/claudecodeui](https://github.com/siteboon/claudecodeui) (CloudCLI) | 14,859 / 11-27 / AGPL-3.0 | No Pi on main. Open Pi provider PR https://github.com/siteboon/claudecodeui/pull/1324 (since 09-13, runs `pi -p --mode json`); omp PRs /1076, /1143 closed. Today: only its shell tab | `server/modules/providers/list/<p>/*`, registry, UI; L. Better: comment-level ask for binary override on #1324 | Discuss features first; low odds |
| [iOfficeAI/AionUi](https://github.com/iOfficeAI/AionUi) + [AionCore](https://github.com/iOfficeAI/AionCore) | 34,587 / 11-05; Core 135 / 10-14; Apache-2.0 | ACP; Pi and omp builtins. **Today: custom ACP agent** `typo acp` | AionCore `crates/aionui-db/migrations/0NN_add_typo_builtin_acp_agent.sql` (cf. `023_add_pi_...`, `031_add_omp_...`) + AionUi icon; S-M | Atomic PR rules. Precedents AionCore /618, /717 merged. AionCore quiet since 10-14 (may have moved: UNVERIFIED) |
| [spacering-net/codeg](https://github.com/spacering-net/codeg) (was xintaofei) | 4,774 / 11-30 / Apache-2.0 | ACP; Pi via pi-acp. **Today**: `PI_ACP_PI_COMMAND=typo` in Pi env, or custom agent `typo acp` | built-in agent: `src-tauri/src/acp/registry.rs`, models, parser, UI; M-L | "Issues and PRs welcome"; built-ins come from ACP registry first |
| [chenhg5/cc-connect](https://github.com/chenhg5/cc-connect) | 16,529 / 11-29 / no SPDX license returned | Pi adapter + generic ACP. **Today**: `type="pi"`, `cmd="typo"` (`agent/pi/pi.go`), or `type="acp"`, `cmd="typo"`, `args=["acp"]` | only a `config.example.toml`/README example; S. First-class `agent/typo` M | Welcoming; `go test ./...`. Precedent /1281, /131 |
| [openabdev/openab](https://github.com/openabdev/openab) | 858 / 11-26 / MIT | ACP; Discord/Slack. **Today**: `command` = typo, args `acp` | `Dockerfile.typo`, `docs/typo.md`, README table; S-M (needs published binary) | **Discord discussion URL mandatory, auto-close in 24h**; prior-art section |
| [openclaw/openclaw](https://github.com/openclaw/openclaw) | 395,481 / 11-30 / MIT | acpx plugin. **Today**: override `agents.<id>.command/args` in acpx plugin config (`docs/tools/acp-agents-setup.md`; exact custom-id support UNVERIFIED) | do acpx first; core PR not advised | New features should be plugins; issue first; 20-PR cap |
| [BytePioneer-AI/codex-host](https://github.com/BytePioneer-AI/codex-host) | 3,614 / 11-30 / LGPL-3.0 | Per-harness adapters incl. Pi, omp. **Today**: `PI_COMMAND=typo` (`packages/adapters/pi/src/command.ts`) | new `packages/adapters/typo/` (skill `.agents/skills/codexhost-add-harness/SKILL.md`); M | Discuss larger features first; UI demo required |
| [firstintent/ccteam](https://github.com/firstintent/ccteam) | 647 / 11-29 / MIT | Pi RPC; Telegram/Slack/Lark. `CCTEAM_PI_BIN=typo` but **version floor 0.83.0 blocks** | none needed after version fix | No CONTRIBUTING found |
| [cline/kanban](https://github.com/cline/kanban) | 1,395 / 11-06 / Apache-2.0 | PTY agent catalog, no Pi | `src/core/agent-catalog.ts`, `src/terminal/agent-registry.ts`; M | New CLI agents explicitly wanted, feature PRs not; issue first. Quiet for 3 weeks |
| [johannesjo/parallel-code](https://github.com/johannesjo/parallel-code) | 1,110 / 11-30 / MIT | PTY agents; **today: custom agents** (`src/lib/custom-agents.ts`) | `electron/ipc/agents.ts`; S | Friendly; comment/issue first for larger change |
| [vibex-ai/vibex](https://github.com/vibex-ai/vibex) | 336 / 11-30 / AGPL-3.0 | ACP. **Today**: register any ACP executable | preset only; S | policy UNVERIFIED |
| [formulahendry/vscode-acp](https://github.com/formulahendry/vscode-acp), [acp-ui](https://github.com/formulahendry/acp-ui), [wechat-acp](https://github.com/formulahendry/wechat-acp) | 416 / 519 / 856; last 05-2026 to 08-2026; MIT | ACP. **Today**: custom agent / raw command | preset lists; S | No CONTRIBUTING; stale, low odds |
| [OpenSource03/harnss](https://github.com/OpenSource03/harnss) | 398 / 06-19 / MIT | ACP registry + custom agents (today) | none | stale |
| [littlebearapps/untether](https://github.com/littlebearapps/untether) | 77 / 11-16 head / MIT | Telegram; `pi --print --mode json`, command hard-coded, only `extra_args` | `src/untether/runners/pi.py` configurable command (S) or new runner (steps in CONTRIBUTING); PR to `dev` | Accepts runners. Today: PATH symlink |
| [banteg/takopi](https://github.com/banteg/takopi) | 1,063 / 05-25 / MIT | same runner design, command `pi` | no PR; publish engine plugin via `takopi.engine_backends` entry point | stale since May |
| [FaqFirebase/pi-desktop](https://github.com/FaqFirebase/pi-desktop) | 452 / 11-26 / Apache-2.0 | Spawns Pi or omp; **today: set binary path in Settings** (`src/main/pi-binary-resolution.ts`, version pattern only `\d+.\d+`) | third engine kind: M | **CLA**; target `Dev` branch |
| [imrj05/orbit](https://github.com/imrj05/orbit) | 176 / 11-30 / Apache-2.0 | `pi --mode rpc`; **today: `PI_BIN=typo`** (`crates/orbit-rpc/src/client.rs`); it also patches Pi's install, so extras may fail | none | "pi CLI is the only agent runtime" invariant: typo PR unlikely |
| [alexei-led/ccgram](https://github.com/alexei-led/ccgram) | 289 / 11-30 / MIT | tmux; **today: `CCGRAM_PI_COMMAND=typo`** (`docs/providers.md`); process-name autodetect may miss typo | `src/ccgram/providers/pi*.py`; S | **Issue required**, new providers need prior agreement |
| [UNLINEARITY/CLI-WeChat-Bridge](https://github.com/UNLINEARITY/CLI-WeChat-Bridge) | 582 / 11-29 / AGPL-3.0 | Pi TUI + extension bridge (`src/bridge/bridge-adapters.pi.ts`) | command override UNVERIFIED | PR description checklist |
| [0xranx/golembot](https://github.com/0xranx/golembot) | 322 / 10-31 / MIT | engine classes, no Pi engine | `src/engine.ts`, `src/engines/typo.ts`, docs; M | "Adding a New Engine" guide, open |
| [xiaotonng/pikiloom](https://github.com/xiaotonng/pikiloom) | 291 / 11-30 / MIT | drivers (claude, codex, gemini, hermes) + "any CLI/ACP" registry (config path UNVERIFIED) | `src/agent/drivers/typo.ts`, `driver.ts`; M | Open; guide lists these files |
| [agentconnect-md/agentconnect](https://github.com/agentconnect-md/agentconnect) | 1,561 / 11-30 / Apache-2.0 | ACP daemon; Pi and "any ACP runtime" | files UNVERIFIED | issue first; PR review rules; sign-off rules |
| [HarnessRouter/harnessrouter](https://github.com/HarnessRouter/harnessrouter) | 4,610 / 11-30 / Apache-2.0 | 31 harness bases incl. Pi, omp | L (measured verification required, `docs/harness-verification.md`) | issue first |
| [leepokai/Codync](https://github.com/leepokai/Codync) | 2,566 / 11-30 / Apache-2.0 | ACP registry agents + Pi adapter | listing typo in the **official ACP registry** is the route; no Codync PR | custom-command support UNVERIFIED |
| [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent) | 267,252 / 11-30 / MIT | plugin catalog has ACP model providers (kimchi, mistral-acp) | publish own plugin repo, then `plugin-catalog/typo-acp.yaml` (40-hex SHA pin); M | Third-party integrations must be standalone plugins; owner submits |
| [nanocoai/nanoclaw](https://github.com/nanocoai/nanoclaw) | 31,187 / 11-27 / MIT | providers shipped as skills; no ACP/Pi | `.claude/skills/add-typo/...`; L | Features not accepted in source; skills should be broadly useful |
| [smtg-ai/claude-squad](https://github.com/smtg-ai/claude-squad) | 8,891 / 11-13 / AGPL-3.0 | tmux, any program. Today `cs -p typo` (flag from prior knowledge, UNVERIFIED) | docs only | **CLA** |
| [manaflow-ai/cmux](https://github.com/manaflow-ai/cmux) | 29,028 / 11-30 / custom | terminal; Pi/omp hooks (`cmux-tui/crates/cmux-tui/assets/agent-hooks/pi.ts`, `agent-chat/adapters/pi.ts`, `Resources/bin/cmux-pi-wrapper`). typo runs as plain program today | M-L | **CLA** |
| [humanlayer/humanlayer](https://github.com/humanlayer/humanlayer) | 12,980 / 11-23 / Apache-2.0 | Claude, Codex, OpenCode, Pi | L | **Vouch required; bot closes others' PRs** |
| [golutra/golutra](https://github.com/golutra/golutra) | 3,890 / 11-19 / custom | integration UNVERIFIED | UNVERIFIED | **CLA** |

Terminal multiplexer/orchestrator tools overlap another research category; treat those rows as brief.

## 3. Rejected (no viable PR)

- pingdotgg/t3code: new providers auto-closed (see section 1; still usable via ACP).
- BloopAI/vibe-kanban (28,863): README says it is sunsetting.
- coder/agentapi (archived, deprecated). coder/mux, now coder/xum (2,083): own agent loop.
- omnara-ai/omnara: now a managed-agent platform with its own harness kernel; no external-CLI adapter found.
- winfunc/opcode (22,476): Claude Code GUI; no Pi/ACP files; quiet since 11-06.
- amantus-ai/vibetunnel: generic terminal (typo works today by running it); quiet since 08-05.
- stravu/crystal: replaced by Nimbalyst. nimbalyst/nimbalyst (2,132): Claude/Codex/OpenCode, no Pi or ACP path found by filename (UNVERIFIED deeper); DCO sign-off.
- 21st-dev/1code: archived.
- remorses/kimaki (1,457): OpenCode only.
- cyrusagents/cyrus: README/tree show no Pi or generic ACP hook (UNVERIFIED deeper).
- craft-ai-agents/craft-agents-oss (7,342, was lukilabs): embeds Pi SDK in-process; no binary swap.
- rivet-dev/sandbox-agent (now rivet-dev/agents): embeds Pi as library packages.
- cyhhao/vibe-remote (now avibe-bot/avibe, 656): Claude/Codex/OpenCode backends; no Pi seen (UNVERIFIED deeper).
- Dimillian/CodexMonitor: Codex only, quiet since 03-2026. standardagents/dmux (quiet since 08-16), builderz-labs/mission-control (no CLI adapter for this found, UNVERIFIED), OpenHands/OpenHands (own agent; ACP use UNVERIFIED, no Pi files).
- **Pi-SDK UIs (cannot run another binary; they import `@earendil-works/pi-coding-agent`)**: agegr/pi-web (8,488), jmfederico/pi-web, Gang-of-Beads/pi-web, abcwyc/pi-agent-desktop, Jaxton07/percho, justhil/pi-app, DLYZZT/pi-desktop, benedict2310/TelePi, BlackBeltTechnology/pi-agent-dashboard, J3n5en/EnsoCode, heyhuynhgiabuu/openpi, spongioblast/spopi, duzhenxun/pop-agent, RyderAsKing/PiChamber, thecodacus/pithagoras, Gentleman-Programming/gentle-shell. At most they could display typo's Pi v3 sessions if pointed at the same directory (untested).
- Not determined: vastsa/PI-Desktop (8,358; bundled harness, no external-binary evidence), jacobaraujo7/remote_pi and Xpropel/Pi-Remote (extension-based; may load in typo's Node extension host, untested: worth a compatibility test, no PR needed).

## 4. Seen in search but not inspected

HazAT/ultimate, useLexora/Lexora, sesori-ai/sesori_apps_monorepo, crabtalk/cydonia, tuchg/Lucarne, jazzenchen/VibeAround, ebibibi/ebi-agent-chat-relay, Crokily/pi-discord-gateway, Opendray/opendray, rcarmo/vibes, microsoft/intelligent-terminal, Enderfga/claw-orchestrator, prassanna-ravishankar/repowire, theopenbee/openbee, compozy/compozy, hoangsonww/Claude-Code-Agent-Monitor, amplifthq/openmeld, and many sub-100-star pi front-ends (several drive `pi --mode rpc`, e.g. MaliNamNam/pi-phone, atrium-cloud/pi-acp). GitHub search was not exhaustive.

## 5. Suggested order

1. typo-side: Pi-compatible `--version` option; publish a release (and `typo-code` package); end-to-end test `typo --mode rpc` under T3 Code / Paseo / cc-connect, and `typo acp` with empty `authMethods`.
2. Docs in typo (no PR anywhere): recipes for Paseo, AionUi, cc-connect, Codeg, happy, acpx, AoE, T3 ACP route, Obsidian.
3. First PRs: acpx, happy, obsidian-agent-client, hapi (binary override), jean (binary path).
4. After there are users: multica descriptor, emdash, Paradev, AionCore, AoE, orca.

# typo ecosystem targets: tooling, providers, CI, sandboxes, packaging, lists

Researched 2026-11-30, read-only. Stars and dates come from the GitHub GraphQL API that day. Files were read from raw.githubusercontent.com, GraphQL tree listings, and shallow clones (since deleted). Package name checked as `typo-code` (binary stays `typo`). **Nothing was run end to end against these tools**: every "works today" is from reading their docs or source. Anything unchecked is marked UNVERIFIED.

Stars/date are written as `★stars, last commit`.

## 0. Cross-cutting facts

- **No release is the main gate.** Anything that installs a binary (packagers, sandboxes, benchmarks, CI) needs a GitHub Release first.
- **typo identifies as pi** (`src/process_env.rs`: `AI_AGENT=pi`, `PI_CODING_AGENT=true`). Agent-detection registries (Hugging Face, std-env, Vercel detect-agent) will count typo as pi until this changes. Changing it trades off against Pi parity.
- **Universal workaround today:** many tools read `PI_CODING_AGENT_DIR`. Setting it to `~/.typo/agent` *inline for that tool's command* points the tool at typo (labelled "Pi"). Do not export `PI_CODING_AGENT_DIR` / `PI_CODING_AGENT_SESSION_DIR` globally: both pi and typo read them.
- **Already compatible with no PR:** `.agents/skills` and `~/.agents/skills` (`src/resources.rs:1261,1278`), AGENTS.md, project `.pi/mcp.json` (`src/mcp.rs:84`), Pi v3 session layout `<agent>/sessions/--cwd--/*.jsonl` (`src/session.rs:299-306`).
- **AI-authorship rules that affect how we submit:** codeburn CI rejects Claude co-author trailers; opentab forbids AI attribution; Homebrew requires AI disclosure and human-answered review; nixpkgs has an automation/AI policy (human accountable, no LLM prose, `Assisted-by:` trailer); Harbor wants human-written PR text; OpenUsage bans AI commit messages.
- Several projects require disclosing affiliation (codeburn, walkinglabs list).

## 1. Recommended order

**Now (no release needed, no stated bar):**
1. bradAGI/awesome-cli-coding-agents (S)
2. bubbleptr/awesome-pi, Alternative Distributions (S)
3. RyanAlberts/best-of-Agent-Harnesses (S, may land on "radar")
4. Picrew/awesome-agent-harness (S)
5. huggingface.js `agent-harnesses.ts` (S, after typo sets its own `AI_AGENT`)
6. Session tools with open contribution and no popularity bar: deja-vu, agentsview, toktrack, splitrail, fast-resume, memex, omnilogue, TokenTracker, tokscale (M each; maintainers may still ask for users)
7. peon-ping adapter (S/M)

**After a release:** own Homebrew tap formula and Scoop bucket (not PRs to third parties), AUR, numtide/llm-agents.nix, winget, aqua registry, nixpkgs, Docker sbx kit, coder/registry module, Harbor adapter (needs one user asking).

**After popularity:** homebrew-core, mise, Scoop Main, rulesync, Ollama launch, Vercel AI Gateway, Unsloth, simple-icons.

## 2. Awesome lists and directories

| Target | ★ / date / license | Pi listed | Files | Effort | Policy | Notes |
|---|---|---|---|---|---|---|
| [bradAGI/awesome-cli-coding-agents](https://github.com/bradAGI/awesome-cli-coding-agents) | 1506, 11-23, no license | yes, README.md:54 | `README.md` (Terminal-native > Open Source, sorted by stars) | S | "PRs welcome": CLI, reads/writes code or runs commands, active. No star bar; 0-star entries exist | Best single target. Open add-PRs daily, e.g. [#734](https://github.com/bradAGI/awesome-cli-coding-agents/pull/734) |
| [bubbleptr/awesome-pi](https://github.com/bubbleptr/awesome-pi) | 164, 11-30, CC0 | list is about Pi; forks `oh-my-pi`, `mu` under "Alternative Distributions" (README.md:462-467) | `README.md` (Chinese; check for other language files, UNVERIFIED) | S | "PRs welcome"; recent merges | Section defines forks with own agent core; typo is a Rust port, which fits closely |
| [RyanAlberts/best-of-Agent-Harnesses](https://github.com/RyanAlberts/best-of-Agent-Harnesses) | 1640, 11-29, CC-BY-SA | yes (#4) | `scripts/generate.py` (README is generated) | S | Issue or PR; early projects go to "On the radar"; co-author credit | A Rust harness PR (rpi, [#142](https://github.com/RyanAlberts/best-of-Agent-Harnesses/pull/142)) was closed; outcome reason UNVERIFIED |
| [Picrew/awesome-agent-harness](https://github.com/Picrew/awesome-agent-harness) | 1994, 11-04, no license | UNVERIFIED | `data/projects.yaml` only | S | "No hard star threshold"; needs `stars_snapshot`, concise summary | |
| [walkinglabs/awesome-harness-engineering](https://github.com/walkinglabs/awesome-harness-engineering) | 4825, 11-09, CC0 | UNVERIFIED | `README.md` | S | Self-submission allowed with disclosure; must be useful for harness design, not promo | Pitch as reference implementation (Pi-compatible Rust, no tokio). Medium fit |
| [ai-boost/awesome-harness-engineering](https://github.com/ai-boost/awesome-harness-engineering) | 5272, 11-30 | UNVERIFIED | `README.md` | S | Must address a specific harness pattern; no product marketing | Weak fit |
| [shaftoe/awesome-pi-coding-agent](https://github.com/shaftoe/awesome-pi-coding-agent) | 193, 11-30, MIT | auto-generated | none (daily discovery pipeline) | n/a | Auto-discovered; no PR | How to be discovered: UNVERIFIED (check `.github/workflows/pipeline.yml`) |
| Small ACP lists: tabtabtabai/awesome-acp (11★), nMaroulis/awesome-agent-client-protocol (5★), ishandutta2007/Awesome-CLI-Coding-Agents (6★), TartarusAIDev/awesome-ai-coding-agents (23★) | from repo search | UNVERIFIED | README | S | UNVERIFIED | Low value |

## 3. Session usage trackers

### [ccusage/ccusage](https://github.com/ccusage/ccusage) (★19680, 11-30, MIT)
- Integration: per-agent Rust adapters reading session files. Pi: `rust/adapters/pi/src/paths.rs`.
- **Works today, no PR:** `ccusage pi daily --pi-agent-dir ~/.typo/agent`, or `ccusage.json` `{"pi":{"stores":[{"name":"typo","path":"~/.typo/agent/sessions"}]}}` (docs/guide/pi/index.md:33-49).
- PR (auto-detect): likely refused. OMP auto-detect PRs [#1338](https://github.com/ccusage/ccusage/pull/1338), [#1979](https://github.com/ccusage/ccusage/pull/1979) closed; named stores [#1397](https://github.com/ccusage/ccusage/pull/1397) merged instead. Docs mention only: `docs/guide/pi/index.md`, S.
- Policy: automated contribution gate; issue first; maintainer `lgtm` before PR.

### [junhoyeo/tokscale](https://github.com/junhoyeo/tokscale) (★5923, 11-22, MIT; frontend AGPL)
- Pi: `crates/tokscale-core/src/clients.rs:489`, `sessions/pi.rs`; Pi forks (omp, senpi, kimchi, prime) each get their own id.
- Files (CONTRIBUTING.md checklist): `crates/tokscale-core/src/clients.rs`, `src/sessions/typo.rs`, `sessions/mod.rs`, `scanner.rs`, `lib.rs`, `crates/tokscale-cli/src/main.rs`, `crates/tokscale-cli/src/tui/client_ui.rs`, `packages/frontend/src/lib/types.ts` + `constants.ts`, `.github/assets/client-typo.png`, READMEs.
- Effort M/L. CLA required for `packages/frontend` changes. Precedent: [#1612 Qoder](https://github.com/junhoyeo/tokscale/pull/1612) merged; fx [#1159](https://github.com/junhoyeo/tokscale/pull/1159) closed.
- Today: `TOKSCALE_EXTRA_DIRS='pi:/abs/.typo/agent/sessions'` or `scanner.extraScanPaths` (README.md:1031,1117). Blocker: needs a logo.

### [getagentseal/codeburn](https://github.com/getagentseal/codeburn) (★11953, 11-27)
- Pi: `src/providers/pi.ts` (also serves omp), `docs/providers/pi.md`.
- Files: `src/providers/pi.ts` (or `typo.ts`), `src/providers/index.ts`, `tests/providers/typo.test.ts`, `docs/providers/typo.md`, `assets/providers/`, `app/renderer/assets/providers/`.
- Policy (strict): comment on an issue first; screenshot of real sessions parsed; disclose affiliation; one PR at a time; no Claude co-author trailer. Effort M.
- Today: default path is hardcoded to `~/.pi/agent/sessions`; no documented override (symlink only). Precedent [#1658](https://github.com/getagentseal/codeburn/pull/1658) merged; some new-provider PRs closed.

### [xiufengsun/TokenTracker](https://github.com/xiufengsun/TokenTracker) (★2315, 11-30, MIT)
- Pi: `src/lib/pi-session.js`; omp: `src/lib/omp-hook.js`, `omp-session.js`.
- Files: new session/hook modules in `src/lib/`, `src/commands/{init,status,sync}.js`, `src/lib/rollout.js`, `session-analytics.js`, dashboard logo, READMEs. Effort M.
- Policy: lightweight; privacy rule (token counts and timestamps only). Precedent [#871](https://github.com/xiufengsun/TokenTracker/pull/871), [#1071](https://github.com/xiufengsun/TokenTracker/pull/1071) merged. Today override: UNVERIFIED.

### [steipete/CodexBar](https://github.com/steipete/CodexBar) (★23484, 11-21, MIT)
- Pi: `docs/pi.md`, `Sources/CodexBarCore/PiFamilySessionRootResolver.swift`, `PiFamilySessionScanner.swift`, `Providers/Pi/PiProviderDescriptor.swift`.
- Today: honors `PI_CODING_AGENT_DIR` / `PI_CODING_AGENT_SESSION_DIR`, including from running Pi processes (docs/pi.md). Whether a `typo` process is detected: UNVERIFIED.
- PR: add typo roots to the family resolver. M. Precedent [#3246](https://github.com/steipete/CodexBar/pull/3246) merged; new OMP provider [#4610](https://github.com/steipete/CodexBar/pull/4610) closed. No CONTRIBUTING.md found; popularity expectation UNVERIFIED (likely).

### Smaller trackers
| Target | ★ / date | Pi file | Today | PR files / effort | Policy |
|---|---|---|---|---|---|
| [Piebald-AI/splitrail](https://github.com/Piebald-AI/splitrail) | 231, 11-26, MIT | `src/analyzers/pi_agent.rs:23` | symlink only | `pi_agent.rs`, `analyzers/mod.rs`; S/M | no CONTRIBUTING; precedent [#236](https://github.com/Piebald-AI/splitrail/pull/236) merged |
| [mag123c/toktrack](https://github.com/mag123c/toktrack) | 195, 11-30, MIT | `src/parsers/pi_agent.rs` | `PI_CODING_AGENT_SESSION_DIR` or `PI_AGENT_DIR` inline | `src/parsers/`; S/M | fork and PR |
| [hamidi-dev/opentab](https://github.com/hamidi-dev/opentab) | 99, 11-21, MIT | `docs/sources.md:248` | `--pi-dir ~/.typo/agent/sessions` | new backend; M | no AI attribution |
| [robinebers/openusage](https://github.com/robinebers/openusage) | 4660, 11-20, MIT | no Pi provider dir | no | rejected, see section 12 | |
| JeanMeijer/slopmeter | 164, 03-16 | README | UNVERIFIED | low value, stale | |

Menu bar / notch monitors with Pi readers (found by code search; override and policy UNVERIFIED): [Nanako0129/syrtis](https://github.com/Nanako0129/syrtis) (525★, `Sources/Syrtis/ExtraScanRoots.swift` suggests user-added roots today), [qunqin24/Pulse](https://github.com/qunqin24/Pulse) (674★, `Usage/Readers/SessionLogPaths.swift`), [nanvon/cc-bar](https://github.com/nanvon/cc-bar) (174★, `Core/Usage/PiJSONLScanner.swift`), [chattymin/PokeTokenBar](https://github.com/chattymin/PokeTokenBar) (578★), niyamvora/ILoveNotch (54★), soulduse/ai-token-monitor (367★, no license), [phun333/pi-infobar](https://github.com/phun333/pi-infobar) (98★, 07-09).

## 4. Session search / history

| Target | ★ / date / license | Pi evidence | Today without PR | PR files | Effort | Policy / precedent |
|---|---|---|---|---|---|---|
| [kenn-io/agentsview](https://github.com/kenn-io/agentsview) | 6575, 11-30, MIT | `internal/parser/pi.go`, `types.go:46` | `PI_DIR` or `PI_CODING_AGENT_DIR` env, `[agents.pi] dirs`, `[[session_sources]]` (docs/configuration.md:361,1341,1760-1779) | `internal/parser/types.go`, new provider next to `pi_provider.go`, `frontend/.../AgentDirSettings.svelte`, docs | M | no CONTRIBUTING; new agents merged: [Tau #1661](https://github.com/kenn-io/agentsview/pull/1661), [crush #1724](https://github.com/kenn-io/agentsview/pull/1724) |
| [vshulcz/deja-vu](https://github.com/vshulcz/deja-vu) | 1707, 11-30, MIT | `internal/sources/pi.go`, `omp.go` | `DEJA_*_ROOT` / upstream relocation vars honored (README:206); exact Pi var UNVERIFIED | `internal/sources/typo.go`, `registry.go`, install specs; follow docs/ARCHITECTURE.md "Add a new harness" | M | no CLA; very active ([#6192](https://github.com/vshulcz/deja-vu/pull/6192)) |
| [jhlee0409/omnilogue](https://github.com/jhlee0409/omnilogue) (ex claude-code-history-viewer) | 2342, 11-30, MIT | `src-tauri/src/providers/pi.rs`, `ompi.rs` | UNVERIFIED | `providers/typo.rs`, `providers/mod.rs`, UI lists | M | no CONTRIBUTING; [#797 Qoder](https://github.com/jhlee0409/omnilogue/pull/797) merged |
| [specstoryai/getspecstory](https://github.com/specstoryai/getspecstory) | 1382, 11-30, Apache-2.0 | `specstory-cli/pkg/providers/piagent/` | `PI_CODING_AGENT_DIR` / `_SESSION_DIR` (`path_utils.go:19-41`) | new `pkg/providers/typo/`, `pkg/spi/factory/registry.go` | L | tests+lint; Pi [#300](https://github.com/specstoryai/getspecstory/pull/300) merged. Outsider acceptance UNVERIFIED |
| [nicosuave/memex](https://github.com/nicosuave/memex) | 333, 11-30, MIT | `src/sources/pi.rs` | reads `PI_CODING_AGENT_DIR` (code search hit in `src/usage/merge.rs`) | `src/sources/` | S/M | UNVERIFIED |
| [angristan/fast-resume](https://github.com/angristan/fast-resume) | 198, 11-29, MIT | `src/adapters/pi.rs` | `PI_CODING_AGENT_DIR` / `_SESSION_DIR` (docs/how-it-works.md:35); resume would call `pi` | `src/adapters/typo.rs`, `mod.rs` | S/M | no CONTRIBUTING |
| [jazzyalex/agent-sessions](https://github.com/jazzyalex/agent-sessions) | 959, 11-25, MIT | `AgentSessions/Services/PiSessionDiscovery.swift` | UNVERIFIED (Pi preferences view exists) | new `Typo*` discovery/indexer/parser + catalog | M/L | README asks to start with the [new-agent-source issue form](https://github.com/jazzyalex/agent-sessions/issues/new?template=new-agent-source.yml); fixture-only contribution OK |
| [neilberkman/ccrider](https://github.com/neilberkman/ccrider) 137★, [tombelieber/claude-view](https://github.com/tombelieber/claude-view) 128★, [yigitkonur/cli-continues](https://github.com/yigitkonur/cli-continues) 1621★ (stale 05-07), [tuo-lei/vibe-replay](https://github.com/tuo-lei/vibe-replay) 39★, [nicknisi/sessions](https://github.com/nicknisi/sessions) 54★, [Dwsy/pi-session-manager](https://github.com/Dwsy/pi-session-manager) 206★ no license | | Pi mentioned (search hits) | UNVERIFIED | | | UNVERIFIED; low priority |

## 5. Skills installers, rules sync, MCP installers

### Already works, no PR wanted
- **[vercel-labs/skills](https://github.com/vercel-labs/skills)** (★41487, 11-30, MIT). `npx skills add ... -a pi` writes `.agents/skills` (`src/agents.ts:590-598`), which typo reads. Maintainers closed [#2764 OMP](https://github.com/vercel-labs/skills/pull/2764): agents should read `.agents/skills`, no repo change needed. Do not submit. If they did accept: `src/agents.ts`, `src/types.ts`, README.
- **[intellectronica/ruler](https://github.com/intellectronica/ruler)** (★3006, 11-22, MIT). `ruler apply --agents pi` writes AGENTS.md (`src/agents/PiAgent.ts`), which typo reads. Optional PR (S/M): `src/agents/TypoAgent.ts`, `agents/index.ts`, `src/constants.ts`, `src/cli/handlers.ts`, `src/core/SkillsProcessor.ts`, tests, README (file set from [#345 Pi](https://github.com/intellectronica/ruler/pull/345)). "Contributions are welcome"; [#820](https://github.com/intellectronica/ruler/pull/820) merged 11-22, [#746 Jcode](https://github.com/intellectronica/ruler/pull/746) open since July.
- **[neon-solutions/add-mcp](https://github.com/neon-solutions/add-mcp)** (★332, 11-17, Apache-2.0). Pi entry `src/agents.ts:1375` writes `.pi/mcp.json` (typo reads it in trusted projects) or `$PI_CODING_AGENT_DIR/mcp.json` globally. Its Pi transform targets pi-mcp-adapter, so field compatibility with typo is UNVERIFIED. PR (S/M): `src/agents.ts`, `src/types.ts`, `package.json`, README, CHANGELOG, tests, `web/content/docs/*` (from [#115](https://github.com/neon-solutions/add-mcp/pull/115)/[#117](https://github.com/neon-solutions/add-mcp/pull/117), both merged). No CONTRIBUTING; some add-agent PRs left open for months (LM Studio #80, #88).

### PR possible with conditions
| Target | ★ / date | Pi evidence | Files | Effort | Policy |
|---|---|---|---|---|---|
| [dyoshikawa/rulesync](https://github.com/dyoshikawa/rulesync) | 1669, 11-30, MIT | `src/constants/pi-paths.ts`, `src/features/*/pi-*.ts` | `src/features/{feature}/typo-*.ts` + processors, `src/types/tool-target-tuples.ts`, tool metadata, docs | L (400-line soft cap, split PRs) | PRs welcome, but new targets are gated by popularity: `.rulesync/skills/rulesync-feature-research/references/new-target-watchlist.md` uses bars like ~3k-10k stars or ~2k weekly downloads. **Wait.** Today `--targets pi` |
| [runkids/skillshare](https://github.com/runkids/skillshare) | 3489, 11-30, MIT | `internal/config/targets.yaml:497` | `targets.yaml`, docs (several languages) | S | issue first; features need `approved` label. Custom targets today: UNVERIFIED |
| [xingkongliang/skills-manager](https://github.com/xingkongliang/skills-manager) (7863), [iflytek/skillhub](https://github.com/iflytek/skillhub) (5508), [qufei1993/skills-hub](https://github.com/qufei1993/skills-hub) (1898), [pivoshenko/kasetto](https://github.com/pivoshenko/kasetto) (220), [Devolutions/UniGetUI](https://github.com/Devolutions/UniGetUI) | active in Nov (UniGetUI UNVERIFIED) | `.pi/agent/skills` code-search hits: `src-tauri/src/core/tool_adapters.rs`, `tool_adapters/mod.rs`, `Agents.cs` | those files | S | UNVERIFIED. All covered today via `~/.agents/skills` |
| [rohitg00/skillkit](https://github.com/rohitg00/skillkit) | 1591, 06-02 | UNVERIFIED | | | stale |
| [supermemoryai/install-mcp](https://github.com/supermemoryai/install-mcp) (196, 04-17), [pathintegral-institute/mcpm.sh](https://github.com/pathintegral-institute/mcpm.sh) (1029, 11-25), [VikashLoomba/copilot-mcp](https://github.com/VikashLoomba/copilot-mcp) (508, 06-15), smithery CLI (848, 05-31) | | Pi support UNVERIFIED (copilot-mcp `src/agents.ts` hit) | `src/client-config.ts` (install-mcp) | S | UNVERIFIED; mostly stale |

### Agent-wiring installers (memory, hooks, code intelligence)
All have large agent lists with Pi; a typo user can usually reuse the Pi path (extensions need Node). Each needs an upstream maintenance commitment, so expect refusal at 0 stars. Policies UNVERIFIED unless noted.
- [rtk-ai/rtk](https://github.com/rtk-ai/rtk) (88324): `hooks/pi/`; CONTRIBUTING says discuss core features first; omp PR [#3736](https://github.com/rtk-ai/rtk/pull/3736) closed. Today: install the Pi extension under `PI_CODING_AGENT_DIR=~/.typo/agent` (UNVERIFIED that rtk honors it).
- [akitaonrails/ai-memory](https://github.com/akitaonrails/ai-memory) (16635): `install-hooks --agent pi`.
- [entireio/cli](https://github.com/entireio/cli) (5372): `cmd/entire/cli/agent/pi/`. **No-PR path:** external plugin binary `entire-agent-typo` on PATH (docs/architecture/external-agent-protocol.md). Upstream: [entireio/external-agents](https://github.com/entireio/external-agents) (55) `agents/entire-agent-typo/` (precedent `entire-agent-omp`), issue and approval first, L.
- [colbymchenry/codegraph](https://github.com/colbymchenry/codegraph) (79259): `src/installer/targets/` + `registry.ts`.
- [Fission-AI/OpenSpec](https://github.com/Fission-AI/OpenSpec) (76078) `src/core/config.ts`; [github/spec-kit](https://github.com/github/spec-kit) (153115); [thedotmack/claude-mem](https://github.com/thedotmack/claude-mem) (120866); [rohitg00/agentmemory](https://github.com/rohitg00/agentmemory) (30695); [Gentleman-Programming/engram](https://github.com/Gentleman-Programming/engram) (8363) `plugin/pi/`; [mksglu/context-mode](https://github.com/mksglu/context-mode) (34628); [backnotprop/plannotator](https://github.com/backnotprop/plannotator) (15854); [Graphify-Labs/graphify](https://github.com/Graphify-Labs/graphify) (155397) `graphify/install.py`; [pbakaus/impeccable](https://github.com/pbakaus/impeccable) (119496) `docs/HARNESSES.md`; [aannoo/hcom](https://github.com/aannoo/hcom) (680) `src/integration_spec.rs`.

## 6. Notification hooks and status lines

- **[PeonPing/peon-ping](https://github.com/PeonPing/peon-ping)** (★5124, 11-06, MIT per API). Adapters; omp adapter is a Pi-style extension (`adapters/omp/peon-ping.ts`). Files: `adapters/typo.sh`, `adapters/typo/peon-ping.ts`, `peon.sh`, `tests/typo.bats`, READMEs, `docs/public/llms.txt` (file set from [#514](https://github.com/PeonPing/peon-ping/pull/514), merged). CONTRIBUTING: IDE adapters welcome. S/M. Risk: Pi adapter RFC [#534](https://github.com/PeonPing/peon-ping/pull/534) closed as likely duplicate of omp. Today: copy the omp extension into `~/.typo/agent/extensions/` and change the type import (UNVERIFIED).
- Others with agent lists (policy and Pi support UNVERIFIED unless in search hits): [777genius/agent-notifications](https://github.com/777genius/agent-notifications) (839), [hellolib/agent-notify](https://github.com/hellolib/agent-notify) (143), [crafter-station/petdex](https://github.com/crafter-station/petdex) (4386, `src/agent_hooks.zig`), [rullerzhou-afk/clawd-on-desk](https://github.com/rullerzhou-afk/clawd-on-desk) (6843, AGPL), [Octane0411/open-vibe-island](https://github.com/Octane0411/open-vibe-island) (2111, GPL), [asafofer/perch](https://github.com/asafofer/perch) (41, `PerchCore/Pi.swift`), [StackOneHQ/stack-nudge](https://github.com/StackOneHQ/stack-nudge) (24).

## 7. Benchmarks

- **[harbor-framework/harbor](https://github.com/harbor-framework/harbor)** (★7593, 11-25, Apache-2.0). Python installed-agent adapters. Pi: `src/harbor/agents/installed/pi.py`, registered in `src/harbor/agents/factory.py:102`. Files: `installed/typo.py`, `factory.py`, the `AgentName` enum (path UNVERIFIED), tests, docs. M (pi.py is ~1170 lines; JSONL parsing largely reusable). Policy: liberal on agents but **at least one user must have asked** (show evidence); human-written PR text; disclose agents. Precedent: Kiro [#4357](https://github.com/harbor-framework/harbor/pull/4357) merged; omp [#2715](https://github.com/harbor-framework/harbor/pull/2715), DeepSeek Harness #2792 closed. Today: custom agent by import path (`factory.py:141`). Blocker: installable release.
- **[benchflow-ai/benchflow](https://github.com/benchflow-ai/benchflow)** (★369, 11-27). ACP-based; `src/benchflow/agents/registry.py:1494` `pi-acp`. typo's native `acp` fits. Files: `agents/registry.py`, credentials/config helpers. M. `register_agent()` allows runtime registration (today). Policy UNVERIFIED.
- [UiPath/coder_eval](https://github.com/UiPath/coder_eval) (162): installs pi in `docker/Dockerfile`; integration point UNVERIFIED.
- Forks and vendored copies of Harbor's `pi.py` are numerous; none are worth a PR.

## 8. Sandbox and agent-runtime SDKs

| Target | ★ / date | Integration and Pi evidence | Files | Effort | Policy | Today |
|---|---|---|---|---|---|---|
| [docker/sbx-kits-contrib](https://github.com/docker/sbx-kits-contrib) | 221, 11-13, Apache-2.0 | kit spec; `pi/spec.yaml` | `typo/{spec.yaml,Dockerfile,README.md,testdata/}` | M | community kits welcome; **use v3 branch/spec**; DCO sign-off AND signed commits; e2e under deny-all | `sbx run --kit .` with a local kit. Needs release or source-built image |
| [coder/registry](https://github.com/coder/registry) | 84, 11-30, Apache-2.0 | Terraform modules; `registry/coder-labs/modules/pi/` ([#1140](https://github.com/coder/registry/pull/1140)) | own namespace `registry/<ns>/modules/typo/` + avatar, tests | M | new contributors use own namespace | pi module has `install_pi=false`, `pi_binary_path` (README:284-301); it writes `~/.pi` config, so partial only (UNVERIFIED) |
| [omnigent-ai/omnigent](https://github.com/omnigent-ai/omnigent) | 11617, 11-30, Apache-2.0 | `harnesses/pi_native`; declarative ACP catalog `omnigent/acp_cli_harnesses.py` | one row there + docs | S | issue first for larger changes; DCO | **Yes:** user-configured `acp:<slug>` agent running `typo acp`. Builtin row likely needs popularity (UNVERIFIED) |
| [mattpocock/sandcastle](https://github.com/mattpocock/sandcastle) | 9342, 11-30, MIT | `src/AgentProvider.ts:980` `pi()` | `AgentProvider.ts`, `InitService.ts`, `docs/guide/agent-providers.md` | M | no CONTRIBUTING; most new-provider PRs closed ([#958](https://github.com/mattpocock/sandcastle/pull/958), #957, #941, #902, #830, #802). Poor odds | Implement exported `AgentProvider` interface in user code (export UNVERIFIED) |
| [rivet-dev/agents](https://github.com/rivet-dev/agents) (`sandbox-agent/`, formerly rivet-dev/sandbox-agent) | 1666, 11-30, Apache-2.0 | `server/packages/agent-management/src/agents.rs` (`AgentId::Pi`, via `pi-acp`) | `agents.rs`, credentials crate, `docs/content/docs/agents/typo.mdx` | M/L | UNVERIFIED | ACP registry URL override exists (`registry_url_from_env`); usability UNVERIFIED. Maintenance status of the subdirectory after the rename UNVERIFIED |
| [OpenRouterLabs/spawn](https://github.com/OpenRouterLabs/spawn) | 252, 11-03, Apache-2.0 | `manifest.json` matrix; Pi in README:369 | `manifest.json`, `packages/cli/src/`, `sh/<cloud>/typo.sh` per cloud, `packer/agents.json` | L | CLAUDE.md contributor guide; outsider acceptance UNVERIFIED | no |
| vercel/ai `packages/harness-acp` | 28295, 11-30 | generic ACP harness; separate `harness-pi` uses the npm SDK | none needed | n/a | | Configure `createACP` with executable `typo acp`; examples use `npm-locked` sources, non-npm source support UNVERIFIED |
| [e2b-dev/E2B](https://github.com/e2b-dev/E2B) (15077), [cloudflare/sandbox-sdk](https://github.com/cloudflare/sandbox-sdk), [superradcompany/microsandbox](https://github.com/superradcompany/microsandbox) (9274), [opensandbox-group/OpenSandbox](https://github.com/opensandbox-group/OpenSandbox) (18032), [boxlite-ai/boxlite](https://github.com/boxlite-ai/boxlite), [TencentCloud/CubeSandbox](https://github.com/TencentCloud/CubeSandbox), [TwillAI/agentbox-sdk](https://github.com/TwillAI/agentbox-sdk) (166, no license), [withastro/flue](https://github.com/withastro/flue) | active | no agent registry verified | examples/templates at most | | UNVERIFIED | users install typo in their own image |

## 9. Provider-side launchers, docs, registries

### [huggingface/huggingface.js](https://github.com/huggingface/huggingface.js) (★2625, 11-30, MIT)
- **Agent harness registry:** `packages/tasks/src/agent-harnesses.ts`, "To add your harness, append an entry"; `pi` entry uses `PI_CODING_AGENT`. Precedents merged: hi ([#2269](https://github.com/huggingface/huggingface.js/pull/2269), a repo with 5★ today), VT Code #2274 (921★), SandBase #2432 (642★); bulk registration [#2674](https://github.com/huggingface/huggingface.js/pull/2674) and Seek #2357 closed. S. **Best non-list target.**
- Typo-side: set `AI_AGENT=typo` (or add a `TYPO_*` marker placed before `pi`, since `PI_CODING_AGENT` matches). The file is for harnesses that use the Hub; confirm typo's Hugging Face provider works first (UNVERIFIED).
- **Local apps:** `packages/tasks/src/local-apps.ts` (Pi snippet at :457). Comment says open to new apps, asks for deeplinks and cross-platform. M. Many such PRs sit open; unlikely now.

### Others
| Target | ★ / date | Pi evidence | Files | Effort | Reality |
|---|---|---|---|---|---|
| [ollama/ollama](https://github.com/ollama/ollama) `ollama launch` | 188638, 11-29, MIT | `cmd/launch/pi.go`, `registry.go:238`, `docs/integrations/pi.mdx` | `cmd/launch/typo.go`, `registry.go`, tests, `docs/integrations/typo.mdx` | M/L | issue first; many small-agent PRs open for months ([goose #16206](https://github.com/ollama/ollama/pull/16206), AtomCode #18165, TealKit #19863); merges are vendor-backed (DeepSeek #17733, Muse #17594). Wait. Today: configure typo's OpenAI-compatible provider via models.json |
| [vercel/vercel](https://github.com/vercel/vercel) `ai-gateway coding-agents setup` | 16698, 11-12, Apache-2.0 | `packages/cli/src/util/ai-gateway/coding-agents/agents/pi.ts`, `omp.ts` | `agents/typo.ts`, `agents/index.ts`; closed-source docs page | M | CONTRIBUTING UNVERIFIED; curated, expect popularity bar. Today: AI Gateway as provider |
| [unslothai/unsloth](https://github.com/unslothai/unsloth) `unsloth start` | 80554, 11-30, Apache-2.0 | `unsloth_cli/commands/start.py:8772` | `start.py`, tests, closed docs | M/L | no CONTRIBUTING.md at root; expect vendor-popularity bar |
| [BerriAI/litellm-docs](https://github.com/BerriAI/litellm-docs) | 58, 11-30, MIT | no Pi tutorial seen in `docs/tutorials/` (litellm core has a Pi harness) | `docs/tutorials/typo_integration.md` (precedent shape `opencode_integration.md`) | S | merge appetite UNVERIFIED |
| [BerriAI/litellm](https://github.com/BerriAI/litellm) agent harness | 64191, 11-30 | `litellm/llms/pi/harness/transformation.py` (`PI_BINARY="pi"`, uses `PI_CODING_AGENT_DIR`) | new `llms/typo/harness/` | L | very unlikely now |
| OpenRouter docs | docs repo [OpenRouterTeam/docs](https://github.com/OpenRouterTeam/docs) 16★ | no Pi page under cookbook/coding-agents in llms.txt | cookbook page | S | external PR acceptance UNVERIFIED. Self-serve alternative: OpenRouter [app attribution](https://openrouter.ai/docs/app-attribution.md) headers (typo-side change) |
| [vllm-project/vllm](https://github.com/vllm-project/vllm) docs | 97914 | only claude_code, codex, langchain, llamaindex | `docs/serving/integrations/typo.md` | S | very unlikely |
| [lmstudio-ai/docs](https://github.com/lmstudio-ai/docs) | 208, 10-20, no license | only claude-code, codex, hermes, openclaw | `4_integrations/` | S | CONTRIBUTING empty; unlikely |
| Gateway "CLI tool" lists: [maximhq/bifrost](https://github.com/maximhq/bifrost) (10127, `cli/README.md`, `bifrost pi`), [cheaper-inference/OmniRoute](https://github.com/cheaper-inference/OmniRoute) (91462), [decolua/9router](https://github.com/decolua/9router) (33031), [yetone/magpie](https://github.com/yetone/magpie), [MiniMax-AI/cli](https://github.com/MiniMax-AI/cli) (2245, `src/agent/configurator.ts`) | active | Pi listed (README/search) | per-tool agent file | M | policies UNVERIFIED; wait for users. bifrost's Pi path writes `~/.pi/agent`, redirectable only if it honors `PI_CODING_AGENT_DIR` (UNVERIFIED) |
| [farion1231/cc-switch](https://github.com/farion1231/cc-switch) | 158221, 11-30, MIT | `src-tauri/src/pi_config`, `omp_config.rs` | new app config module + UI | L | issue first; drive-by (especially AI-generated) PRs may be closed. Wait |

## 10. CI

No third-party CI PR target worth taking. `typo -p` / `--mode json` works in any workflow today. Better: publish own composite action after a release.
- [shaftoe/pi-coding-agent-action](https://github.com/shaftoe/pi-coding-agent-action) (81): built around Pi itself with no binary input seen in the action.yml lines checked (UNVERIFIED in full).
- [cgwalters-forge/agentic-job](https://github.com/cgwalters-forge/agentic-job) (1★): runs agents over ACP; custom command support UNVERIFIED.
- github/gh-aw: see rejected.

## 11. Package managers

Name availability (HTTP checks today): `typo` is **taken** on crates.io (typing tutor), npm (template engine), PyPI, and AUR has `typo-git` (Unix typo clone). `typo-code` returned 404/empty on crates.io, npm, PyPI, Homebrew formula and cask APIs, AUR, repology, nixpkgs by-name, llm-agents.nix, Scoop Main/Extras and the mise registry. winget and aqua were not checked (UNVERIFIED). Installing a binary named `typo` may clash with AUR `typo-git` (its binary name UNVERIFIED).

| Target | ★ | Bar (verified text unless noted) | Files | Ready? |
|---|---|---|---|---|
| Own tap / own Scoop bucket | n/a | none | formula / manifest | after release |
| AUR (`typo-code`, `-bin`, `-git`) | n/a | not a PR; needs maintainer account; rules UNVERIFIED | PKGBUILD | `-git` possible now (builds from source) |
| [numtide/llm-agents.nix](https://github.com/numtide/llm-agents.nix) | 2346, 11-30, MIT | "Contributions are welcome"; no popularity bar in README; `nix fmt` | `packages/typo-code/{package.nix,hashes.json,...}` (Pi: `packages/pi/`); "init" PRs open regularly | S. Could build a commit; better after release. Best third-party package target |
| [NixOS/nixpkgs](https://github.com/NixOS/nixpkgs) | 27009 | maintainer required; `pkgs/README.md` asks to weigh maintenance cost; AI policy in CONTRIBUTING.md:917+ | `pkgs/by-name/ty/typo-code/package.nix`, maintainer-list entry | S/M after release |
| [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) | 11396 | no popularity bar seen; needs stable Windows installer/portable URL; Microsoft CLA (UNVERIFIED) | `manifests/<l>/<Publisher>/<Package>/<ver>/*.yaml` (layout UNVERIFIED) | after release with Windows asset |
| [aquaproj/aqua-registry](https://github.com/aquaproj/aqua-registry) | 434 | no popularity bar in CONTRIBUTING/support policy/manner docs; disclose AI use | `pkgs/<owner>/<repo>/{registry,pkg}.yaml` (UNVERIFIED) | after release |
| [Homebrew/homebrew-core](https://github.com/Homebrew/homebrew-core) | 15700 | >=75 stars or 30 forks/watchers; **self-submission >=225 stars or 90 forks/watchers**; repo older than 30 days; livecheck; AI disclosure | `Formula/t/typo-code.rb` | no |
| [jdx/mise](https://github.com/jdx/mise) | 36672 | "thousands of stars"; forks excluded; **no external PRs**, open a Discussion | `registry/typo-code.toml` (maintainer writes it) | no. Today after release: `mise use github:TheFreeIntelligenceCompany/typo` |
| [ScoopInstaller/Main](https://github.com/ScoopInstaller/Main) | 1893 | >=500 stars and 150 forks (wiki); issue first | `bucket/typo-code.json` | no |
| [ScoopInstaller/Extras](https://github.com/ScoopInstaller/Extras) | 2183 | "apps that don't fit Main"; popularity bar UNVERIFIED; issue first | `bucket/typo-code.json` | after release |
| Homebrew cask | 22329 | same notability policy; CLI belongs in formula | | no |

## 12. Icons

- [lobehub/lobe-icons](https://github.com/lobehub/lobe-icons) (★2750, 11-30, MIT): `src/<Name>/` components plus toc; `Pi` exists. No written bar found (UNVERIFIED); third-party brand PRs often open for weeks. Needs a typo logo. M. Low priority.
- [simple-icons](https://github.com/simple-icons/simple-icons): rejected for now (below).

## 13. Rejected

| Target | Reason |
|---|---|
| vercel-labs/skills | maintainers say read `.agents/skills`; typo already does |
| Dicklesworthstone/coding_agent_session_search, coding_agent_usage_tracker | README: no outside contributions (cross_agent_session_resumer: same author, UNVERIFIED) |
| github/gh-aw (has a Pi engine, `pkg/workflow/data/engines/pi.md`) | non-core PRs disabled; issue plans only; curated engines |
| robinebers/openusage | issue-first with auto-close; "most external PRs get closed"; subscription tools only; no Pi |
| jdx/mise, homebrew-core, Scoop Main (now) | popularity bars above |
| dyoshikawa/rulesync (now) | popularity-gated watchlist |
| simple-icons | needs 1+ year and popularity (e.g. 100k weekly downloads or 5k stars) |
| coder/agentapi | archived |
| daytonaio/daytona | repo archived (last commit 06-25) |
| qualisero/awesome-pi-agent | archived |
| e2b-dev/awesome-ai-agents | Google-form submissions; last commit 08-21 |
| anomalyco/models.dev | model/provider catalog, no agent list |
| sirmalloc/ccstatusline, jarrodwatts/claude-hud | Claude Code status line tools (claude-hud judged from description only) |
| openai/codex-plugin-cc | Codex-specific |
| harbor-framework/terminal-bench | use Harbor instead (deprecation status UNVERIFIED) |
| shaftoe/awesome-pi-coding-agent | auto-generated, no manual entry |

## 14. Typo-side work that unlocks targets (in order)

1. Fix the distribution workflow and cut a release with Linux/macOS/Windows assets and checksums; publish as `typo-code`.
2. Decide identity: `AI_AGENT=typo` while keeping `PI_CODING_AGENT=true` (needed for HF; check detectors' precedence).
3. Make a square logo (tokscale, lobe-icons, trackers, registry modules).
4. Add a README "Use with your tools" section with the no-PR recipes above, after testing each (ccusage store, tokscale extra dirs, agentsview dirs, omnigent `acp:`, skills `-a pi`, add-mcp project config).
5. Keep real sample sessions (sanitized) as fixtures; codeburn and agent-sessions ask for real evidence.
6. Gather at least one outside user request (Harbor requires it).
7. `authMethods` empty: not relevant to any target here except possibly generic ACP hosts (UNVERIFIED).

## 15. Coverage limits

GitHub REST quota was shared and ran out; code search was sampled (first 100 hits per query), so the long tail of agent lists (dotfiles installers, small skill installers, more menu bar apps) is not exhaustive. Multiplexers, orchestrators, editors and GUIs surfaced by the same searches were left to the other categories.

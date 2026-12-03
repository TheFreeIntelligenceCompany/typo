# Orchestrators, multiplexers, session and worktree managers: where typo can plug in

Verified 2026-11-30 against shallow clones, raw files and GitHub GraphQL. Nothing was run: every "works today" is from reading code or docs, so it is UNVERIFIED at runtime. Nothing was posted, starred or forked. Stars and "last" (default-branch commit date) are from GraphQL or the clone.

## 0. Findings that apply to many targets

**typo-side blockers (fix these before opening any PR)**
1. **Version floors.** `typo --version` prints bare `0.1.0` (`src/lib.rs:416-418`). Tools that drive typo as "Pi" gate on Pi versions:
   - t3code marks `<0.84.3` as `broken` (`apps/server/src/provider/model-manifest.json`, recommended `>=1.0.0`).
   - Pane documents "0.76.0 or newer"; wmux has `updateFloor: '0.74.0'` (`src/shared/agentIdentity.ts`); kandev probes `pi --version`.
   - So "point the Pi binary path at typo" is likely to fail or warn in these. Options: a typo-specific provider upstream, or a documented compatibility version switch (a design and honesty decision for typo).
2. **Identity.** Process-name detectors match `pi`, `node` or package paths, never `typo`.
3. **Config dir.** Status-extension installers write to `$PI_CODING_AGENT_DIR` or `~/.pi/agent`. Running them with `PI_CODING_AGENT_DIR=~/.typo/agent` should place them where typo loads extensions. Whether each extension runs under typo is UNVERIFIED.
4. **Distribution.** Package name is `typo-code`, command `typo` (`Cargo.toml`, `docs/distribution.md`). `typo-code` returned 404 on npm, crates.io, PyPI and homebrew core on 2026-11-30, so nothing is published there. Auto-install paths that need npm (emdash `npmDependency`, kandev managed npm runtime, paseo catalog `npx` entries, vibe-kanban ACP registry which reads only `npx`) need an npm `typo-code` package or a "manual install" entry. Install text in any PR should say `typo-code` (brew tap formula, `cargo binstall typo-code` after crates publish) and command `typo`.
5. **Maturity.** 0 stars, no release. See the emdash decline below for how a days-old agent is treated.

**Precedent for a brand-new agent (very recent, same wave: "Pax / Code Puppy", 2026-11-28)**
- emdash #3453 **declined**: five days old, ~1,500 downloads, "nobody has [asked] yet", plus integration quality gaps (status, resume, model list). The member suggested pointing a CLI path at the fork. https://github.com/generalaction/emdash/pull/3453
- Agent of Empires #6215 **closed**: ship it as a plugin in your own repo first. https://github.com/agent-of-empires/agent-of-empires/pull/6215
- Still open: orca #51966, ccmanager #352.

## 1. herdr (start here; no PR needed or possible)
- https://github.com/herdrdev/herdr. 53,679 stars, last 2026-11-19, Apache-2.0, Rust.
- **Detection**: process name to a hard-coded `Agent` enum (`src/detect/mod.rs`: `lookup_agent`, `agent_name_from_known_package_path`, which recognizes `@earendil-works/pi-coding-agent/dist/cli.js`), then per-agent screen manifests `src/detect/manifests/*.toml` (also `distribution/agent-detection/`). `pi.toml` marks "working" on `Working...` or `^[spinner] Working$`. typo's default indicator message is `Working` (`src/working_indicator.rs:67`); live match UNVERIFIED.
- Remote and local overrides (`~/.config/herdr/agent-detection/<agent>.toml`) only patch **known** agents; a new agent needs a binary release.
- **Integrations**: `src/integration/assets/<agent>/`; Pi's is `assets/pi/herdr-agent-state.ts` (socket `pane.report_agent`, `pi.on("agent_start"/"agent_settled")`, `ctx.mode==="tui"`). typo's extension host exposes `mode`, `isIdle`, `agent_settled`.
- **Contribution**: unsolicited PRs are **auto-closed** unless the account is in `.github/APPROVED_CONTRIBUTORS`; no applying; feature requests go to Discussions (`CONTRIBUTING.md`). Closed precedents: #3279 (Goose), #4831, #5863; request https://github.com/herdrdev/herdr/discussions/6099.
- **Official self-integration route** (`docs/next/website/src/content/docs/add-herdr-support.mdx`): "You don't need a pull request to Herdr". When `HERDR_ENV=1`, call `$HERDR_BIN_PATH pane report-agent $HERDR_PANE_ID --source typo --agent typo --state idle|working|blocked --seq N [-- typo --session ID]`, then `pane release-agent` on exit. Resume needs Herdr 0.9.2+. `agents.mdx` lists "Supported by the agent" tools (Crush, Muse Code, Prime Agent, others); asking to be listed would be a Discussion.
- **Today without PR**: (a) `HERDR_AGENT=pi typo` selects the Pi screen manifest (Linux/macOS, documented for wrappers); (b) `PI_CODING_AGENT_DIR=~/.typo/agent herdr integration install pi` installs the state extension into typo. It reports as `pi`, and restore would run `pi`, not typo. Acceptance of those reports for an unrecognized process is UNVERIFIED.
- **Recommendation**: build native reporting into typo (effort **S**, typo repo only). Highest value, no gatekeeper.
- herdr ecosystem clients that may need a `typo` transcript adapter once it reports as `typo`: collie (https://github.com/AltanS/collie, 1,729 stars, MIT, `bridge/journal/pi.ts` + `registry.ts`, no CONTRIBUTING rules matched), ovis (2,272, MIT, issue/yes first for features, `integrations/pi-ask.ts`), herdr-app (3,706, Apache-2.0, "discuss bigger changes in an issue", `defaults/programs.json` mentions pi; exact need UNVERIFIED).
- herdr-derived manifest sets that would also need typo: muxy `crates/muxy-server/src/detection/manifests/pi.toml` (https://github.com/muxy-app/muxy, 2,400, Apache-2.0, issue first), tuios `harness/manifests/pi.toml`, cmux `cmux-tui/bindings/examples/.../pi.toml`.

## 2. Usable TODAY with configuration only (no PR)

| Tool | How | Evidence |
|---|---|---|
| paseo | `~/.paseo/config.json` provider `{"extends":"pi","label":"typo","command":["typo"]}` plus sessionDir for "Pi-compatible forks"; or `{"extends":"acp","command":["typo","acp"]}`; `PI_COMMAND` env | `docs/custom-providers.md`, `.../providers/pi/cli-runtime.ts` |
| t3code | Providers, "Local ACP command": `typo` + `acp`. Pi "Binary path" blocked by version floor | `docs/user/providers-acp.md`, `providers-pi.md` |
| multica | Custom runtime profile, protocol family `pi`, command typo | `server/pkg/agent/agent.go`, `apps/docs/content/docs/daemon-runtimes.mdx` |
| happier | `HAPPIER_PI_PATH=typo`, or Custom ACP backend | `apps/docs/content/docs/agents/custom-acp.mdx` |
| happy | `happy acp -- typo acp` | `packages/happy-cli/README.md` |
| omnigent | `OMNIGENT_PI_PATH`; custom `acp:<slug>` agents | `omnigent/harnesses/pi_native/main.py`, README |
| emdash | Pi provider CLI path / executable override | `agents/integrations/providers.md` |
| orca | per-agent command override (`agentCmdOverrides`) on Pi; "any CLI agent" terminal | `src/shared/agent-launch/startup/tui-agent-launch-command.ts` |
| Paradev (ex superset) | custom terminal agent | `packages/shared/src/agent-custom.ts` |
| Agent of Empires | `[session.custom_agents] typo="typo"`, `agent_detect_as={typo="pi"}`, `agent_acp_cmd={typo="typo acp"}` | `docs/guides/configuration.md` |
| workmux | `agents: {typo: {type: pi, command: typo}}` | `docs/src/content/docs/guide/agents.md` |
| agent-deck | `[tools.typo] command="typo" resume_flag="--session" busy_patterns=["Working"]` (no `compatible_with="pi"`) | `skills/agent-deck/references/config-reference.md` |
| claude-squad | `cs -p typo` or a `profiles` entry | README |
| ccmanager | command preset `typo` (no pi detection strategy, so state is inaccurate) | `docs/command-config.md`, `src/types/index.ts` |
| gastown | `settings/agents.json` preset, no code | `docs/agent-provider-integration.md` |
| cmux | `vault.agents` registration in `cmux.json` (`processName:"typo"`, `piSessionFile`) | `docs/vault.md` |
| parallel-code | custom agents in settings | README |
| ntm | `agents/typo.toml` copied from `examples/agents/pi.toml` | repo file |
| uzi / worktrunk / dmux-like worktree CLIs | `uzi prompt --agents=typo:1`; `wt switch -x typo` | `cmd/prompt/prompt.go`; worktrunk flag UNVERIFIED |
| cezar | `CEZ_PI_BIN=typo` | `packages/cezar/src/core/pi-runner.ts` |
| Pane, orca, cmux, tuios, herdr | run typo as a plain terminal program | READMEs |
| container-use | add as MCP server in typo `mcp.json` | MCP server README |

## 3. PR targets, ranked

Effort: S = a few files, M = adapter/status integration, L = full provider.

### Tier A: open to a small contribution

**workmux** https://github.com/raine/workmux. 3,104 stars, 11-30, MIT. Pane status via hooks/extensions. Pi: `src/agent_setup/pi.rs`, `resources/pi/extensions/workmux-status.ts`. PR files: `src/multiplexer/agent.rs`, `src/multiplexer/util.rs`, `src/agent_setup/{mod,typo}.rs`, `src/agent_identity.rs`, `README.md`, `docs/src/content/docs/guide/agents.md`. S/M. "Open an issue first"; one maintainer, warns PRs may be declined. Merged precedent #314; open #333.

**agtx** https://github.com/fynnfluegge/agtx. 1,754, 11-29, Apache-2.0. tmux + per-agent spec. Pi: `src/agent/spec.rs`. PR files (CONTRIBUTING "Add Agent Support"): `src/agent/spec.rs`, `src/agent/mod.rs`, `src/skills.rs`, `README.md`. S. PRs invited directly; no bar found. No custom-agent config found, so a PR is the only route. Precedent #134 (owner). Best "welcoming" target.

**agent-deck** https://github.com/asheshgoplani/agent-deck. 1,338, 11-30, MIT. tmux patterns + extension. Pi: `internal/session/pi_hooks.go`, `internal/tmux/pi_patterns.go`. PR files (precedent #2095, merged contributor): `internal/session/{builtins,toolregistry,userconfig,instance,env}.go`, new `internal/session/typo.go`, `internal/tmux/{patterns,tmux}.go`, `internal/ui/*`, `internal/harness/table.go`, config reference, README. M/L. External and AI-assisted PRs welcome with model disclosure and evidence; features via Discussion first; over ~3000 lines needs an issue (`CONTRIBUTING.md`, `.github/INTAKE.md`).

**tuios** https://github.com/Gaurav-Gosain/tuios. 6,861, 11-30, MIT. Manifests, hooks, OSC 7501 and OSC 9;4. Pi: `harness/manifests/pi.toml`. PR files (precedent #223, merged contributor): `harness/manifests/typo.toml` (manifest moved since #223), `internal/integration/{targets,hook_plugins}.go`, asset, `docs/AGENT_STATE.md`. S/M. No restrictive rule matched in `docs/CONTRIBUTING.md`. Note pi detection requires a node/bun exe, so typo will not match. typo could instead emit OSC 7501 (typo-side, no PR). User manifests exist (`TUIOS_HARNESS_DIR`).

**hcom** https://github.com/aannoo/hcom. 680, 11-28, MIT. Hooks/plugins for agent messaging. Pi: `src/hooks/pi.rs`, `src/pi_plugin/hcom.ts`. PR files (precedent #68, merged): `src/{tool,integration_spec,launcher}.rs`, `src/hooks/`, `src/shared/tool_detection.rs`, README. M/L. "Issues and pull requests are welcome". Today: `hcom start` inside typo.

**parallel-code** https://github.com/johannesjo/parallel-code. 1,110, 11-30, MIT. PTY + list. No built-in pi found. PR files (precedent #155, merged): `electron/ipc/agents.ts`, `electron/mcp/agent-args.ts`, `src/lib/agent-args.ts`, `README.md`, `docker/Dockerfile`. S/M. PRs welcome; comment on or open an issue for larger work; name the coding agent used.

**CLI Agent Orchestrator (AWS Labs)** https://github.com/awslabs/cli-agent-orchestrator. 1,782, 11-30, Apache-2.0. tmux screen parsing. Pi fork supported: `providers/omp.py`; plain pi not. PR files: `src/cli_agent_orchestrator/providers/{typo.py,manager.py}`, `models/provider.py`, `docs/typo.md`. M. PRs appreciated; issue first for significant work.

**ccmanager** https://github.com/kbwo/ccmanager. 1,281, 10-27, MIT. PTY screen detection per strategy. No pi. PR files (precedent #323, merged; #352 open): `src/services/stateDetector/{typo.ts,index.ts}`, `src/types/index.ts`, `src/components/ConfigureCommand.tsx`, `src/utils/presetPrompt.ts`, config schema, README. S. No CONTRIBUTING file.

**Agent Orchestrator** https://github.com/OrchestratorInc/agent-orchestrator. 15,327, 11-30, Apache-2.0. Go adapters. Pi: `backend/internal/adapters/agent/pi/`. PR (precedent #8199, merged, 53 files): `backend/internal/adapters/agent/typo/`, `registry/registry.go`, `domain/harness.go`, SQLite migration, DTO/openapi, frontend avatar and docs. L. Feature work needs core-team approval on an issue first.

**Toad** https://github.com/batrachianai/toad. 3,520, last 05-26 (stale), AGPL-3.0. Pure ACP; no pi entry. PR: one file `src/toad/data/agents/<domain>.toml` plus README (precedent #248 merged; #310 open since 09-14). S. Discussion first, link it. Custom local agents were rejected (#241 closed), so a PR is needed. Low merge odds given staleness.

### Tier B: possible, with gates (issue first, bar, or maintainer taste)

| Target (stars, last, license) | Pi evidence | PR files | Effort | Gate | Precedent |
|---|---|---|---|---|---|
| orca stablyai/orca (147,128, 11-30, MIT) | `src/shared/agent-launch/catalog/tui-agent-config.ts`, `pi-agent-kind.ts` | `catalog/{tui-agent,tui-agent-config,tui-agent-display-names,tui-agent-selection,tui-agent-favicon-domains}.ts`, `agent-status/...`, renderer agent catalog, icons, docs | M | outside PRs **ignored** without a linked issue; screenshots (`.github/CONTRIBUTING.md`, PR template) | #51966 open |
| emdash generalaction/emdash (6,323, 11-30, Apache-2.0; now "Emdash Classic") | `packages/plugins/src/agents/impl/pi/` | `impl/typo/{index,icon}.ts`, `registry.ts`, `agents/integrations/providers.md` | S/M | no written bar, but declined a 5-day-old agent | #3443 merged (member), #3453 declined |
| Paradev ParadevAI/Paradev, was superset-sh/superset (17,002, 11-30, MIT) | `packages/shared/src/builtin-terminal-agents.ts`; ships own Pi fork `pdev` | that file, `agent-models.ts`, icon picker, `settings-search.ts`, docs, README; hooks in `packages/agent-setup/` | S/M | issue first for features; **CLA** | #9443 open since 11-07 |
| paseo getpaseo/paseo (26,421, 11-30, custom licence with third-party portions; SPDX NOASSERTION) | `providers/pi/` | catalog entry `packages/app/src/data/acp-provider-catalog.ts`, `packages/protocol/src/provider-icon-names.ts`, `public-docs/supported-providers/index*.md` | S | **PRs closed by default**; features via Discussions; prefers plugins (a typo plugin needs no PR) | #10837 closed (outside catalog add) |
| Agent of Empires (5,202, 11-30, MIT) | `src/tmux/detect/manifests/pi.toml`, `src/session/capture/pi.rs` | `src/agents.rs`, `src/session/instance/*`, `src/acp/agent_registry.rs`, manifest, docs | M | agree design first; maintainers prefer **plugin** route (`docs/plugin-api.md`) | #6215 closed |
| multica (58,503, 11-30, custom licence) | `server/pkg/agent/pi.go` | `server/pkg/agent/{typo,agent,launch,models,version}.go`, migration pair, daemon probe, UI logo/display | L | contribution licence terms; screenshots; config route already works | #11769 open |
| gastown (18,956, 11-12, MIT) | `internal/config/agents.go`, `internal/hooks/templates/pi/` | `agents.go`, hooks templates/installer, `tmux.go`, docs | M | external PRs accepted; docs steer vendors to JSON preset | #4810 open since 09-04 |
| Maestro RunMaestro/Maestro (3,641, 11-30, AGPL-3.0) | `src/main/parsers/pi-output-parser.ts`; README lists only Oh My Pi | `src/main/agents/{definitions,capabilities,detector}.ts`, `parsers/`, `storage/` | L | demand-based additions | #1190 merged |
| cmux manaflow-ai/cmux (29,028, 11-30, NOASSERTION) | `cmux-tui/crates/cmux-tui/assets/agent-hooks/pi.ts`, `vault/internal/agentdirs/pi.go` | agent-hooks asset, detection manifest, `Sources/*VaultAgent*`; exact set UNVERIFIED | M | **CLA** | none found |
| warp warpdotdev/warp (66,187, 11-30, AGPL-3.0) | `app/src/ai/agent_sdk/driver/harness/pi.rs` | `specs/GH<n>/{PRODUCT,TECH}.md`, `app/src/terminal/cli_agent.rs`, session listener, icons | M | issue, `ready-to-spec` label, spec PR; CLA bot | #16689, #16948 open |
| happier (2,330, 11-30, MIT) | `apps/cli/src/backends/pi/` | new backend or catalog ACP agent | M | discuss first; PR to `dev` | #507 merged (catalog ACP agent) |
| omnigent (11,617, 11-30, Apache-2.0) | `omnigent/harnesses/pi_native/` | `omnigent/harnesses/<name>/` | L | issue first for larger work | none found |
| kandev kdlbs/kandev (1,205, 11-30, AGPL-3.0) | `apps/backend/internal/agent/agents/pi_acp.go` | `agents/typo_acp.go`, logos, registry (UNVERIFIED); custom ACP/TUI agents exist (`custom_acp.go`, `tui_agent.go`) | M | direction discussed and linked issue before PR | none found |
| hapi tiann/hapi (5,477, 11-30, AGPL-3.0) | `cli/src/pi/` | new command/runner | L | issue first for significant features | none found |
| wmux openwong2kim/wmux (467, 11-30, MIT) | `src/shared/agentIdentity.ts` | that file, `AgentDetector.ts`, `integrations/` | M | no rule matched | #1659 merged (contributor) |
| Pane greenfield-inc/Pane (702, 11-28, NOASSERTION) | `main/src/services/agentStatus/manifests.ts` | agent template + manifest (precedent changed 24-81 files) | M/L | issue first for significant changes | #1289 merged "Add Pi" |
| jean coollabsio/jean (1,444, 11-30, Apache-2.0) | `jean-core/src/pi_cli/`, `chat/pi.rs` | `pi_cli/config.rs` (binary override) or new backend | M | no external rule found; `pi` is resolved by name only | #668 (Hermes backend) closed |
| muxy (2,400) / collie (1,729) / sidecar (1,098, MIT, last 10-08) | pi manifest or adapter (`sidecar/internal/adapter/pi/`) | add typo manifest/adapter | S/M | muxy issue first; sidecar none found | none found |
| agentsview kenn-io/agentsview (6,575, 11-30, MIT) | `internal/parser/pi_provider.go` | provider for `~/.typo/agent/sessions` (or a configurable dir, UNVERIFIED) | S | no CONTRIBUTING | #1814 merged (new agent parser) |
| cline/kanban (1,395, 11-06, Apache-2.0) | none found | agent adapter | M | no feature PRs; **issue first** for a new CLI agent | none found |
| supacode (2,400), ralph-tui (2,475, MIT; `src/plugins/agents/builtin/pi.ts`), ralph-orchestrator (3,216, MIT; `crates/ralph-adapters/src/pi_family.rs`), mission-style swarms openrig (9,017, Apache-2.0; `adapters/pi-community-runtime-adapter.ts`) | as listed | new plugin/adapter | M | supacode: issue + `ready` label; openrig: maintainer yes first for integrations | ralph #156 merged "pi backend" |
| worktrunk max-sixty/worktrunk (12,852, 11-30, Apache-2.0) | `src/commands/config/pi.rs`, `dev/pi-extension.ts` | `src/commands/config/typo.rs` or a doc line | S | no CONTRIBUTING found; try installer with `PI_CODING_AGENT_DIR` first | none found |
| tmux-agent-sidebar hiroppy (584, MIT) | none merged | adapter + hooks | M | several Pi PRs unmerged (#152, #176 closed; #161 open) | low odds |
| Codeman Ark0N (856, MIT; `src/utils/pi-cli-resolver.ts`, version regex) / sculptor imbue-ai (288, MIT; `agents/pi_agent/`) | yes | resolver / agent wrapper | M | Codeman: design nod first; sculptor **auto-closes uncleared PRs** | none |

## 4. Rejected

| Target | Reason |
|---|---|
| herdr (PR) | auto-closes unapproved PRs; use the self-report API |
| t3code pingdotgg/t3code (84,926) | CONTRIBUTING: "New providers" are auto-closed; use Local ACP command |
| gavraz/recon | "does not accept Pull Requests" |
| ntm Dicklesworthstone (471) | author accepts no outside contributions (user-side TOML works) |
| vibe-kanban (28,863) | README announces sunsetting; no pi executor |
| Crystal stravu (3,128) | deprecated Feb 2026 for Nimbalyst |
| Nimbalyst (2,132, MIT) | no pi provider; adding one is L, DCO sign-off, issue first |
| uzi (582) | last commit 2025-06-04; works without PR |
| container-use (4,111) | last 08-12; per-agent MCP configurators only, MCP config suffices |
| dmux (1,825, last 08-16) | pi in `src/utils/agentLaunch.ts`, but stalled; new-agent PRs #113, #96 closed, #97 open |
| claude-squad (8,891, AGPL, CLA) | no per-agent registry to add to; config suffices |
| happy (24,913) | generic `happy acp` suffices; new native-backend PRs (#1741, #1743) sit open |
| overstory, gsd-2, 1code, git-worktree-runner | archived |
| coder/xum (ex coder/mux, 2,083, AGPL) | multiplexes its own agent loop; integration point UNVERIFIED, none found for external CLIs |
| wtp, git-wt, lazyworktree | generic worktree tools, nothing agent-specific to add (lazyworktree reads agent sessions, `internal/app/services/agent_sessions.go`; need UNVERIFIED) |

## 5. Not examined in depth (UNVERIFIED; possible follow-ups)
paperclip (118k; adapters under `packages/paperclip-runner/src/drivers/acpx/pi-*`, issue template for new adapters, uncoordinated feature PRs may be closed), desplega agent-swarm, openchamber, Paradev-like ADEs (atlas, agent-teams-ai, mission-control, vibetunnel, claudecodeui, agor, helmor, nodeterm, amux, agent-view, Codync, mulmoterminal, agentbox, facadecode, lanes), compozy, termio, roamgate, dev-3.0, kander, rune, genie, zeroshot, routa, yao, sheprd (clone failed), supacode internals, opensessions (stale since 06-07), nexting, ruflo. GitHub search surfaced many more small repos below ~250 stars that were not reviewed.

## 6. Suggested order
1. In typo: herdr self-reporting (S); decide the `--version` compatibility story; publish a release and `typo-code` packages.
2. Write user docs with the section 2 configs (no gatekeepers), after testing each.
3. After a release exists: agtx, workmux (issue), ccmanager, parallel-code, tuios, then agent-deck and CAO.
4. Only after visible users: emdash, orca, Paradev, paseo catalog, Agent of Empires (as a plugin).

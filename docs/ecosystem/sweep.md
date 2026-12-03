# Systematic sweep

Machine-generated on 2026-11-30 to catch what the hand-written reports missed.
**No entry here has been reviewed by a person.** Treat it as a list of leads.

## Method

1. Ran 27 GitHub searches (below). They returned 10,706 non-fork repositories.
2. Kept those with 50 or more stars, not archived, pushed since 2026-09-01, and not
   already named in the other reports: 3,945. Added 51 that the reports had named
   without inspecting.
3. Listed every file path in each and looked for files named after Pi, Codex,
   OpenCode, Claude or Gemini.
4. For likely targets, searched `CONTRIBUTING.md` for restrictive wording.

## Limits

- GitHub returns at most 1,000 results per query, and several queries matched far
  more. A project can be missing.
- Projects under 50 stars, quiet since September, or hosted elsewhere are excluded.
- Matching is by file name. It can flag unrelated files, and it misses projects
  that register agents inside one general-purpose file.
- "Contribution wording" is a keyword match, not a reading of the policy.
  "closes-outside-PRs" and "CLA" mean read the guide before doing any work.

## A. Pi has its own adapter file (330)

The strongest leads: the listed file is the one a Typo change would mirror.

| Repository | Stars | File to look at | Contribution wording |
|---|---:|---|---|
| [open-webui/open-webui](https://github.com/open-webui/open-webui) | 159,904 | `backend/open_webui/utils/agents/pi.py` | no guide found |
| [lobehub/lobehub](https://github.com/lobehub/lobehub) | 86,294 | `packages/heterogeneous-agents/src/adapters/pi/adapter.ts` | none matched |
| [Alishahryar1/free-claude-code](https://github.com/Alishahryar1/free-claude-code) | 74,856 | `src/free_claude_code/cli/launchers/pi.py` | none matched |
| [openinterpreter/openinterpreter](https://github.com/openinterpreter/openinterpreter) | 69,011 | `codex-rs/core/src/harness/pi.rs` | no guide found |
| [CherryHQ/cherry-studio](https://github.com/CherryHQ/cherry-studio) | 54,003 | `src/main/ai/runtime/pi/piSdk.ts` | none matched |
| [omacom/omarchy](https://github.com/omacom/omarchy) | 47,847 | `default/agents/pi/lib/web-search.ts` | no guide found |
| [wshobson/agents](https://github.com/wshobson/agents) | 43,088 | `tools/adapters/pi.py` | issue-first |
| [musistudio/claude-code-router](https://github.com/musistudio/claude-code-router) | 38,426 | `packages/core/src/agents/pi/profile-config.ts` | no guide found |
| [simstudioai/sim](https://github.com/simstudioai/sim) | 30,245 | `apps/sim/executor/handlers/pi/handler.ts` | CLA |
| [milind-soni/OpenMausBot](https://github.com/milind-soni/OpenMausBot) | 29,364 | `server/drivers/pi.ts` | CLA, issue-first |
| [nocobase/nocobase](https://github.com/nocobase/nocobase) | 25,069 | `packages/app/agent-runner/src/agent/adapters/pi.ts` | no guide found |
| [screenpipe/screenpipe](https://github.com/screenpipe/screenpipe) | 22,610 | `crates/screenpipe-core/src/agents/pi.rs` | AI-rules |
| [kortix-ai/CompanyOS](https://github.com/kortix-ai/CompanyOS) | 20,832 | `packages/voice/src/agents/pi.ts` | none matched |
| [experientiallabs/experiential](https://github.com/experientiallabs/experiential) | 20,124 | `exp/runtime/agents/pi.py` | no guide found |
| [mindfold-ai/Trellis](https://github.com/mindfold-ai/Trellis) | 15,203 | `packages/core/src/mem/adapters/pi.ts` | issue-first |
| [tonhowtf/omniget](https://github.com/tonhowtf/omniget) | 14,798 | `src-tauri/omniget-core/src/core/sessions/parsers/pi.rs` | CLA, AI-rules |
| [BasedHardware/omi](https://github.com/BasedHardware/omi) | 14,062 | `desktop/macos/agent/src/adapters/pi-mono.ts` | none matched |
| [nightly-labs/openbot](https://github.com/nightly-labs/openbot) | 12,983 | `src/backend/pi-rpc.ts` | CLA |
| [GoogleChrome/modern-web-guidance-src](https://github.com/GoogleChrome/modern-web-guidance-src) | 12,035 | `src/harness/agents/pi-agent.ts` | closes-outside-PRs, CLA, issue-first, AI-rules |
| [EKKOLearnAI/ekko-studio](https://github.com/EKKOLearnAI/ekko-studio) | 11,843 | `packages/server/src/modules/coding-agents/services/pi/models.ts` | no guide found |
| [holaboss-ai/holaOS](https://github.com/holaboss-ai/holaOS) | 11,327 | `runtime/harnesses/src/pi.ts` | no guide found |
| [FailproofAI/failproofai](https://github.com/FailproofAI/failproofai) | 10,479 | `src/audit/cli-adapters/pi.ts` | none matched |
| [Gentleman-Programming/gentle-ai](https://github.com/Gentleman-Programming/gentle-ai) | 9,682 | `internal/agents/pi/adapter.go` | issue-first, AI-rules |
| [kunchenguid/no-mistakes](https://github.com/kunchenguid/no-mistakes) | 9,314 | `internal/agent/pi.go` | none matched |
| [mvschwarz/openrig](https://github.com/mvschwarz/openrig) | 9,019 | `packages/daemon/src/adapters/pi-runner.ts` | issue-first |
| [Orkas-AI/Orkas](https://github.com/Orkas-AI/Orkas) | 8,123 | `src/core-agent/src/providers/pi-provider.ts` | no guide found |
| [Human-Agent-Society/reef](https://github.com/Human-Agent-Society/reef) | 7,570 | `reef/harness/adapters/pi/render.py` | issue-first, AI-rules |
| [KunAgent/Kun](https://github.com/KunAgent/Kun) | 6,384 | `kun/src/runtime/pi/pi-agent.ts` | CLA |
| [Marker-Inc-Korea/AutoRAG](https://github.com/Marker-Inc-Korea/AutoRAG) | 6,185 | `src/agent/pi-session.ts` | CLA |
| [SaladDay/cc-switch-cli](https://github.com/SaladDay/cc-switch-cli) | 5,623 | `src-tauri/src/services/provider/pi.rs` | no guide found |
| [aipoch/open-science](https://github.com/aipoch/open-science) | 5,601 | `src/main/agent-framework/pi.ts` | AI-rules |
| [eugeniughelbur/obsidian-second-brain](https://github.com/eugeniughelbur/obsidian-second-brain) | 5,515 | `adapters/pi/adapter.sh` | issue-first, AI-rules |
| [pollinations/pollinations](https://github.com/pollinations/pollinations) | 5,345 | `packages/polli-cli/src/harnesses/pi.ts` | none matched |
| [kirodotdev/KiroCrew](https://github.com/kirodotdev/KiroCrew) | 5,154 | `src/kiro_crew/acp/harness/pi.py` | issue-first, AI-rules |
| [liustack/modlens](https://github.com/liustack/modlens) | 5,120 | `src/recoverPaste/adapters/pi.ts` | closes-outside-PRs |
| [langwatch/langwatch](https://github.com/langwatch/langwatch) | 5,061 | `services/langyagent/adapters/pi/agent.go` | issue-first |
| [sandbox-quantum/switch](https://github.com/sandbox-quantum/switch) | 4,953 | `console/packages/agent-providers/src/pi/fake-pi.ts` | CLA |
| [Agenta-AI/agenta](https://github.com/Agenta-AI/agenta) | 4,952 | `services/runner/src/engines/inprocess/pi/rpc-event.ts` | CLA |
| [PrimeIntellect-ai/verifiers](https://github.com/PrimeIntellect-ai/verifiers) | 4,817 | `verifiers/v1/harnesses/pi/gate.mjs` | no guide found |
| [Folkbench/folkbench](https://github.com/Folkbench/folkbench) | 4,736 | `apps/switch/src-tauri/src/adapters/pi.rs` | no guide found |
| [openBitFun/OpenBitFun](https://github.com/openBitFun/OpenBitFun) | 4,664 | `src/crates/adapters/pi-adapter/Cargo.toml` | AI-rules |
| [zhukunpenglinyutong/desktop-cc-gui](https://github.com/zhukunpenglinyutong/desktop-cc-gui) | 4,634 | `src-tauri/src/usage_stats/parsers/pi.rs` | issue-first, AI-rules |
| [openagents-org/openagents](https://github.com/openagents-org/openagents) | 4,480 | `packages/agent-connector/src/adapters/pi.js` | none matched |
| [archestra-ai/archestra](https://github.com/archestra-ai/archestra) | 4,465 | `platform/backend/src/services/agent-connection-setup/agents/pi.ts` | no guide found |
| [hardbeat920/monocode](https://github.com/hardbeat920/monocode) | 4,232 | `crates/monocode-core/src/provider/pi.rs` | closes-outside-PRs, issue-first |
| [AgenticResourceRegistry/AgenticResourceRegistry](https://github.com/AgenticResourceRegistry/AgenticResourceRegistry) | 4,163 | `observal_cli/harness/pi.py` | closes-outside-PRs, CLA, issue-first, AI-rules |
| [lennney/stop-that-shit](https://github.com/lennney/stop-that-shit) | 4,143 | `src/adapters/pi-hooks.cjs` | none matched |
| [zts212653/clowder-ai](https://github.com/zts212653/clowder-ai) | 4,092 | `packages/api/src/domains/cats/services/agents/providers/pi/pi-acp-bridge.ts` | CLA, AI-rules |
| [Javis603/token-monitor](https://github.com/Javis603/token-monitor) | 4,026 | `src/shared/providers/pi/paths.js` | issue-first |
| [yvgude/lean-ctx](https://github.com/yvgude/lean-ctx) | 3,968 | `rust/crates/lean-ctx-hooks/src/hooks/agents/pi.rs` | CLA |
| [Kuddev/pebrel](https://github.com/Kuddev/pebrel) | 3,963 | `pebrel_app/src/agent_detection/pi.toml` | none matched |
| [anywhere-labs/Agents-Anywhere](https://github.com/anywhere-labs/Agents-Anywhere) | 3,876 | `connector/connector/runtimes/acp/profiles/pi/adapter.py` | no guide found |
| [zeronsh/zeron](https://github.com/zeronsh/zeron) | 3,795 | `crates/harness/src/pi/ui.rs` | no guide found |
| [Asymptote-Labs/agent-beacon](https://github.com/Asymptote-Labs/agent-beacon) | 3,638 | `cli/beacon/internal/endpoint/harness/pi.go` | AI-rules |
| [QwenAudio/qwen-audio-agent](https://github.com/QwenAudio/qwen-audio-agent) | 3,311 | `scripts/runtime/pi-acp.mjs` | none matched |
| [git-ai-project/git-ai](https://github.com/git-ai-project/git-ai) | 3,023 | `src/mdm/agents/pi.rs` | none matched |
| [moltis-org/moltis](https://github.com/moltis-org/moltis) | 2,991 | `crates/external-agents/src/runtimes/pi_agent.rs` | issue-first |
| [teaql/teaql-agent-kit](https://github.com/teaql/teaql-agent-kit) | 2,823 | `packages/agent-context-kit/src/adapters/pi.ts` | none matched |
| [wxyhgk/retain-pdf](https://github.com/wxyhgk/retain-pdf) | 2,766 | `backend/pi-agent/extension/book.ts` | none matched |
| [Agent-Field/agentfield](https://github.com/Agent-Field/agentfield) | 2,675 | `sdk/go/harness/pi.go` | CLA, AI-rules |
| [zzet/gortex](https://github.com/zzet/gortex) | 2,662 | `internal/agents/pi/legacy.go` | issue-first |
| [cortexkit/magic-context](https://github.com/cortexkit/magic-context) | 2,573 | `packages/cli/src/adapters/pi.ts` | issue-first |
| [leepokai/Codync](https://github.com/leepokai/Codync) | 2,566 | `host/crates/agent/src/pi.rs` | no guide found |
| [ashhart/TensorFold](https://github.com/ashhart/TensorFold) | 2,550 | `app/electron/agent/pi-cli.ts` | issue-first |
| [yyjeqhc/webcodex](https://github.com/yyjeqhc/webcodex) | 2,543 | `plugins/agent-environment/src/pi.mjs` | issue-first |
| [org2AI/ORG2](https://github.com/org2AI/ORG2) | 2,489 | `src/api/tauri/externalHistory/sources/pi/index.ts` | CLA, issue-first |
| [QoderAI/better-harness](https://github.com/QoderAI/better-harness) | 2,486 | `scripts/agent-customize/providers/pi.mjs` | issue-first |
| [MemTensor/memmy-agent](https://github.com/MemTensor/memmy-agent) | 2,373 | `Memory/src/agent-source/adapters/pi/index.ts` | no guide found |
| [Emanuele-web04/synara](https://github.com/Emanuele-web04/synara) | 2,352 | `apps/server/src/provider/Layers/PiAdapter.ts` | closes-outside-PRs, issue-first |
| [happier-dev/happier](https://github.com/happier-dev/happier) | 2,331 | `apps/cli/src/backends/pi/index.ts` | AI-rules |
| [HKUDS/TokenWise](https://github.com/HKUDS/TokenWise) | 2,296 | `adapters/pi/src/bash.ts` | no guide found |
| [the-open-engine/zeroshot](https://github.com/the-open-engine/zeroshot) | 2,256 | `zeroshot/src/harnesses/adapters/core/pi/mod.rs` | none matched |
| [deepcoldy/botmux](https://github.com/deepcoldy/botmux) | 2,239 | `src/adapters/cli/pi.ts` | none matched |
| [rynfar/meridian](https://github.com/rynfar/meridian) | 2,224 | `src/proxy/adapters/pi.ts` | no guide found |
| [davidondrej/cloudroom](https://github.com/davidondrej/cloudroom) | 2,059 | `core/src/runtime/pi.rs` | issue-first |
| [Tencent-Hunyuan/Hy-Memory](https://github.com/Tencent-Hunyuan/Hy-Memory) | 1,951 | `memhub/apps/core/src/one_memory/imports/sources/pi.py` | none matched |
| [oceanbase/powercontext](https://github.com/oceanbase/powercontext) | 1,951 | `integrations/pi/plugins/powercontext/src/flush.ts` | none matched |
| [a5c-ai/babysitter](https://github.com/a5c-ai/babysitter) | 1,946 | `packages/adapters/codecs/src/pi-adapter.ts` | none matched |
| [JimLiu/baocut](https://github.com/JimLiu/baocut) | 1,843 | `packages/agent-drivers/src/pi/pi-items.ts` | no guide found |
| [kenn-io/roborev](https://github.com/kenn-io/roborev) | 1,833 | `internal/agent/pi.go` | no guide found |
| [puppyone-ai/puppyone](https://github.com/puppyone-ai/puppyone) | 1,751 | `puppy-one-rust/src/agent/runtimes/pi/mod.rs` | CLA |
| [codeaholicguy/ai-devkit](https://github.com/codeaholicguy/ai-devkit) | 1,675 | `packages/agent-manager/src/capacity/sources/pi.ts` | none matched |
| [DeadWaveWave/opencove](https://github.com/DeadWaveWave/opencove) | 1,656 | `src/contexts/agent/infrastructure/providers/pi/PiAgentStatusExtension.ts` | CLA |
| [egoist/waku](https://github.com/egoist/waku) | 1,625 | `crates/waku-core/src/driver/pi.rs` | closes-outside-PRs, AI-rules |
| [iAmCorey/Wake](https://github.com/iAmCorey/Wake) | 1,600 | `crates/wake-core/src/adapters/pi.rs` | no guide found |
| [alookai/alook](https://github.com/alookai/alook) | 1,548 | `src/daemon/agent-driver/src/adapters/pi/index.ts` | none matched |
| [aicodeking/pandacode](https://github.com/aicodeking/pandacode) | 1,541 | `src-tauri/src/providers/pi.rs` | issue-first |
| [kunchenguid/backpass](https://github.com/kunchenguid/backpass) | 1,538 | `src/discovery/adapters/pi.js` | none matched |
| [egoist/kero](https://github.com/egoist/kero) | 1,501 | `internal/cli/agents/pi.ts` | no guide found |
| [Team-Commonly/commonly](https://github.com/Team-Commonly/commonly) | 1,420 | `cli/src/lib/adapters/pi.js` | none matched |
| [Runfusion/Fusion](https://github.com/Runfusion/Fusion) | 1,354 | `packages/engine/src/cli-agent/adapters/pi.ts` | no guide found |
| [BackplaneWorks/Backplane](https://github.com/BackplaneWorks/Backplane) | 1,303 | `native/host/src/agents/providers/pi.rs` | no guide found |
| [Parcha-ai/agentrun](https://github.com/Parcha-ai/agentrun) | 1,283 | `packages/serve/src/runner/adapters/pi.ts` | none matched |
| [zqiren/Orbital](https://github.com/zqiren/Orbital) | 1,198 | `agent_os/onboarding/sources/pi.py` | none matched |
| [ctxrs/ctx](https://github.com/ctxrs/ctx) | 1,196 | `crates/ctx-history-providers-jsonl-shared/src/provider/providers/pi.rs` | no guide found |
| [sous-labs/songe](https://github.com/sous-labs/songe) | 1,190 | `src/songe/agents/pi.py` | none matched |
| [open-mercato/cezar](https://github.com/open-mercato/cezar) | 1,186 | `packages/cezar/src/agent-config/model-settings/pi.ts` | no guide found |
| [Human-Agent-Society/CORAL](https://github.com/Human-Agent-Society/CORAL) | 1,158 | `coral/agent/builtin/pi_agent.py` | issue-first |
| [desplega-ai/agent-swarm](https://github.com/desplega-ai/agent-swarm) | 1,145 | `src/providers/pi-mono-adapter.ts` | none matched |
| [hashgraph-online/hol-guard](https://github.com/hashgraph-online/hol-guard) | 1,135 | `rust/crates/guard-runtime/src/adapters/harness_adapter/pi.rs` | none matched |
| [jonwiggins/optio](https://github.com/jonwiggins/optio) | 1,128 | `packages/agent-adapters/src/pi.ts` | none matched |
| [marcus/sidecar](https://github.com/marcus/sidecar) | 1,097 | `internal/adapter/pi/doc.go` | no guide found |
| [sodiumsun/agenttrail](https://github.com/sodiumsun/agenttrail) | 1,082 | `integrations/pi/index.js` | none matched |
| [jazzenchen/agent-hud-open](https://github.com/jazzenchen/agent-hud-open) | 1,045 | `src/crates/agents/src/pi/mod.rs` | none matched |
| [RizRiyz/luvus](https://github.com/RizRiyz/luvus) | 1,022 | `src/agent/pi/mod.rs` | issue-first |
| [tommy0103/obelisk](https://github.com/tommy0103/obelisk) | 973 | `packages/core/src/providers/pi.ts` | issue-first |
| [im4codes/imcodes](https://github.com/im4codes/imcodes) | 965 | `src/agent/providers/pi.ts` | none matched |
| [NB-Corp/gpt-with-taste](https://github.com/NB-Corp/gpt-with-taste) | 961 | `adapters/pi/test.mjs` | no guide found |
| [AVIDS2/memorix](https://github.com/AVIDS2/memorix) | 958 | `src/workspace/mcp-adapters/pi.ts` | no guide found |
| [ZingerLittleBee/Heeler](https://github.com/ZingerLittleBee/Heeler) | 958 | `Sources/Heeler/Chat/Pi/PiFileChanges.swift` | AI-rules |
| [HernanJiang/CraftStation](https://github.com/HernanJiang/CraftStation) | 932 | `src/supervisor/agents/pi/argv.ts` | none matched |
| [runloom/pier](https://github.com/runloom/pier) | 928 | `src/shared/agent-surfaces/pi.ts` | none matched |
| [cashew-labs/libretto](https://github.com/cashew-labs/libretto) | 913 | `packages/browser-tools/src/adapters/pi/index.ts` | no guide found |
| [bastani-inc/atomic](https://github.com/bastani-inc/atomic) | 886 | `packages/coding-agent/src/cli/experimental/commands/pi.ts` | none matched |
| [thruwire/foreman](https://github.com/thruwire/foreman) | 842 | `integrations/pi/src/pi.ts` | issue-first |
| [nuphos/nuphos](https://github.com/nuphos/nuphos) | 840 | `apps/runtime/image/pi-session.mjs` | issue-first, AI-rules |
| [chipfighter/context-attachment-manager](https://github.com/chipfighter/context-attachment-manager) | 838 | `plugin/src/adapters/pi/platform.ts` | none matched |
| [ai-timon/timon](https://github.com/ai-timon/timon) | 835 | `orchestrator/official-providers/provider-pi/lib/pi.js` | CLA, issue-first |
| [botiverse/oar](https://github.com/botiverse/oar) | 818 | `sea-trial/harness/pi-rpc.ts` | no guide found |
| [huggingface/Repo2RLEnv](https://github.com/huggingface/Repo2RLEnv) | 815 | `src/repo2rlenv/tasksmith/author/runtimes/pi.mjs` | closes-outside-PRs, issue-first, AI-rules |
| [umputun/agterm](https://github.com/umputun/agterm) | 781 | `agterm/Resources/agent-status/pi/agterm-status.ts` | closes-outside-PRs, AI-rules |
| [aovestdipaperino/tokensave](https://github.com/aovestdipaperino/tokensave) | 736 | `src/agents/integrations/pi.rs` | AI-rules |
| [DuskBotAI/duskbot](https://github.com/DuskBotAI/duskbot) | 707 | `server/drivers/pi.ts` | issue-first |
| [agentic-os-org/ANOLISA](https://github.com/agentic-os-org/ANOLISA) | 700 | `src/aw/crates/aw-adapter/native/pi/sdk.mjs` | issue-first |
| [onevcat/Prowl](https://github.com/onevcat/Prowl) | 682 | `App/Resources/agent-hooks/pi/prowl-hooks.ts` | no guide found |
| [emo-xiaoyu/harness-mix](https://github.com/emo-xiaoyu/harness-mix) | 631 | `src/main/adapters/pi.js` | none matched |
| [llmmanorg/llmman](https://github.com/llmmanorg/llmman) | 609 | `src/cmd/launch/pi.rs` | no guide found |
| [netaart/cohub](https://github.com/netaart/cohub) | 607 | `packages/cli/src/runtime/harnesses/pi.ts` | none matched |
| [solo-agent/solo](https://github.com/solo-agent/solo) | 606 | `pkg/agent/pi.go` | none matched |
| [johnlindquist/mdflow](https://github.com/johnlindquist/mdflow) | 605 | `src/adapters/pi.ts` | none matched |
| [openteams-lab/openteams](https://github.com/openteams-lab/openteams) | 599 | `crates/executors/src/executors/pi.rs` | no guide found |
| [yicheng47/runner](https://github.com/yicheng47/runner) | 590 | `crates/runner-daemon/src/runtimes/pi/mod.rs` | issue-first |
| [madarco/agentbox](https://github.com/madarco/agentbox) | 589 | `apps/cli/src/agents/pi/command.ts` | CLA, issue-first |
| [catlog22/maestro-flow](https://github.com/catlog22/maestro-flow) | 580 | `dashboard/src/server/agents/pi-adapter.ts` | no guide found |
| [RandallLiuXin/GodotMaker](https://github.com/RandallLiuXin/GodotMaker) | 568 | `agent-runtimes/pi/extensions/delegate-policy.mjs` | none matched |
| [mco-org/mco](https://github.com/mco-org/mco) | 563 | `runtime/adapters/pi.py` | no guide found |
| [kzahel/yepanywhere](https://github.com/kzahel/yepanywhere) | 562 | `packages/server/src/sdk/providers/pi.ts` | no guide found |
| [me2resh/apexyard](https://github.com/me2resh/apexyard) | 555 | `harness-adapters/pi/src/index.ts` | none matched |
| [owainlewis/machinist](https://github.com/owainlewis/machinist) | 555 | `internal/harness/pi.go` | none matched |
| [raine/claude-history](https://github.com/raine/claude-history) | 552 | `src/history/sources/pi.rs` | no guide found |
| [jayminwest/warren](https://github.com/jayminwest/warren) | 522 | `src/runtime/adapters/pi.ts` | issue-first |
| [RealZST/HarnessKit](https://github.com/RealZST/HarnessKit) | 505 | `crates/hk-core/src/adapter/pi.rs` | none matched |
| [higress-group/HiRoute](https://github.com/higress-group/HiRoute) | 498 | `assets/agents/pi/hiroute-routing.mjs` | none matched |
| [helixnow/deep-student](https://github.com/helixnow/deep-student) | 474 | `host/plugins/agent-mesh/src/adapters/pi-adapter.ts` | CLA |
| [RUC-NLPIR/FlashRSI](https://github.com/RUC-NLPIR/FlashRSI) | 468 | `flashrsi/agents/pi_agent/__init__.py` | no guide found |
| [nwverse/persona](https://github.com/nwverse/persona) | 468 | `integrations/pi/index.js` | none matched |
| [Makson179/Bello](https://github.com/Makson179/Bello) | 452 | `supervisor/runtime/pi.py` | CLA, issue-first |
| [humanfia/humanize](https://github.com/humanfia/humanize) | 451 | `src/hmz/coganchor/agents/pi.py` | CLA, issue-first |
| [Avdpro/ai2apps](https://github.com/Avdpro/ai2apps) | 429 | `omlx/integrations/pi.py` | none matched |
| [IgorWarzocha/howaboua-agent-stuff](https://github.com/IgorWarzocha/howaboua-agent-stuff) | 425 | `apps/herdr-state/integrations/pi.ts` | no guide found |
| [HoangP8/tokless](https://github.com/HoangP8/tokless) | 422 | `internal/agents/pi.go` | none matched |
| [jerrywu001/cc-sessions-viewer](https://github.com/jerrywu001/cc-sessions-viewer) | 420 | `src-tauri/src/agents/pi.rs` | no guide found |
| [Einsia/agent-git](https://github.com/Einsia/agent-git) | 414 | `src/adapter/pi.rs` | no guide found |
| [Fzkuji/OpenProgram](https://github.com/Fzkuji/OpenProgram) | 411 | `openprogram/models/gateway/agents/pi.py` | none matched |
| [timwuhaotian/the-pair](https://github.com/timwuhaotian/the-pair) | 391 | `src-tauri/src/sources/pi.rs` | none matched |
| [openma-ai/open-managed-agents](https://github.com/openma-ai/open-managed-agents) | 377 | `packages/agent-harness/src/pi-provider.ts` | closes-outside-PRs, issue-first |
| [modelstudioai/cli](https://github.com/modelstudioai/cli) | 376 | `packages/commands/src/commands/config/agent/writers/pi.ts` | none matched |
| [vlinx-io/VelaTerm](https://github.com/vlinx-io/VelaTerm) | 376 | `src-tauri/src/agent/pi.rs` | no guide found |
| [NickPittas/DirectorsConsole](https://github.com/NickPittas/DirectorsConsole) | 374 | `CinemaPromptEngineering/agent_gateway/src/pi-adapter.ts` | no guide found |
| [GUYI-AI/gugu](https://github.com/GUYI-AI/gugu) | 367 | `apps/mobile/runtime/pi-session.mjs` | none matched |
| [automagik-si/genie](https://github.com/automagik-si/genie) | 353 | `mikro/src/mcp/backends/pi.ts` | no guide found |
| [cocofhu/grasp](https://github.com/cocofhu/grasp) | 353 | `sandbox-gateway/sandbox/internal/provider/pi/pi.go` | none matched |
| [sweetcornna/mathodology](https://github.com/sweetcornna/mathodology) | 352 | `apps/studio/src/main/agents/pi.ts` | no guide found |
| [tuchg/Lucarne](https://github.com/tuchg/Lucarne) | 344 | `crates/lucarne/src/adapters/pi.rs` | no guide found |
| [h0x91b/dev-3.0](https://github.com/h0x91b/dev-3.0) | 337 | `src/shared/agent-adapters/pi.ts` | none matched |
| [zuiho-kai/bothouse](https://github.com/zuiho-kai/bothouse) | 335 | `bridge/agent/pi/pi.go` | none matched |
| [MindLab-Research/macaron-artifacts](https://github.com/MindLab-Research/macaron-artifacts) | 327 | `artifacts/src/server/harnesses/pi.ts` | no guide found |
| [plannotator/artifact-server](https://github.com/plannotator/artifact-server) | 321 | `integrations/pi/index.ts` | issue-first |
| [Signet-AI/signetai](https://github.com/Signet-AI/signetai) | 319 | `integrations/pi/connector/src/index.ts` | issue-first |
| [GreyhavenHQ/greywall](https://github.com/GreyhavenHQ/greywall) | 318 | `internal/profiles/agents/pi.go` | none matched |
| [codemie-ai/codemie-code](https://github.com/codemie-ai/codemie-code) | 315 | `src/agents/plugins/pi/index.ts` | none matched |
| [what1f/kitter](https://github.com/what1f/kitter) | 313 | `resources/agents/pi.js` | no guide found |
| [jackulau/coding.sh](https://github.com/jackulau/coding.sh) | 307 | `packages/coding.sh/src/adapters/more/pi.ts` | none matched |
| [flyhero/antumi](https://github.com/flyhero/antumi) | 306 | `packages/protocol/src/agents/pi.ts` | issue-first |
| [plannotator/plannotator-tui](https://github.com/plannotator/plannotator-tui) | 304 | `integrations/pi/e2e.py` | no guide found |
| [letta-ai/trajectory](https://github.com/letta-ai/trajectory) | 298 | `src/adapters/pi/list.ts` | no guide found |
| [KettuAI/Kettu](https://github.com/KettuAI/Kettu) | 291 | `src/agent-host/pi/rpc.ts` | issue-first |
| [imbue-ai/sculptor](https://github.com/imbue-ai/sculptor) | 288 | `sculptor/sculptor/agents/pi_agent/harness.py` | none matched |
| [AkaraChen/aghub](https://github.com/AkaraChen/aghub) | 274 | `crates/agents/src/agents/pi.rs` | none matched |
| [DimoADE/Dimo](https://github.com/DimoADE/Dimo) | 273 | `crates/server/src/host/native/model_providers/pi.rs` | no guide found |
| [deltaqdev/zedra](https://github.com/deltaqdev/zedra) | 272 | `crates/zedra-host/src/agent/pi.rs` | issue-first |
| [RoversX/ThinkTerm](https://github.com/RoversX/ThinkTerm) | 269 | `mux/src/agent_status/manifests/pi.toml` | none matched |
| [NVIDIA/NeMo-Relay](https://github.com/NVIDIA/NeMo-Relay) | 268 | `integrations/pi/index.ts` | issue-first |
| [zoefix/agent-speed](https://github.com/zoefix/agent-speed) | 261 | `macos/Sources/AgentSpeedCore/Pi/PiHome.swift` | no guide found |
| [janekbaraniewski/openusage](https://github.com/janekbaraniewski/openusage) | 251 | `internal/providers/pi/paths.go` | issue-first |
| [swarajbachu/zuse](https://github.com/swarajbachu/zuse) | 250 | `packages/agents/src/drivers/pi.ts` | no guide found |
| [mitkox/esf](https://github.com/mitkox/esf) | 246 | `agents/pi/build.mjs` | none matched |
| [clawbench-dev/clawbench](https://github.com/clawbench-dev/clawbench) | 242 | `internal/ai/backends/pi/tool.go` | none matched |
| [edonadei/caliper](https://github.com/edonadei/caliper) | 239 | `caliper/harness/pi.py` | none matched |
| [Helweg/open-codebase-index](https://github.com/Helweg/open-codebase-index) | 234 | `src/adapters/pi/extension.ts` | none matched |
| [pqpo/pragma](https://github.com/pqpo/pragma) | 234 | `packages/runtime/pi/src/index.ts` | issue-first |
| [jmagly/aiwg](https://github.com/jmagly/aiwg) | 233 | `src/sessions/adapters/pi.ts` | AI-rules |
| [skillsynchq/txcript](https://github.com/skillsynchq/txcript) | 231 | `src/harness/pi.rs` | issue-first |
| [antiburn/antiburn](https://github.com/antiburn/antiburn) | 224 | `integrations/antiburn/pi/antiburn.mjs` | CLA |
| [fy-agent/fyagent](https://github.com/fy-agent/fyagent) | 219 | `src-tauri/src/services/provider/pi.rs` | closes-outside-PRs, CLA, issue-first, AI-rules |
| [ordewell/ordewell](https://github.com/ordewell/ordewell) | 217 | `packages/core/src/services/harness/PiAdapter.ts` | issue-first |
| [tals/corgi](https://github.com/tals/corgi) | 215 | `src/providers/pi/info.ts` | no guide found |
| [InsaneArts/atlas](https://github.com/InsaneArts/atlas) | 213 | `crates/agents/src/pi.rs` | issue-first |
| [Astrmira/Varin](https://github.com/Astrmira/Varin) | 208 | `packages/web/application-host/lib/external-agents/pi.ts` | none matched |
| [mainline-org/mainline](https://github.com/mainline-org/mainline) | 207 | `internal/hooks/agents/pi/pi.go` | none matched |
| [lucasmeijer/AgentsInTheCloud](https://github.com/lucasmeijer/AgentsInTheCloud) | 199 | `packages/pi-agent/src/server/auth.ts` | no guide found |
| [mosonlab/anneal](https://github.com/mosonlab/anneal) | 198 | `packages/runner/src/adapters/pi.ts` | none matched |
| [yoloyash/overtchat](https://github.com/yoloyash/overtchat) | 195 | `packages/agent-runtime/src/pi/probe.ts` | no guide found |
| [Valen-Team/Roller](https://github.com/Valen-Team/Roller) | 194 | `src/roller/harnesses/pi.py` | none matched |
| [ngophatneknha/ai-engineering-hub](https://github.com/ngophatneknha/ai-engineering-hub) | 194 | `curated-courses/ollama-local-llms/cmd/launch/pi.go` | no guide found |
| [lz59970062/long-task-wakeup](https://github.com/lz59970062/long-task-wakeup) | 193 | `src/long_task_callback/agents/pi.py` | no guide found |
| [fullsend-ai/fullsend](https://github.com/fullsend-ai/fullsend) | 188 | `internal/runtime/pi.go` | closes-outside-PRs |
| [safedep/gryph](https://github.com/safedep/gryph) | 186 | `agent/piagent/hooks.go` | none matched |
| [QuentinCody/interlinked-cli](https://github.com/QuentinCody/interlinked-cli) | 185 | `src/harness/adapters/pi.ts` | none matched |
| [oxgeneral/ORCH](https://github.com/oxgeneral/ORCH) | 183 | `src/infrastructure/adapters/pi.ts` | none matched |
| [Goldziher/ai-rulez](https://github.com/Goldziher/ai-rulez) | 182 | `internal/generator/providers/builtin/pi.toml` | none matched |
| [olovalabs/shob](https://github.com/olovalabs/shob) | 173 | `assets/integrations/pi.js` | none matched |
| [Khalilzhang0825/boring-is-all-you-need](https://github.com/Khalilzhang0825/boring-is-all-you-need) | 168 | `adapters/pi/manifest.js` | no guide found |
| [peakflo/20x](https://github.com/peakflo/20x) | 167 | `src/main/adapters/pi-adapter.ts` | none matched |
| [shirenchuang/agentbro](https://github.com/shirenchuang/agentbro) | 167 | `src-tauri/src/agents/pi.rs` | none matched |
| [juejin-cn/juejin-usage](https://github.com/juejin-cn/juejin-usage) | 162 | `packages/core/src/parsers/pi.ts` | none matched |
| [first-tree-ai/first-tree](https://github.com/first-tree-ai/first-tree) | 161 | `packages/client/src/providers/pi/index.ts` | CLA |
| [kosumic/whip](https://github.com/kosumic/whip) | 160 | `crates/agent-transcript-core/src/agent_transcript/pi.rs` | none matched |
| [askie/grix](https://github.com/askie/grix) | 158 | `backend/internal/agentslashcmd/pi.go` | AI-rules |
| [splunk/token-meter](https://github.com/splunk/token-meter) | 157 | `token_meter/runtimes/pi.py` | no guide found |
| [sheawinkler/ContextLattice](https://github.com/sheawinkler/ContextLattice) | 156 | `scripts/agent_runners/pi_runner.py` | none matched |
| [prime-radiant-inc/superpowers-evals](https://github.com/prime-radiant-inc/superpowers-evals) | 155 | `src/agents/pi.ts` | no guide found |
| [william-jin-cmu/cetus](https://github.com/william-jin-cmu/cetus) | 153 | `backend/cetus-bridge/src/pi_rpc.rs` | no guide found |
| [raine/consult-llm](https://github.com/raine/consult-llm) | 151 | `src/executors/pi_cli.rs` | no guide found |
| [arul28/DAEX](https://github.com/arul28/DAEX) | 148 | `apps/desktop/src/main/services/ai/providerContext/providers/pi.ts` | none matched |
| [imbo-dev/imbo](https://github.com/imbo-dev/imbo) | 148 | `imbo/src/adapters/pi.rs` | no guide found |
| [Heartcoolman/warp-cn](https://github.com/Heartcoolman/warp-cn) | 144 | `app/src/ai/agent_sdk/driver/harness/pi.rs` | closes-outside-PRs |
| [wuisabel-gif/MemWhale](https://github.com/wuisabel-gif/MemWhale) | 144 | `integrations/pi/extension/memorywhale.ts` | none matched |
| [EvanZhang008/open-walnut](https://github.com/EvanZhang008/open-walnut) | 142 | `src/core/agents/engine-settings/pi.ts` | none matched |
| [with-hide/hide](https://github.com/with-hide/hide) | 141 | `hide-agent-adapter/agents/pi.toml` | none matched |
| [longbkit/clisbot](https://github.com/longbkit/clisbot) | 139 | `packages/server/src/server/agent/providers/pi/agent.ts` | closes-outside-PRs |
| [discobox-ai/discobox](https://github.com/discobox-ai/discobox) | 137 | `harness/pi/driver.go` | no guide found |
| [subgentic/coral](https://github.com/subgentic/coral) | 137 | `coral-go/internal/agent/pi.go` | no guide found |
| [BigStrongSun/ccswitchmulti](https://github.com/BigStrongSun/ccswitchmulti) | 136 | `src-tauri/src/services/provider/pi.rs` | closes-outside-PRs, issue-first, AI-rules |
| [NazzarenoGiannelli/tuiboard](https://github.com/NazzarenoGiannelli/tuiboard) | 133 | `src/store/agent-adapters/pi.ts` | issue-first |
| [nickelsec/bough](https://github.com/nickelsec/bough) | 133 | `internal/agent/pi/turns.go` | issue-first |
| [89luca89/clampdown](https://github.com/89luca89/clampdown) | 132 | `pkg/agent/pi.go` | none matched |
| [Dicklesworthstone/cross_agent_session_resumer](https://github.com/Dicklesworthstone/cross_agent_session_resumer) | 131 | `src/providers/pi_agent.rs` | no guide found |
| [atomicdotdev/atomic](https://github.com/atomicdotdev/atomic) | 126 | `atomic-agent/src/hooks/pi.rs` | no guide found |
| [jigjoy-ai/baro](https://github.com/jigjoy-ai/baro) | 126 | `packages/baro-orchestrator/src/harness/pi/critic.ts` | no guide found |
| [manaflow-ai/subrouter](https://github.com/manaflow-ai/subrouter) | 125 | `internal/agents/pi/auth.go` | no guide found |
| [gal064/muxflow](https://github.com/gal064/muxflow) | 120 | `apps/host/src/service/agents/adapters/pi.rs` | no guide found |
| [lohoz/agenthist](https://github.com/lohoz/agenthist) | 120 | `src/agents/pi/scan.ts` | no guide found |
| [chen-985211/cleancode](https://github.com/chen-985211/cleancode) | 116 | `src/contexts/agent/infrastructure/providers/pi/PiSessionTelemetry.ts` | none matched |
| [changkun/wallfacer](https://github.com/changkun/wallfacer) | 115 | `internal/harness/pi.go` | none matched |
| [leo-kuang-ai/spec-first](https://github.com/leo-kuang-ai/spec-first) | 114 | `src/cli/adapters/pi.js` | none matched |
| [samzong/Recall](https://github.com/samzong/Recall) | 112 | `src/adapters/pi.rs` | no guide found |
| [04mg/caw](https://github.com/04mg/caw) | 111 | `src/internal/agent/agents/pi.go` | none matched |
| [Clawdi-AI/clawdi](https://github.com/Clawdi-AI/clawdi) | 110 | `packages/cli/src/adapters/pi.ts` | no guide found |
| [tenequm/pond](https://github.com/tenequm/pond) | 110 | `packages/pond/src/adapter/pi_coding_agent.rs` | issue-first |
| [skoowoo/hylo](https://github.com/skoowoo/hylo) | 109 | `internal/agent/pi_session.go` | no guide found |
| [cfal/garcon](https://github.com/cfal/garcon) | 108 | `server-agents/pi/src/index.ts` | none matched |
| [Cloud-Exit/ExitBox](https://github.com/Cloud-Exit/ExitBox) | 107 | `internal/agents/pi/pi.go` | no guide found |
| [ingo-eichhorst/Irrlicht](https://github.com/ingo-eichhorst/Irrlicht) | 105 | `replaydata/agents/pi/driver.sh` | none matched |
| [arthjean/paneflow](https://github.com/arthjean/paneflow) | 103 | `runtimes/pi/runtime.toml` | issue-first |
| [intentic/intentic](https://github.com/intentic/intentic) | 103 | `_sandbox/sandbox/src/runtimes/pi/pi-rpc.ts` | none matched |
| [jcx396905-gif/agent-control-center](https://github.com/jcx396905-gif/agent-control-center) | 103 | `backend/happier/apps/cli/src/backends/pi/index.ts` | no guide found |
| [iamvicliu/AgentHub](https://github.com/iamvicliu/AgentHub) | 101 | `packages/core/src/parsers/pi.ts` | none matched |
| [poe-platform/poe-code](https://github.com/poe-platform/poe-code) | 101 | `packages/agent-defs/src/agents/pi.ts` | no guide found |
| [XhinLiang/awsl](https://github.com/XhinLiang/awsl) | 96 | `src/providers/pi.ts` | none matched |
| [permgps/herdr-telegram-agents](https://github.com/permgps/herdr-telegram-agents) | 96 | `internal/adapters/transcript/pi.go` | no guide found |
| [Stravia-AI/StraviaPlatform](https://github.com/Stravia-AI/StraviaPlatform) | 94 | `backend/crates/stravia-core/src/connect_client_apply/pi.rs` | no guide found |
| [avivsinai/agent-message-queue](https://github.com/avivsinai/agent-message-queue) | 94 | `internal/harness/pi.go` | none matched |
| [jamesmurdza/background-agents](https://github.com/jamesmurdza/background-agents) | 94 | `packages/sdk/src/agents/pi/index.ts` | no guide found |
| [mxyhi/token_proxy](https://github.com/mxyhi/token_proxy) | 94 | `internal/agent/pi.go` | no guide found |
| [inoio/agents-sandbox](https://github.com/inoio/agents-sandbox) | 93 | `internal/agent/pi.go` | issue-first |
| [vanillagreencom/kendex](https://github.com/vanillagreencom/kendex) | 93 | `crates/core/src/harness/pi.rs` | no guide found |
| [bottomless/agent-duel](https://github.com/bottomless/agent-duel) | 92 | `packages/server/src/server/agent/providers/pi/agent.ts` | AI-rules |
| [yet-another-ai/deskfleet](https://github.com/yet-another-ai/deskfleet) | 91 | `packages/agents/pi/src/index.ts` | CLA, AI-rules |
| [HamedMP/matrix-os](https://github.com/HamedMP/matrix-os) | 90 | `packages/gateway/src/coding-agents/pi-provider.ts` | none matched |
| [zjunlp/LightRSI](https://github.com/zjunlp/LightRSI) | 87 | `components/adapters/pi/build.ts` | none matched |
| [JKHeadley/instar](https://github.com/JKHeadley/instar) | 86 | `src/providers/adapters/pi-cli/index.ts` | none matched |
| [dam-agents/dam](https://github.com/dam-agents/dam) | 86 | `packages/agents/pi-agent/image.toml` | none matched |
| [jingyi0605/Codingns4DSH](https://github.com/jingyi0605/Codingns4DSH) | 86 | `src/host/cli-adapters/pi-driver.ts` | no guide found |
| [andrewboldi/tmux-restore](https://github.com/andrewboldi/tmux-restore) | 85 | `agents/pi.sh` | none matched |
| [escoffier-labs/brigadestack](https://github.com/escoffier-labs/brigadestack) | 84 | `engines/evidence-ledger/internal/sources/pi/pi.go` | issue-first |
| [travisliu/open-dynamic-workflow](https://github.com/travisliu/open-dynamic-workflow) | 84 | `src/agents/pi-coding-agent.ts` | none matched |
| [seira-bot/seira](https://github.com/seira-bot/seira) | 83 | `server/drivers/pi.ts` | CLA, issue-first |
| [langgenius/mosoo-agent-driver](https://github.com/langgenius/mosoo-agent-driver) | 82 | `src/runtimes/pi/pi-checkpoint.ts` | no guide found |
| [ahundt/ai-session-search](https://github.com/ahundt/ai-session-search) | 81 | `rust/ai-session-search-core/src/providers/pi.rs` | none matched |
| [juspay/kolu](https://github.com/juspay/kolu) | 81 | `packages/integrations/pi/src/core.ts` | closes-outside-PRs |
| [cglab-public/agenfk](https://github.com/cglab-public/agenfk) | 80 | `packages/server/src/agent-runs/pi-parser.ts` | none matched |
| [dosu-ai/decant](https://github.com/dosu-ai/decant) | 79 | `src/sources/pi.ts` | AI-rules |
| [codejunkie99/agentic-stack-desktop](https://github.com/codejunkie99/agentic-stack-desktop) | 78 | `adapters/pi/memory-hook.ts` | no guide found |
| [Mouseww/Bambao](https://github.com/Mouseww/Bambao) | 77 | `packages/core/src/agent/pi/forks.ts` | no guide found |
| [rossoctl/context-guru](https://github.com/rossoctl/context-guru) | 77 | `agent/pi/pi.go` | AI-rules |
| [o1xhack/CodexBar-Mobile](https://github.com/o1xhack/CodexBar-Mobile) | 76 | `Sources/CodexBar/Providers/Pi/PiProviderImplementation.swift` | no guide found |
| [JanYork/llm-wiki-cli](https://github.com/JanYork/llm-wiki-cli) | 75 | `src/agent/targets/pi.rs` | none matched |
| [lovstudio/yoda](https://github.com/lovstudio/yoda) | 74 | `src/main/core/agent-hooks/classifiers/pi.ts` | none matched |
| [novadeck-org/novadeck](https://github.com/novadeck-org/novadeck) | 73 | `harnesses/pi/src/box.ts` | CLA |
| [AFK-surf/monoid](https://github.com/AFK-surf/monoid) | 72 | `station/src/agents/pi.ts` | issue-first |
| [jingyi0605/CodingNS](https://github.com/jingyi0605/CodingNS) | 72 | `packages/session-sync-core/src/providers/pi.ts` | no guide found |
| [salesforce/zana](https://github.com/salesforce/zana) | 72 | `apps/host-daemon/src/harness/pi/history.ts` | issue-first, AI-rules |
| [behzade/farcaster](https://github.com/behzade/farcaster) | 70 | `crates/agents/src/adapter/pi/mod.rs` | issue-first |
| [itlackey/akm](https://github.com/itlackey/akm) | 70 | `src/integrations/harnesses/pi/index.ts` | none matched |
| [krill-lab/superba](https://github.com/krill-lab/superba) | 69 | `crates/superba-config/src/harness/pi.rs` | none matched |
| [yocontra/pulsar](https://github.com/yocontra/pulsar) | 69 | `src/harnesses/pi.ts` | none matched |
| [electric-dragon-80000v/pi-cowboy](https://github.com/electric-dragon-80000v/pi-cowboy) | 67 | `src/agents/harness/pi.ts` | no guide found |
| [myrialabs/clopen](https://github.com/myrialabs/clopen) | 66 | `backend/ws/engine/pi/index.ts` | none matched |
| [o8-run/o8](https://github.com/o8-run/o8) | 66 | `src/lib/runtimes/pi.ts` | issue-first, AI-rules |
| [superbasedapp/observer](https://github.com/superbasedapp/observer) | 66 | `internal/adapter/pi/doc.go` | issue-first, AI-rules |
| [ZengLiangYi/ChatCrystal](https://github.com/ZengLiangYi/ChatCrystal) | 65 | `server/src/parser/adapters/pi.ts` | issue-first |
| [cosyncing/cosyncing](https://github.com/cosyncing/cosyncing) | 65 | `e2e/adapters/kits/pi.ts` | none matched |
| [skzv/ccmux](https://github.com/skzv/ccmux) | 65 | `internal/agent/pi.go` | issue-first |
| [FrancoisChastel/jev-code](https://github.com/FrancoisChastel/jev-code) | 63 | `integrations/pi/jev.ts` | issue-first |
| [Mr-remon219/search-boost](https://github.com/Mr-remon219/search-boost) | 62 | `adapters/pi/index.js` | no guide found |
| [Yokin-XY/Kite](https://github.com/Yokin-XY/Kite) | 62 | `frozen/agent/pi/PiRpcAgentProvider.kt` | none matched |
| [silo-code/silo](https://github.com/silo-code/silo) | 62 | `packages/extension-host/src/extension-host/agents/catalog/pi.ts` | none matched |
| [gemron/Termexo](https://github.com/gemron/Termexo) | 61 | `src-tauri/src/agent/pi.rs` | no guide found |
| [bluesky-social/diderot](https://github.com/bluesky-social/diderot) | 60 | `internal/harness/pi.go` | issue-first |
| [teddytennant/wizard](https://github.com/teddytennant/wizard) | 60 | `gui/crates/harness/src/pi/ui.rs` | issue-first |
| [Stage-11-Agentics/c11](https://github.com/Stage-11-Agentics/c11) | 59 | `Sources/Conversation/Strategies/Pi.swift` | issue-first, AI-rules |
| [flowForges/myFlowForge](https://github.com/flowForges/myFlowForge) | 59 | `src/main/agents/providers/pi.ts` | no guide found |
| [sollawen/microNeo](https://github.com/sollawen/microNeo) | 59 | `internal/aibp/aibp-agents/pi/index.ts` | no guide found |
| [fw-ai-external/nexus-cli](https://github.com/fw-ai-external/nexus-cli) | 58 | `packages/setup-cli/lib/harnesses/pi/core.mjs` | no guide found |
| [TacoTakumi/agent-wiki](https://github.com/TacoTakumi/agent-wiki) | 57 | `src/agent_wiki/hooks/pi.py` | no guide found |
| [charannyk06/conductor-oss](https://github.com/charannyk06/conductor-oss) | 57 | `crates/conductor-executors/src/agents/pi.rs` | none matched |
| [Naridon-Inc/aura](https://github.com/Naridon-Inc/aura) | 56 | `crates/aura-agents/src/pi.rs` | CLA |
| [crewplaneai/crewplane](https://github.com/crewplaneai/crewplane) | 56 | `src/crewplane/adapters/invokers/cli_invoker/providers/pi.py` | none matched |
| [firewalker06/tycho](https://github.com/firewalker06/tycho) | 56 | `lib/hq/parser/pi.rb` | none matched |
| [centauri-ai/coslash](https://github.com/centauri-ai/coslash) | 55 | `collector/internal/launch/pi.go` | none matched |
| [hyperlogue/captain-miao](https://github.com/hyperlogue/captain-miao) | 55 | `crates/cm-core/src/agents/pi.rs` | no guide found |
| [nodelike/sikemux](https://github.com/nodelike/sikemux) | 55 | `crates/sikemux-agents/src/sessions/pi.rs` | none matched |
| [madeinorbit/podium](https://github.com/madeinorbit/podium) | 54 | `packages/harness/src/pi/paths.ts` | CLA |
| [Threadlines/threadlines](https://github.com/Threadlines/threadlines) | 52 | `apps/server/src/provider/pi/PiRpc.ts` | issue-first |
| [nhtera/OxiMux](https://github.com/nhtera/OxiMux) | 52 | `crates/agents/src/cli/pi.rs` | no guide found |
| [omar-os/omar](https://github.com/omar-os/omar) | 52 | `src/backend/pi.rs` | none matched |
| [rizukirr/no-vibe](https://github.com/rizukirr/no-vibe) | 51 | `runtimes/pi.mjs` | no guide found |
| [xhluca/open-agent-view](https://github.com/xhluca/open-agent-view) | 51 | `src/adapters/pi.rs` | none matched |
| [cottrellashley/atlas](https://github.com/cottrellashley/atlas) | 0 | `internal/adapters/pi/pi.go` | no guide found |

## B. Pi appears elsewhere in the source (185)

| Repository | Stars | File to look at | Contribution wording |
|---|---:|---|---|
| [earendil-works/pi](https://github.com/earendil-works/pi) | 124,916 | `apps/p3-windows/Pi/Run.cs` | closes-outside-PRs, AI-rules |
| [paperclipai/paperclip](https://github.com/paperclipai/paperclip) | 118,477 | `packages/paperclip-runner/test-fixtures/pi-acp/fake-pi.mjs` | none matched |
| [atuinsh/atuin](https://github.com/atuinsh/atuin) | 32,748 | `crates/atuin-common/src/harnesstools/pi/mod.rs` | none matched |
| [open-gsd/gsd-core](https://github.com/open-gsd/gsd-core) | 11,955 | `pi/gsd.cjs` | closes-outside-PRs |
| [trailhq/Trail-Code](https://github.com/trailhq/Trail-Code) | 11,561 | `src/hosts/pi-hooks.ts` | no guide found |
| [makecindy/cindy](https://github.com/makecindy/cindy) | 10,837 | `tools/pi/update.mjs` | CLA |
| [microsoft/TokenEconomizer](https://github.com/microsoft/TokenEconomizer) | 8,277 | `tokeneconomizer/trace/pi.py` | no guide found |
| [loopx-project/loopx](https://github.com/loopx-project/loopx) | 6,781 | `loopx/hosts/pi/__init__.py` | CLA, issue-first |
| [Tencent/LoopForge](https://github.com/Tencent/LoopForge) | 6,308 | `local/src/devflow_cli/targets/pi.py` | none matched |
| [Tencent/teamai-cli](https://github.com/Tencent/teamai-cli) | 5,970 | `src/pi-hooks.ts` | none matched |
| [weave-os/router](https://github.com/weave-os/router) | 5,643 | `internal/proxy/pi_session.go` | none matched |
| [latitude-dev/latitude-llm](https://github.com/latitude-dev/latitude-llm) | 4,763 | `packages/telemetry/pi/src/cli.ts` | CLA, issue-first |
| [NVIDIA/SkillEvaluator](https://github.com/NVIDIA/SkillEvaluator) | 4,712 | `src/skillevaluator/tier3/harbor/pi_agent.py` | CLA, issue-first |
| [WhiteTowerAI/ohmygame](https://github.com/WhiteTowerAI/ohmygame) | 3,950 | `src/daemon/pi-agent.ts` | none matched |
| [strukto-ai/mirage](https://github.com/strukto-ai/mirage) | 3,950 | `typescript/packages/pi/src/index.ts` | issue-first, AI-rules |
| [SeemSeam/claude_codex_bridge](https://github.com/SeemSeam/claude_codex_bridge) | 3,638 | `lib/provider_backends/pi/home.py` | no guide found |
| [AtomicBot-ai/atomic-agent](https://github.com/AtomicBot-ai/atomic-agent) | 3,605 | `src/import/pi/index.ts` | no guide found |
| [alexgreensh/token-optimizer](https://github.com/alexgreensh/token-optimizer) | 3,210 | `pi/src/audit.ts` | no guide found |
| [qingchencloud/clawpanel](https://github.com/qingchencloud/clawpanel) | 2,934 | `scripts/pi-rpc.js` | none matched |
| [compozy/compozy](https://github.com/compozy/compozy) | 2,925 | `packages/ui/src/logos/pi.tsx` | closes-outside-PRs, issue-first |
| [youssofal/MTPLX](https://github.com/youssofal/MTPLX) | 2,872 | `mtplx/pi.py` | none matched |
| [devswha/ovis](https://github.com/devswha/ovis) | 2,272 | `server/pi.ts` | issue-first |
| [maxritter/qualitylayer](https://github.com/maxritter/qualitylayer) | 2,173 | `qualitylayer/src/core/conversation/pi.ts` | none matched |
| [omnimind-ai/OmniBot](https://github.com/omnimind-ai/OmniBot) | 2,171 | `tools/pi-acp/src/mcp.ts` | no guide found |
| [kenryu42/cc-safety-net](https://github.com/kenryu42/cc-safety-net) | 2,130 | `src/hosts/pi/detect.ts` | issue-first, AI-rules |
| [Dicklesworthstone/pi_agent_rust](https://github.com/Dicklesworthstone/pi_agent_rust) | 2,023 | `legacy_pi_mono_code/pi-mono/test.sh` | no guide found |
| [coulsontl/ai-toolbox](https://github.com/coulsontl/ai-toolbox) | 1,796 | `web/types/pi.ts` | no guide found |
| [maddada/Ghostex](https://github.com/maddada/Ghostex) | 1,785 | `packages/find/src/scan/pi.rs` | none matched |
| [autonomous-ai/openharness](https://github.com/autonomous-ai/openharness) | 1,554 | `cli/src/engines/pi/contract.ts` | issue-first, AI-rules |
| [evo-hq/evo](https://github.com/evo-hq/evo) | 1,507 | `plugins/evo/src/evo/host_install/pi.py` | no guide found |
| [first-fluke/oh-my-agent](https://github.com/first-fluke/oh-my-agent) | 1,493 | `cli/vendors/pi/auth.ts` | no guide found |
| [nrslib/takt](https://github.com/nrslib/takt) | 1,485 | `src/infra/pi/index.ts` | none matched |
| [GanyuanRan/Aegis](https://github.com/GanyuanRan/Aegis) | 1,460 | `extensions/pi/index.ts` | issue-first |
| [OpenPetsHQ/openpets](https://github.com/OpenPetsHQ/openpets) | 1,421 | `packages/pi/src/index.ts` | no guide found |
| [open-gsd/gsd-pi](https://github.com/open-gsd/gsd-pi) | 1,397 | `packages/pi-coding-agent/src/index.ts` | closes-outside-PRs, issue-first, AI-rules |
| [inclusionAI/Choruz](https://github.com/inclusionAI/Choruz) | 1,362 | `apps/web/plugins/pi/client.ts` | none matched |
| [ChesterRa/cccc](https://github.com/ChesterRa/cccc) | 1,357 | `crates/cccc-cli/resources/native/pi.ts` | none matched |
| [greyhaven-ai/autocontext](https://github.com/greyhaven-ai/autocontext) | 1,331 | `pi/src/index.ts` | none matched |
| [Anionex/agent-vision-toolkit](https://github.com/Anionex/agent-vision-toolkit) | 1,266 | `extensions/pi/vision.ts` | issue-first |
| [Spielewoy/autoprompt-skill](https://github.com/Spielewoy/autoprompt-skill) | 1,261 | `scripts/harness-v2-bridge/pi/omp.ts` | none matched |
| [ayuayue/PiDeck](https://github.com/ayuayue/PiDeck) | 1,254 | `src/main/pi/piMcpCli.ts` | none matched |
| [AgentWorkforce/relay](https://github.com/AgentWorkforce/relay) | 1,166 | `crates/relay-node/src/relay/pi.rs` | no guide found |
| [tastyeffectco/sandboxd](https://github.com/tastyeffectco/sandboxd) | 1,006 | `control-plane/cmd/runtimed/pi.go` | none matched |
| [ThinkWatchProject/ThinkWatch-Lite](https://github.com/ThinkWatchProject/ThinkWatch-Lite) | 964 | `src-tauri/crates/tw-adopt/src/pi.rs` | CLA |
| [MichaelKinsy/PiG](https://github.com/MichaelKinsy/PiG) | 919 | `chord/nextnode/plugins/node/pi/chord/src/json.ts` | CLA, AI-rules |
| [genex-games/genex-desktop](https://github.com/genex-games/genex-desktop) | 918 | `src/substrate/engines/pi.ts` | CLA, issue-first, AI-rules |
| [23blocks-OS/ai-maestro](https://github.com/23blocks-OS/ai-maestro) | 862 | `scripts/pi/ai-maestro-amp/core.mjs` | issue-first |
| [devvmhq/devvm](https://github.com/devvmhq/devvm) | 840 | `internal/agentlogin/pi.go` | none matched |
| [JimLiu/open-artifact](https://github.com/JimLiu/open-artifact) | 837 | `plugins/pi/src/pi.ts` | none matched |
| [narumiruna/pi-extensions](https://github.com/narumiruna/pi-extensions) | 818 | `packages/pi-otel/src/pi-session.ts` | no guide found |
| [dark-hxx/CLI-Manager](https://github.com/dark-hxx/CLI-Manager) | 817 | `src-tauri/src/features/history/pi_parser.rs` | no guide found |
| [regent-vcs/re_gent](https://github.com/regent-vcs/re_gent) | 808 | `cmd/rgt/pi_hook.go` | issue-first |
| [coipond/coi](https://github.com/coipond/coi) | 795 | `internal/tool/pi.go` | no guide found |
| [w01fb0ss/PiBot](https://github.com/w01fb0ss/PiBot) | 762 | `packages/brain/src/core/personas/pi.ts` | issue-first |
| [mnemon-dev/mnemon](https://github.com/mnemon-dev/mnemon) | 754 | `internal/memory/setup/pi.go` | issue-first |
| [wimpysworld/nix-config](https://github.com/wimpysworld/nix-config) | 736 | `home-manager/_mixins/agentic/pi/extensions/quota-status/index.ts` | issue-first, AI-rules |
| [wainmann/agent-manager](https://github.com/wainmann/agent-manager) | 716 | `internal/catalog/pi.go` | issue-first |
| [apache/casbin-gateway](https://github.com/apache/casbin-gateway) | 653 | `agentprovider/pi.go` | no guide found |
| [coldteadotai/abide](https://github.com/coldteadotai/abide) | 635 | `packages/cli/src/pi/bridge.ts` | no guide found |
| [Calcium-Ion/AstrLink](https://github.com/Calcium-Ion/AstrLink) | 628 | `apps/desktop/internal/clientconfig/clients/pi.go` | none matched |
| [chainloop-dev/chainloop](https://github.com/chainloop-dev/chainloop) | 621 | `app/cli/internal/trace/e2e/pi.go` | none matched |
| [y5ez3g/facadecode](https://github.com/y5ez3g/facadecode) | 612 | `framework/crates/rules/src/sessions/history/pi.rs` | issue-first |
| [oliver-kriska/claude-elixir-phoenix](https://github.com/oliver-kriska/claude-elixir-phoenix) | 579 | `scripts/port_lib/pi.py` | no guide found |
| [wuxiran/cc-pane](https://github.com/wuxiran/cc-pane) | 569 | `cc-cli-adapters/src/pi.rs` | issue-first |
| [vincentkoc/tokenjuice](https://github.com/vincentkoc/tokenjuice) | 556 | `src/hosts/pi/index.ts` | none matched |
| [jazzenchen/VibeAround](https://github.com/jazzenchen/VibeAround) | 539 | `src/core/src/launch_sessions/pi.rs` | no guide found |
| [DevCoreXOfficial/core-termux](https://github.com/DevCoreXOfficial/core-termux) | 538 | `core/tools/ai/pi/install.sh` | no guide found |
| [razzant/claudexor](https://github.com/razzant/claudexor) | 531 | `packages/claudexor/pi/index.js` | none matched |
| [aerovato/operator-memory](https://github.com/aerovato/operator-memory) | 529 | `packages/pi/src/index.ts` | none matched |
| [voidcraft-dev/memory-forge-rs](https://github.com/voidcraft-dev/memory-forge-rs) | 523 | `src-tauri/src/platforms/pi.rs` | no guide found |
| [agent-sh/agnix](https://github.com/agent-sh/agnix) | 502 | `crates/agnix-core/src/rules/pi.rs` | none matched |
| [aristoteleo/PantheonOS](https://github.com/aristoteleo/PantheonOS) | 499 | `os/codingagents/pi.go` | issue-first |
| [eduwxyz/tucano](https://github.com/eduwxyz/tucano) | 496 | `src/core/engines/pi.ts` | issue-first |
| [edouard-claude/snip](https://github.com/edouard-claude/snip) | 487 | `internal/hook/pi.go` | none matched |
| [LumaryLabsLLC/muxin](https://github.com/LumaryLabsLLC/muxin) | 477 | `src/recipe/components/pi.toml` | issue-first |
| [PapilotAI/papilot](https://github.com/PapilotAI/papilot) | 471 | `bin/pi-cli.mjs` | none matched |
| [sigoden/argc-completions](https://github.com/sigoden/argc-completions) | 468 | `completions/pi.sh` | no guide found |
| [alexisfox7/PRO-LONG](https://github.com/alexisfox7/PRO-LONG) | 464 | `src/clients/pi.ts` | no guide found |
| [Water-Run/deepseek-harness-uncensored](https://github.com/Water-Run/deepseek-harness-uncensored) | 453 | `packages/experimental/webworker-runtime/src/node/external_packages/pi-coding-agent.ts` | closes-outside-PRs |
| [missuo/tokens](https://github.com/missuo/tokens) | 440 | `cli/tokens-core/src/sessions/pi.rs` | no guide found |
| [SLEEPYBQ/MemoSync](https://github.com/SLEEPYBQ/MemoSync) | 436 | `src/server/pi-agent.ts` | no guide found |
| [aimpact-inc/repo-harness](https://github.com/aimpact-inc/repo-harness) | 435 | `src/pi/compat.ts` | no guide found |
| [xing-shuyin/keel](https://github.com/xing-shuyin/keel) | 411 | `mobile/native/push/android/src/main/java/app/pi/mobile/push/PiPushStore.java` | no guide found |
| [init-co-jp/diff-tour](https://github.com/init-co-jp/diff-tour) | 384 | `internal/generate/pi.go` | none matched |
| [fajarhide/contexere](https://github.com/fajarhide/contexere) | 381 | `plugins/pi/index.ts` | none matched |
| [clay-good/OpenLore](https://github.com/clay-good/OpenLore) | 371 | `src/pi/extension.ts` | none matched |
| [jiangmuran/vibepanel](https://github.com/jiangmuran/vibepanel) | 365 | `internal/usage/pi.go` | no guide found |
| [vercel-labs/durable-harness](https://github.com/vercel-labs/durable-harness) | 349 | `apps/cloudflare/src/pi.ts` | issue-first |
| [7df-lab/devo](https://github.com/7df-lab/devo) | 347 | `crates/protocol/src/native/pi.rs` | issue-first |
| [Nwflower/dsh-chat-import](https://github.com/Nwflower/dsh-chat-import) | 335 | `lib/convert/pi.mjs` | closes-outside-PRs |
| [dedene/zentty](https://github.com/dedene/zentty) | 333 | `ZenttyResources/pi/extensions/zentty-pi-zentty.js` | CLA |
| [cloveric/tarobird](https://github.com/cloveric/tarobird) | 332 | `src/gateway/pi-session.ts` | no guide found |
| [hristo2612/jinn](https://github.com/hristo2612/jinn) | 329 | `packages/jinn/src/engines/pi.ts` | none matched |
| [powerfooI/roamgate](https://github.com/powerfooI/roamgate) | 328 | `server/src/assistant/pi-driver.ts` | none matched |
| [enola-labs/enola](https://github.com/enola-labs/enola) | 321 | `pkg/install/pi.go` | issue-first |
| [MicTx/spec-harness](https://github.com/MicTx/spec-harness) | 318 | `hooks/shims/pi.ts` | none matched |
| [zickrian/isle](https://github.com/zickrian/isle) | 313 | `crates/isle-daemon/src/assistant/pi.rs` | none matched |
| [kryptamine/herdr-auto-title](https://github.com/kryptamine/herdr-auto-title) | 306 | `internal/resolver/pi.go` | issue-first |
| [wevm/curl.md](https://github.com/wevm/curl.md) | 296 | `plugins/pi/src/ui.ts` | none matched |
| [murray17/rovai-ai](https://github.com/murray17/rovai-ai) | 285 | `crates/rovai-core/src/pi.rs` | issue-first |
| [speakeasy-api/gram](https://github.com/speakeasy-api/gram) | 282 | `hooks/relay/pi.go` | none matched |
| [prassanna-ravishankar/repowire](https://github.com/prassanna-ravishankar/repowire) | 280 | `daemon-go/cli/assets/pi.ts` | none matched |
| [steerlabs/opensteer](https://github.com/steerlabs/opensteer) | 278 | `packages/harness-pi/src/pi-driver.ts` | none matched |
| [wellwelwel/lagune](https://github.com/wellwelwel/lagune) | 273 | `src/types/pi.ts` | none matched |
| [alibaba/loongsuite-pilot](https://github.com/alibaba/loongsuite-pilot) | 271 | `assets/plugins/pi-coding-agent/index.mjs` | no guide found |
| [orbi-build/orbi](https://github.com/orbi-build/orbi) | 263 | `src/orbi/pi_session.py` | issue-first |
| [skaft-software/octet](https://github.com/skaft-software/octet) | 255 | `crates/octet-coding-agent/src/tui/theme/pi.rs` | issue-first, AI-rules |
| [claudioemmanuel/squeez](https://github.com/claudioemmanuel/squeez) | 253 | `src/hosts/pi.rs` | CLA |
| [epilande/ccmux](https://github.com/epilande/ccmux) | 250 | `src/plugins/pi/ccmux.js` | issue-first |
| [aeroxy/ast-bro](https://github.com/aeroxy/ast-bro) | 248 | `src/installers/pi.rs` | no guide found |
| [dimetron/pi-go](https://github.com/dimetron/pi-go) | 232 | `cmd/pi/main.go` | none matched |
| [fy0/CodeKanban](https://github.com/fy0/CodeKanban) | 227 | `service/websession/pi_rpc.go` | no guide found |
| [amirfish1/claude-command-center](https://github.com/amirfish1/claude-command-center) | 224 | `ccc_server/pi.py` | CLA, issue-first |
| [agentlogs/agentlogs](https://github.com/agentlogs/agentlogs) | 214 | `packages/pi/index.ts` | no guide found |
| [VibePod/vibepod-cli](https://github.com/VibePod/vibepod-cli) | 202 | `src/vibepod/resources/herdr/pi/extensions/herdr-agent-state.ts` | no guide found |
| [wtfzambo/spotme](https://github.com/wtfzambo/spotme) | 200 | `src/pi.ts` | no guide found |
| [illegalstudio/lazyagent](https://github.com/illegalstudio/lazyagent) | 198 | `internal/pi/jsonl.go` | no guide found |
| [verseles/codewalk](https://github.com/verseles/codewalk) | 191 | `plan/harness-src/pi/rpc-types.ts` | none matched |
| [xhluca/session-migrate](https://github.com/xhluca/session-migrate) | 191 | `src/session_migrate/formats/pi.py` | none matched |
| [wemux-ai/wemux](https://github.com/wemux-ai/wemux) | 188 | `apps/worker/src/execution/pi-runner.ts` | none matched |
| [Aaryan-Kapoor/it](https://github.com/Aaryan-Kapoor/it) | 179 | `e2e/apps/pi.mjs` | CLA |
| [sammcj/agentic-coding](https://github.com/sammcj/agentic-coding) | 174 | `Pi/extensions/usage.ts` | no guide found |
| [sstraus/tuicommander](https://github.com/sstraus/tuicommander) | 174 | `src-tauri/src/provider_quota/pi.rs` | closes-outside-PRs, issue-first, AI-rules |
| [SouthBridgeAI/hankweave-runtime](https://github.com/SouthBridgeAI/hankweave-runtime) | 171 | `shims/pi/index.js` | no guide found |
| [supabitapp/supaterm-legacy](https://github.com/supabitapp/supaterm-legacy) | 171 | `apps/mac/supaterm/Resources/AgentDetection/pi.toml` | no guide found |
| [levi-qiao/herdr-agent-usage](https://github.com/levi-qiao/herdr-agent-usage) | 167 | `src/pi.rs` | none matched |
| [syabro/rejudge](https://github.com/syabro/rejudge) | 166 | `bench/pi_agent.py` | none matched |
| [subinium/agf](https://github.com/subinium/agf) | 164 | `src/scanner/pi.rs` | no guide found |
| [rustykuntz/clideck](https://github.com/rustykuntz/clideck) | 162 | `src/pi-provider.js` | issue-first |
| [st0012/cctop](https://github.com/st0012/cctop) | 161 | `plugins/pi/cctop.ts` | none matched |
| [Edward-lyz/codex-mixin](https://github.com/Edward-lyz/codex-mixin) | 159 | `src/infra/clients/pi.rs` | none matched |
| [ShawTim/gemini-app2api](https://github.com/ShawTim/gemini-app2api) | 159 | `extensions/pi/auth.js` | none matched |
| [Dicklesworthstone/skillranker](https://github.com/Dicklesworthstone/skillranker) | 150 | `src/context/pi.rs` | no guide found |
| [mycelium-io/mycelium](https://github.com/mycelium-io/mycelium) | 150 | `fastapi-backend/app/services/pi_session.py` | no guide found |
| [AIDotNet/pi.net](https://github.com/AIDotNet/pi.net) | 135 | `src/Pi.Agent/Agent.cs` | no guide found |
| [eclipse-enclave/enclave](https://github.com/eclipse-enclave/enclave) | 127 | `extensions/tools/pi/install.sh` | AI-rules |
| [Sunshow/droidgear](https://github.com/Sunshow/droidgear) | 126 | `src/components/pi/index.ts` | none matched |
| [FJRG2007/polaris](https://github.com/FJRG2007/polaris) | 121 | `dashboard/apps/streamdeck/io.github.fjrg2007.polaris.sdPlugin/ui/pi.js` | none matched |
| [iii-hq/workers](https://github.com/iii-hq/workers) | 120 | `pi/index.mjs` | no guide found |
| [ai-historian/chronos](https://github.com/ai-historian/chronos) | 116 | `chronos-vscode/src/rpc/pi-rpc-session.ts` | no guide found |
| [hmajid2301/nixicle](https://github.com/hmajid2301/nixicle) | 115 | `modules/aspects/ai/pi-coding-agent/extensions/db.ts` | no guide found |
| [youdotcom-oss/agent-skills](https://github.com/youdotcom-oss/agent-skills) | 111 | `packages/pi/main.ts` | no guide found |
| [Agents365-ai/365-skills](https://github.com/Agents365-ai/365-skills) | 108 | `plugins/pi-plugin-cc/scripts/lib/pi.mjs` | no guide found |
| [OktoLabsAI/okto-nexus](https://github.com/OktoLabsAI/okto-nexus) | 108 | `frontend/src/runtimePresentation/pi.ts` | none matched |
| [AcSunday/cocogem](https://github.com/AcSunday/cocogem) | 104 | `internal/nativecli/pi.go` | none matched |
| [Tresnanda/kybern](https://github.com/Tresnanda/kybern) | 103 | `crates/kybern-drivers/src/pi.rs` | none matched |
| [preloop/preloop](https://github.com/preloop/preloop) | 97 | `runtime-plugins/harness-preloop/pi.mjs` | none matched |
| [cobra91/better-ccusage](https://github.com/cobra91/better-ccusage) | 95 | `apps/better-ccusage/src/pi-adapter.ts` | no guide found |
| [hivecommons/hive](https://github.com/hivecommons/hive) | 95 | `bin/pi-backend.js` | AI-rules |
| [mavam/webfox](https://github.com/mavam/webfox) | 94 | `src/pi.ts` | no guide found |
| [IvoryHeart/herdr-world](https://github.com/IvoryHeart/herdr-world) | 92 | `server/src/assistant/pi-driver.ts` | none matched |
| [MeLlamoPablo/SpainAssist](https://github.com/MeLlamoPablo/SpainAssist) | 91 | `tools/trace-viewer/src/lib/pi.ts` | no guide found |
| [paleo/alignfirst](https://github.com/paleo/alignfirst) | 91 | `packages/aligndev/src/code/pi-agent.ts` | no guide found |
| [soulvon/AnyBridge](https://github.com/soulvon/AnyBridge) | 89 | `src-tauri/src/commands/platforms/pi.rs` | no guide found |
| [donvito/agent-monitor](https://github.com/donvito/agent-monitor) | 87 | `src/traces/pi.ts` | no guide found |
| [spacedock-dev/spacedock](https://github.com/spacedock-dev/spacedock) | 87 | `internal/cli/pi.go` | none matched |
| [drolosoft/cmux-resurrect](https://github.com/drolosoft/cmux-resurrect) | 85 | `internal/detect/pi.go` | none matched |
| [wilbeibi/catchup](https://github.com/wilbeibi/catchup) | 85 | `internal/piagent/piagent.go` | no guide found |
| [kunickiaj/codemem](https://github.com/kunickiaj/codemem) | 84 | `packages/core/src/pi-hooks.ts` | none matched |
| [aliengiraffe/rhizome](https://github.com/aliengiraffe/rhizome) | 82 | `plugins/pi/rhizome.js` | none matched |
| [edmundmiller/dotfiles](https://github.com/edmundmiller/dotfiles) | 80 | `overlays/pi/update.py` | no guide found |
| [open-artifacts-ai/open-artifacts](https://github.com/open-artifacts-ai/open-artifacts) | 80 | `packages/bus-daemon/src/transports/pi.ts` | none matched |
| [aytzey/showagent](https://github.com/aytzey/showagent) | 74 | `internal/session/pi.go` | none matched |
| [lemoncrow-lab/lemoncrow](https://github.com/lemoncrow-lab/lemoncrow) | 71 | `src/lemoncrow/gateway/hosts/session_parsers/pi.py` | CLA, AI-rules |
| [RealDealCPA-VR/Iron-Jarvis](https://github.com/RealDealCPA-VR/Iron-Jarvis) | 70 | `src/iron_jarvis/hosted/pi.py` | no guide found |
| [Sanne/incus-spawn](https://github.com/Sanne/incus-spawn) | 68 | `cli/src/main/resources/mcp/pi-runner.cjs` | none matched |
| [ric03uec/clawrium](https://github.com/ric03uec/clawrium) | 68 | `src/clawrium/core/pi.py` | none matched |
| [ebibibi/ebi-agent-chat-relay](https://github.com/ebibibi/ebi-agent-chat-relay) | 68 | `claude_code_core/pi_runner.py` | CLA, AI-rules |
| [akillness/jeo-skills](https://github.com/akillness/jeo-skills) | 63 | `jev/plugins/pi/index.mjs` | no guide found |
| [Cedr1cSun/chord-cli](https://github.com/Cedr1cSun/chord-cli) | 62 | `src/pi/extensions/chord.ts` | none matched |
| [X-T-E-R/kiki](https://github.com/X-T-E-R/kiki) | 62 | `packages/agent-core-v2/src/app/pluginImport/builtin/rules/pi.mjs` | issue-first, AI-rules |
| [pierre-borckmans/clove](https://github.com/pierre-borckmans/clove) | 62 | `crates/clove-core/src/plugins/pi.js` | none matched |
| [rexleimo/aios](https://github.com/rexleimo/aios) | 62 | `scripts/lib/clients/pi/usage-tap.mjs` | no guide found |
| [0xSero/alleycat](https://github.com/0xSero/alleycat) | 58 | `crates/bridge-conformance/src/targets/pi.rs` | no guide found |
| [jt-wang/herdr-anywhere](https://github.com/jt-wang/herdr-anywhere) | 57 | `companion/internal/chat/pi/omp.go` | none matched |
| [timwuhaotian/killi](https://github.com/timwuhaotian/killi) | 56 | `crates/killi/src/config/import/pi.rs` | no guide found |
| [Vancci-sloth/Sloth](https://github.com/Vancci-sloth/Sloth) | 55 | `server/pi.ts` | none matched |
| [Andrea-Cavallo/adOmnia](https://github.com/Andrea-Cavallo/adOmnia) | 54 | `internal/pi/agent.go` | none matched |
| [sorafujitani/ccsession](https://github.com/sorafujitani/ccsession) | 54 | `internal/pi/pi.go` | none matched |
| [starswallow/lessloc](https://github.com/starswallow/lessloc) | 54 | `pi/extension.js` | issue-first |
| [Kanevry/session-orchestrator](https://github.com/Kanevry/session-orchestrator) | 53 | `pi/extensions/session-orchestrator.ts` | none matched |
| [SuperWheel/dsh-cliworker-now](https://github.com/SuperWheel/dsh-cliworker-now) | 53 | `src/host/cli-management/artifacts/pi.ts` | no guide found |
| [gvkhosla/compound-engineering-pi](https://github.com/gvkhosla/compound-engineering-pi) | 52 | `src/sync/pi.ts` | no guide found |
| [pattont/RexAgentRestore](https://github.com/pattont/RexAgentRestore) | 52 | `share/rex-agent-restore/plugins/pi.ts` | no guide found |
| [adnanyogi88-dev/paperclip](https://github.com/adnanyogi88-dev/paperclip) | 0 | `packages/paperclip-runner/test-fixtures/pi-acp/fake-pi.mjs` | none matched |

## C. Several agents but no Pi file, 500 or more stars (247)

A Typo change here would be a new integration, for example over ACP.
Another 481 repositories under 500 stars matched this pattern and are not listed.

| Repository | Stars | File to look at | Contribution wording |
|---|---:|---|---|
| [anomalyco/opencode](https://github.com/anomalyco/opencode) | 230,241 | `packages/sdk/src/opencode.ts` | AI-rules |
| [nextlevelbuilder/ui-ux-pro-max-skill](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill) | 156,361 | `cli/assets/templates/platforms/codex.json` | closes-outside-PRs |
| [headroomlabs-ai/headroom](https://github.com/headroomlabs-ai/headroom) | 81,207 | `headroom/audit/codex.py` | closes-outside-PRs, issue-first |
| [cline/cline](https://github.com/cline/cline) | 72,011 | `sdk/packages/core/src/auth/codex.ts` | AI-rules |
| [code-yeongyu/oh-my-openagent](https://github.com/code-yeongyu/oh-my-openagent) | 71,230 | `packages/omo-opencode/src/cli/doctor/checks/codex.ts` | AI-rules |
| [mem0ai/mem0](https://github.com/mem0ai/mem0) | 69,758 | `integrations/claude-code-plugin/adapters/claude/hook.py` | closes-outside-PRs, CLA, issue-first |
| [ayghri/i-have-adhd](https://github.com/ayghri/i-have-adhd) | 63,151 | `.github/workflows/claude.yml` | issue-first |
| [bojieli/ai-agent-book](https://github.com/bojieli/ai-agent-book) | 60,428 | `chapter2/prompt-engineering/tau_bench/model_utils/model/claude.py` | no guide found |
| [router-for-me/CLIProxyAPI](https://github.com/router-for-me/CLIProxyAPI) | 59,781 | `sdk/auth/codex.go` | no guide found |
| [zhayujie/CowAgent](https://github.com/zhayujie/CowAgent) | 48,151 | `cli/commands/codex.py` | none matched |
| [Wei-Shaw/sub2api](https://github.com/Wei-Shaw/sub2api) | 46,836 | `frontend/src/api/codex.ts` | no guide found |
| [codewhale-hq/Codewhale](https://github.com/codewhale-hq/Codewhale) | 41,220 | `crates/plugins/src/marketplace/parsers/codex.rs` | issue-first, AI-rules |
| [can1357/oh-my-pi](https://github.com/can1357/oh-my-pi) | 40,226 | `packages/catalog/src/wire/codex.ts` | closes-outside-PRs, CLA, AI-rules |
| [block/buzz](https://github.com/block/buzz) | 37,853 | `desktop/src-tauri/src/managed_agents/config_bridge/codex.rs` | CLA, issue-first, AI-rules |
| [continuedev/continue](https://github.com/continuedev/continue) | 36,592 | `core/llm/templates/edit/claude.ts` | CLA |
| [Twigpine/openclaude](https://github.com/Twigpine/openclaude) | 34,606 | `src/integrations/models/opencode.ts` | closes-outside-PRs, issue-first, AI-rules |
| [davila7/claude-code-templates](https://github.com/davila7/claude-code-templates) | 34,532 | `dashboard/public/component-content/skills/development/codex.json` | none matched |
| [zeroclaw-labs/zeroclaw](https://github.com/zeroclaw-labs/zeroclaw) | 33,654 | `src/tools/codex_cli.rs` | CLA, AI-rules |
| [BigPizzaV3/CodexPlusPlus](https://github.com/BigPizzaV3/CodexPlusPlus) | 33,451 | `crates/codex-plus-core/src/gateway/opencode.rs` | none matched |
| [trycua/cua](https://github.com/trycua/cua) | 33,413 | `libs/cua/crates/cua-agent-threads/src/codex.rs` | CLA, AI-rules |
| [oraios/serena](https://github.com/oraios/serena) | 31,856 | `src/serena/resources/config/contexts/codex.yml` | CLA, issue-first |
| [jackwener/OpenCLI](https://github.com/jackwener/OpenCLI) | 31,511 | `clis/claude/ask.js` | none matched |
| [QwenLM/qwen-code](https://github.com/QwenLM/qwen-code) | 31,059 | `packages/cua-driver/examples/agent-sdks/codex_agent.py` | none matched |
| [mastra-ai/mastra](https://github.com/mastra-ai/mastra) | 29,925 | `integrations/opencode/turbo.json` | none matched |
| [nrwl/nx](https://github.com/nrwl/nx) | 29,498 | `opencode.json` | none matched |
| [gastownhall/beads](https://github.com/gastownhall/beads) | 29,259 | `cmd/bd/codex_hook.go` | closes-outside-PRs, AI-rules |
| [OthmanAdi/planning-with-files](https://github.com/OthmanAdi/planning-with-files) | 28,308 | `hooks/codex-hooks.json` | none matched |
| [Kilo-Org/kilocode](https://github.com/Kilo-Org/kilocode) | 28,169 | `packages/opencode/src/plugin/openai/codex.ts` | closes-outside-PRs, AI-rules |
| [onlook-dev/onlook](https://github.com/onlook-dev/onlook) | 28,085 | `packages/events/src/codex.ts` | issue-first |
| [xai-org/grok-build](https://github.com/xai-org/grok-build) | 27,987 | `crates/codegen/xai-grok-foreign-sessions/src/codex/db.rs` | CLA |
| [citrolabs/ego-lite](https://github.com/citrolabs/ego-lite) | 25,167 | `tools/linear-autofix/src/codex.mjs` | none matched |
| [1jehuang/jcode](https://github.com/1jehuang/jcode) | 22,181 | `crates/jcode-base/src/auth/codex.rs` | issue-first, AI-rules |
| [andrewyng/openworker](https://github.com/andrewyng/openworker) | 19,729 | `coworker/providers/codex_provider.py` | issue-first |
| [langbot-app/LangBot](https://github.com/langbot-app/LangBot) | 19,297 | `plugins/Runner/codex-agent/main.py` | CLA, issue-first |
| [lidge-jun/opencodex](https://github.com/lidge-jun/opencodex) | 18,825 | `src/codex/home.ts` | closes-outside-PRs, issue-first |
| [siteboon/claudecodeui](https://github.com/siteboon/claudecodeui) | 14,859 | `server/modules/providers/list/codex/codex-cli.ts` | none matched |
| [browseros-ai/BrowserOS](https://github.com/browseros-ai/BrowserOS) | 14,546 | `packages/browseros-agent/apps/app/components/ui/svgs/opencode.tsx` | CLA |
| [CodebuffAI/freebuff](https://github.com/CodebuffAI/freebuff) | 14,390 | `common/src/codex/questions.ts` | none matched |
| [openchamber/openchamber](https://github.com/openchamber/openchamber) | 13,424 | `packages/web/server/lib/quota/providers/codex.ts` | none matched |
| [Nasiko-Labs/nasiko](https://github.com/Nasiko-Labs/nasiko) | 11,913 | `cli/src/commands/codex.rs` | issue-first |
| [langchain-ai/open-swe](https://github.com/langchain-ai/open-swe) | 11,275 | `openswe/codex/__init__.py` | no guide found |
| [NoeFabris/opencode-antigravity-auth](https://github.com/NoeFabris/opencode-antigravity-auth) | 11,114 | `src/plugin/transform/claude.ts` | no guide found |
| [l0ng-ai/openidea](https://github.com/l0ng-ai/openidea) | 10,814 | `crates/ide-agent/src/native/codex/mod.rs` | none matched |
| [superplanehq/superplane](https://github.com/superplanehq/superplane) | 10,248 | `test/support/codex.go` | issue-first |
| [Fei-Craft/DS-Bot](https://github.com/Fei-Craft/DS-Bot) | 9,442 | `ds-bot/src/host/local-agents/codex.js` | issue-first, AI-rules |
| [homarr-labs/dashboard-icons](https://github.com/homarr-labs/dashboard-icons) | 9,191 | `meta/codex.json` | none matched |
| [zenstory-ai/oh-story-claudecode](https://github.com/zenstory-ai/oh-story-claudecode) | 9,028 | `skills/story-setup/references/codex/hooks/hooks.json` | none matched |
| [zai-org/ZCode](https://github.com/zai-org/ZCode) | 8,991 | `packages/desktop/src/main/mcpUserDirectory/opencode.ts` | no guide found |
| [alphaXiv/OpenResearch](https://github.com/alphaXiv/OpenResearch) | 8,595 | `src/local/codex.rs` | no guide found |
| [ccch1mneyyy/dsh-TUI](https://github.com/ccch1mneyyy/dsh-TUI) | 8,473 | `src/backends/codex/text.ts` | no guide found |
| [repowise-dev/repowise](https://github.com/repowise-dev/repowise) | 8,400 | `plugins/codex/.mcp.json` | AI-rules |
| [tbphp/gpt-load](https://github.com/tbphp/gpt-load) | 7,250 | `internal/channel/modules/codex.go` | issue-first |
| [Anil-matcha/suparagent](https://github.com/Anil-matcha/suparagent) | 7,230 | `backend/app/services/codex_adapter.py` | none matched |
| [KKKKhazix/agent-autoloop](https://github.com/KKKKhazix/agent-autoloop) | 6,916 | `plugins/codex/agent.ts` | none matched |
| [liliMozi/openhanako](https://github.com/liliMozi/openhanako) | 6,893 | `lib/providers/opencode.ts` | none matched |
| [stagewise-io/stagewise](https://github.com/stagewise-io/stagewise) | 6,837 | `apps/browser/src/backend/agents/providers/codex/usage.ts` | none matched |
| [Q00/ouroboros](https://github.com/Q00/ouroboros) | 6,396 | `src/ouroboros/codex/home.py` | issue-first |
| [EverMind-AI/Raven](https://github.com/EverMind-AI/Raven) | 6,380 | `raven/acp_client/acp_dialects/codex.py` | none matched |
| [awslabs/aidlc-workflows](https://github.com/awslabs/aidlc-workflows) | 6,335 | `harness/codex/emit.ts` | AI-rules |
| [PawanOsman/OpenCursor](https://github.com/PawanOsman/OpenCursor) | 6,048 | `src/agent/oauth/codex.ts` | no guide found |
| [rllm-org/rllm](https://github.com/rllm-org/rllm) | 5,936 | `rllm/harnesses/codex.py` | none matched |
| [tuist/tuist](https://github.com/tuist/tuist) | 5,870 | `condukt/lib/condukt/agent_runtimes/codex.ex` | CLA |
| [the-open-agent/openagent](https://github.com/the-open-agent/openagent) | 5,761 | `model/opencode.go` | none matched |
| [KnockOutEZ/wigolo](https://github.com/KnockOutEZ/wigolo) | 5,568 | `src/cli/agents/codex.ts` | CLA, issue-first |
| [Waishnav/devspace](https://github.com/Waishnav/devspace) | 5,553 | `src/tool-surfaces/codex.ts` | issue-first |
| [looplj/axonhub](https://github.com/looplj/axonhub) | 5,503 | `internal/server/api/codex.go` | no guide found |
| [linuxhsj/openclaw-zero-token](https://github.com/linuxhsj/openclaw-zero-token) | 5,217 | `opencode/api.ts` | AI-rules |
| [omnirush-ai/omnirush-gui](https://github.com/omnirush-ai/omnirush-gui) | 5,145 | `.opencode/opencode.json` | CLA |
| [darrenhinde/OpenAgentsControl](https://github.com/darrenhinde/OpenAgentsControl) | 4,995 | `.opencode/opencode.json` | no guide found |
| [nexu-io/html-video](https://github.com/nexu-io/html-video) | 4,957 | `packages/runtime/src/defs/codex.ts` | CLA |
| [dagucloud/dagu](https://github.com/dagucloud/dagu) | 4,725 | `.github/opencode/package.json` | none matched |
| [JetBrains/koog](https://github.com/JetBrains/koog) | 4,676 | `agents/agents-cli/src/commonMain/kotlin/ai/koog/agents/cli/codex/CodexCliConfig.kt` | none matched |
| [kungfu-systems/kungfu](https://github.com/kungfu-systems/kungfu) | 4,542 | `framework/core/src/python/kungfu/rewind/cost/codex.py` | CLA |
| [nyldn/claude-octopus](https://github.com/nyldn/claude-octopus) | 4,522 | `vendors/ui-ux-pro-max-skill/src/ui-ux-pro-max/templates/platforms/codex.json` | none matched |
| [microsoft/apm](https://github.com/microsoft/apm) | 4,489 | `src/apm_cli/adapters/client/codex.py` | none matched |
| [zgsm-ai/costrict](https://github.com/zgsm-ai/costrict) | 4,464 | `src/api/providers/claude-code.ts` | none matched |
| [zvec-ai/zvec-grep](https://github.com/zvec-ai/zvec-grep) | 4,394 | `benchmarks/browse-comp-plus/zg_bench/codex.py` | none matched |
| [seakee/CPA-Manager-Plus](https://github.com/seakee/CPA-Manager-Plus) | 4,115 | `apps/web/src/utils/plans/providers/codex.ts` | none matched |
| [anymorph-ai/Claudable](https://github.com/anymorph-ai/Claudable) | 4,050 | `lib/services/cli/codex.ts` | no guide found |
| [code-yeongyu/lazycodex](https://github.com/code-yeongyu/lazycodex) | 3,969 | `plugins/omo/components/lsp/src/codex-hook.ts` | no guide found |
| [tutti-os/tutti](https://github.com/tutti-os/tutti) | 3,960 | `packages/agent/runtimeprep/codex.go` | none matched |
| [graykode/abtop](https://github.com/graykode/abtop) | 3,890 | `src/collector/codex.rs` | no guide found |
| [foryourhealth111-pixel/Vibe-Skills](https://github.com/foryourhealth111-pixel/Vibe-Skills) | 3,856 | `adapters/codex/closure.json` | issue-first |
| [gotalab/cc-sdd](https://github.com/gotalab/cc-sdd) | 3,785 | `tools/cc-sdd/templates/manifests/codex.json` | no guide found |
| [nextlevelbuilder/goclaw](https://github.com/nextlevelbuilder/goclaw) | 3,726 | `internal/providers/codex.go` | none matched |
| [open-inspect/background-agents](https://github.com/open-inspect/background-agents) | 3,515 | `packages/sandbox-runtime/src/sandbox_runtime/harness/codex/env.py` | none matched |
| [0xsline/OpenChatCut](https://github.com/0xsline/OpenChatCut) | 3,423 | `shared/codex-agent.ts` | no guide found |
| [xpf0000/FlyEnv](https://github.com/xpf0000/FlyEnv) | 3,395 | `src/lang/ar/codex.json` | no guide found |
| [mikeyobrien/ralph-orchestrator](https://github.com/mikeyobrien/ralph-orchestrator) | 3,217 | `presets/minimal/codex.yml` | none matched |
| [SynkraAI/aiox-core](https://github.com/SynkraAI/aiox-core) | 3,156 | `tests/claude/subagent-governance.test.js` | none matched |
| [aoci-spec/aoci-code](https://github.com/aoci-spec/aoci-code) | 3,144 | `internal/hooks/codex.go` | none matched |
| [Yeachan-Heo/gajae-code](https://github.com/Yeachan-Heo/gajae-code) | 3,134 | `packages/ai/src/utils/discovery/codex.ts` | none matched |
| [openlit/openlit](https://github.com/openlit/openlit) | 3,113 | `cli/internal/coding/hook/codex/codex.go` | issue-first |
| [Pinvou/pinvou-agent](https://github.com/Pinvou/pinvou-agent) | 3,048 | `pinvou3-app/src/features/codex/acp-state.js` | issue-first |
| [Vexa-ai/vexa](https://github.com/Vexa-ai/vexa) | 3,027 | `core/agent/llm/codex.py` | CLA |
| [zilliztech/memsearch](https://github.com/zilliztech/memsearch) | 2,970 | `plugins/codex/hooks/stop.sh` | none matched |
| [sahibzada-allahyar/Formal-Verification-RSI](https://github.com/sahibzada-allahyar/Formal-Verification-RSI) | 2,926 | `adapters/opencode/package.json` | no guide found |
| [digitalsamba/agent-video-toolkit](https://github.com/digitalsamba/agent-video-toolkit) | 2,881 | `codex/migration_map.json` | issue-first, AI-rules |
| [felinics/Memoh](https://github.com/felinics/Memoh) | 2,834 | `internal/agent/runtime/external/codex/conn.go` | none matched |
| [Draculabo/AntigravityManager](https://github.com/Draculabo/AntigravityManager) | 2,625 | `src/modules/proxy-gateway/ipc/opencode-adapter.ts` | issue-first |
| [eneskirca/nodeterm](https://github.com/eneskirca/nodeterm) | 2,594 | `src/core/codex-cli.ts` | none matched |
| [777genius/agent-teams-ai](https://github.com/777genius/agent-teams-ai) | 2,592 | `src/features/recent-projects/main/infrastructure/codex/CodexAppServerClient.ts` | CLA, AI-rules |
| [jnMetaCode/agency-orchestrator](https://github.com/jnMetaCode/agency-orchestrator) | 2,516 | `src/connectors/codex-cli.ts` | none matched |
| [doop-design/doop](https://github.com/doop-design/doop) | 2,437 | `desktop/src-tauri/src/codex.rs` | CLA |
| [cytostack/openwolf](https://github.com/cytostack/openwolf) | 2,407 | `src/agents/codex.ts` | none matched |
| [tractorjuice/arc-kit](https://github.com/tractorjuice/arc-kit) | 2,293 | `tests/codex/test_codex_extension.py` | none matched |
| [atomicstrata/llm-wiki-compiler](https://github.com/atomicstrata/llm-wiki-compiler) | 2,291 | `src/adapters/codex.ts` | none matched |
| [memorax-ai/memorax-code](https://github.com/memorax-ai/memorax-code) | 2,291 | `scripts/ci/codex/codex-setup-pty.mjs` | none matched |
| [bergside/typeui](https://github.com/bergside/typeui) | 2,289 | `plugins/codex/typeui/.mcp.json` | no guide found |
| [microsoft/intelligent-terminal](https://github.com/microsoft/intelligent-terminal) | 2,289 | `tools/wta/src/usage/providers/codex.rs` | closes-outside-PRs |
| [getkimchi/kimchi](https://github.com/getkimchi/kimchi) | 2,288 | `src/commands/codex.ts` | closes-outside-PRs, CLA, issue-first |
| [LeoYeAI/agent-master-skills](https://github.com/LeoYeAI/agent-master-skills) | 2,232 | `skills/shift/personas/CODEX.yaml` | no guide found |
| [uber/ADR](https://github.com/uber/ADR) | 2,155 | `Sensor/adr_sensor/parsers/codex_parser.py` | CLA |
| [agentes-chat/agentes-chat](https://github.com/agentes-chat/agentes-chat) | 2,131 | `packages/engine/src/brains/codex.ts` | CLA, issue-first, AI-rules |
| [Paca-AI/paca](https://github.com/Paca-AI/paca) | 2,120 | `services/agent-runner/internal/executor/providercli/codex.go` | none matched |
| [RedPlanetHQ/core](https://github.com/RedPlanetHQ/core) | 2,031 | `apps/webapp/app/components/icons/codex.tsx` | no guide found |
| [Besty0728/Unity-Skills](https://github.com/Besty0728/Unity-Skills) | 1,980 | `SkillsForUnity/Evaluation~/usk_eval/usage/codex.py` | none matched |
| [AMAP-ML/LongHorizon-Harness](https://github.com/AMAP-ML/LongHorizon-Harness) | 1,902 | `src/lh_harness/adapters/codex.py` | no guide found |
| [a9gent/mindfs](https://github.com/a9gent/mindfs) | 1,888 | `server/internal/agent/codex/session.go` | no guide found |
| [unstablebuild/rune](https://github.com/unstablebuild/rune) | 1,854 | `internal/llm/codex/auth.go` | issue-first, AI-rules |
| [reason-machines/reason-network](https://github.com/reason-machines/reason-network) | 1,841 | `src/codex.rs` | none matched |
| [mex-memory/mex](https://github.com/mex-memory/mex) | 1,795 | `evaluate/adapters/agents/codex.mjs` | issue-first |
| [Twigpine/zero](https://github.com/Twigpine/zero) | 1,784 | `internal/providers/openai/codex.go` | closes-outside-PRs, issue-first, AI-rules |
| [spec-kitty/spec-kitty](https://github.com/spec-kitty/spec-kitty) | 1,749 | `src/specify_cli/tool_surface/bundles/codex.py` | none matched |
| [Get-Concord-AI/concord-mcp](https://github.com/Get-Concord-AI/concord-mcp) | 1,713 | `test/e2e/drivers/codex.ts` | none matched |
| [feiskyer/claude-code-settings](https://github.com/feiskyer/claude-code-settings) | 1,688 | `skills/skill-creator/scripts/platforms/codex.py` | none matched |
| [proxysoul/Empryo](https://github.com/proxysoul/Empryo) | 1,646 | `src/core/commands/codex.ts` | closes-outside-PRs, issue-first |
| [fujibee/agmsg](https://github.com/fujibee/agmsg) | 1,610 | `scripts/drivers/types/codex/_profile.sh` | issue-first |
| [tddworks/ClaudeBar](https://github.com/tddworks/ClaudeBar) | 1,604 | `Modules/Providers/Resources/Providers/codex.json` | none matched |
| [najmuzzaman-mohammad/gawkbot](https://github.com/najmuzzaman-mohammad/gawkbot) | 1,597 | `internal/provider/codex.go` | none matched |
| [RunanywhereAI/wally](https://github.com/RunanywhereAI/wally) | 1,570 | `src/codex/mod.rs` | none matched |
| [dirac-run/dirac](https://github.com/dirac-run/dirac) | 1,560 | `src/integrations/claude-code/run.ts` | AI-rules |
| [alibaba/skill-up](https://github.com/alibaba/skill-up) | 1,535 | `internal/agent/codex.go` | CLA, issue-first |
| [umputun/ralphex](https://github.com/umputun/ralphex) | 1,526 | `pkg/executor/codex.go` | AI-rules |
| [preset-io/agor](https://github.com/preset-io/agor) | 1,498 | `packages/core/src/models/codex.ts` | issue-first |
| [piperhex/remoteai](https://github.com/piperhex/remoteai) | 1,467 | `apps/desktop/src-tauri/src/open_code.rs` | issue-first |
| [amplifthq/openmeld](https://github.com/amplifthq/openmeld) | 1,439 | `runtime/adapters/codex/turbo.json` | issue-first, AI-rules |
| [cloudposse/atmos](https://github.com/cloudposse/atmos) | 1,423 | `pkg/ai/agent/opencode/client.go` | no guide found |
| [agentlas-ai/Agentlas-OS](https://github.com/agentlas-ai/Agentlas-OS) | 1,409 | `codex/marketplace.json` | no guide found |
| [elirantutia/vibeyard](https://github.com/elirantutia/vibeyard) | 1,396 | `src/main/codex-hooks.ts` | issue-first |
| [tomasz-tomczyk/crit](https://github.com/tomasz-tomczyk/crit) | 1,367 | `integrations/codex/plugin/crit/hooks/hooks.json` | issue-first |
| [ruc-datalab/EvoOntology](https://github.com/ruc-datalab/EvoOntology) | 1,366 | `plugins/claude-code/.mcp.json` | no guide found |
| [LiteLLM-Labs/litellm-agent-control-plane](https://github.com/LiteLLM-Labs/litellm-agent-control-plane) | 1,342 | `src/cli/codex.rs` | no guide found |
| [ix-infrastructure/Ix](https://github.com/ix-infrastructure/Ix) | 1,340 | `ix-cli/src/cli/hook/hosts/claude.ts` | none matched |
| [dohooo/helmor](https://github.com/dohooo/helmor) | 1,330 | `sidecar/src/codex/config.ts` | no guide found |
| [sentient-agi/EvoSkill](https://github.com/sentient-agi/EvoSkill) | 1,324 | `src/harness/codex/options.py` | no guide found |
| [caliber-ai-org/ai-setup](https://github.com/caliber-ai-org/ai-setup) | 1,321 | `src/writers/codex/index.ts` | none matched |
| [heardlabs/heard](https://github.com/heardlabs/heard) | 1,246 | `heard/adapters/codex.py` | none matched |
| [openqodex/openqodex](https://github.com/openqodex/openqodex) | 1,235 | `tests/golden/stand-ins/codex.cjs` | issue-first |
| [feimacode/open-design-agent-kit](https://github.com/feimacode/open-design-agent-kit) | 1,224 | `packages/codex/package.json` | none matched |
| [furkankly/zoetrope](https://github.com/furkankly/zoetrope) | 1,217 | `src/provider/codex/mod.rs` | no guide found |
| [flyl1u/fly-island](https://github.com/flyl1u/fly-island) | 1,164 | `src-tauri/src/agent_status/codex_hooks.rs` | no guide found |
| [DeepMyst/Mysti](https://github.com/DeepMyst/Mysti) | 1,163 | `src/providers/codex/CodexProvider.ts` | none matched |
| [erha19/ping-island](https://github.com/erha19/ping-island) | 1,152 | `PingIsland/Services/Codex/CodexRolloutParser.swift` | no guide found |
| [Agent-Field/SWE-AF](https://github.com/Agent-Field/SWE-AF) | 1,142 | `examples/agent-comparison/codex/src/cli.js` | none matched |
| [caozhiyuan/copilot-api](https://github.com/caozhiyuan/copilot-api) | 1,140 | `src/lib/auth/oauth/codex.ts` | no guide found |
| [localgpt-app/localgpt](https://github.com/localgpt-app/localgpt) | 1,133 | `spikes/egui-terminal/results/codex.json` | no guide found |
| [asklokesh/loki-mode](https://github.com/asklokesh/loki-mode) | 1,128 | `providers/opencode.sh` | closes-outside-PRs, CLA |
| [K9i-0/ccpocket](https://github.com/K9i-0/ccpocket) | 1,119 | `apps/mobile/lib/features/codex_session/codex_session_screen.dart` | issue-first, AI-rules |
| [ChatCut-Inc/agent-plugin](https://github.com/ChatCut-Inc/agent-plugin) | 1,107 | `codex/.mcp.json` | no guide found |
| [secfoo-com/secfoo](https://github.com/secfoo-com/secfoo) | 1,082 | `src/secfoo/agents/codex.py` | none matched |
| [kittors/CliRelay](https://github.com/kittors/CliRelay) | 1,070 | `sdk/auth/codex.go` | none matched |
| [opencrabs/opencrabs](https://github.com/opencrabs/opencrabs) | 1,035 | `src/brain/provider/codex_cli.rs` | closes-outside-PRs, issue-first, AI-rules |
| [opentabs-dev/opentabs](https://github.com/opentabs-dev/opentabs) | 1,035 | `plugins/claude/biome.json` | none matched |
| [alumnium-hq/alumnium](https://github.com/alumnium-hq/alumnium) | 1,027 | `packages/typescript/codex/package.json` | none matched |
| [MadAppGang/claudish](https://github.com/MadAppGang/claudish) | 1,021 | `packages/cli/src/auth/quota/sources/codex.ts` | no guide found |
| [nanocodexyz/nanocode](https://github.com/nanocodexyz/nanocode) | 1,008 | `crates/backends/codex/Cargo.toml` | no guide found |
| [repoprompt/repoprompt-ce](https://github.com/repoprompt/repoprompt-ce) | 1,002 | `ThirdPartyLicenses/codex/VOICE-SOURCES.json` | AI-rules |
| [rome-os/rome](https://github.com/rome-os/rome) | 1,002 | `packages/core/src/agent/infrastructure/model/codex/cli.ts` | none matched |
| [swamp-club/swamp](https://github.com/swamp-club/swamp) | 1,001 | `tools/swamp-eval/internal/providers/codex_cli.go` | closes-outside-PRs |
| [routatic/proxy](https://github.com/routatic/proxy) | 984 | `internal/client/opencode.go` | none matched |
| [markrahq/markra](https://github.com/markrahq/markra) | 983 | `packages/providers/src/compatibilities/claude.ts` | none matched |
| [hex/claude-council](https://github.com/hex/claude-council) | 970 | `scripts/providers/codex.sh` | no guide found |
| [gotempsh/temps](https://github.com/gotempsh/temps) | 953 | `crates/temps-ai-cli/src/codex.rs` | none matched |
| [unbrowse-ai/unbrowse](https://github.com/unbrowse-ai/unbrowse) | 953 | `integrations/codex/install.sh` | none matched |
| [AlmanacCode/codealmanac](https://github.com/AlmanacCode/codealmanac) | 952 | `archive/code/src/sync/discovery/codex.ts` | none matched |
| [keli-wen/agy-staff](https://github.com/keli-wen/agy-staff) | 944 | `bench/configs/codex/native.toml` | no guide found |
| [SethGammon/Citadel](https://github.com/SethGammon/Citadel) | 943 | `runtimes/codex/index.js` | none matched |
| [pocketpaw/pocketpaw](https://github.com/pocketpaw/pocketpaw) | 938 | `src/pocketpaw/agents/codex_cli.py` | closes-outside-PRs, issue-first, AI-rules |
| [voicetreelab/voicetree](https://github.com/voicetreelab/voicetree) | 931 | `packages/systems/voicetree-bootcamp/src/drivers/codex.ts` | no guide found |
| [vinhnx/VTCode](https://github.com/vinhnx/VTCode) | 921 | `crates/codegen/vtcode-config/src/codex.rs` | none matched |
| [cisco-ai-defense/defenseclaw](https://github.com/cisco-ai-defense/defenseclaw) | 918 | `internal/hookguard/codex.go` | none matched |
| [jrswab/axe](https://github.com/jrswab/axe) | 914 | `internal/provider/opencode.go` | none matched |
| [wecode-ai/Wegent](https://github.com/wecode-ai/Wegent) | 896 | `executor/src/agents/codex.rs` | none matched |
| [context-labs/whip](https://github.com/context-labs/whip) | 893 | `internal/mcp/opencode.go` | none matched |
| [juggler-ai/juggler](https://github.com/juggler-ai/juggler) | 878 | `cmd/juggler/providers/claudecode/doc.go` | CLA |
| [sno-ai/sno-station-skills](https://github.com/sno-ai/sno-station-skills) | 875 | `skills/M-build-and-rollout/ts-coder/overlay/codex/agents/openai.yaml` | CLA |
| [dstrml/wu](https://github.com/dstrml/wu) | 864 | `crates/agent_harness/src/codex.rs` | no guide found |
| [es617/claude-replay](https://github.com/es617/claude-replay) | 861 | `src/formats/codex.mjs` | issue-first |
| [phuryn/product-engineering](https://github.com/phuryn/product-engineering) | 857 | `agent-teams/skills/delegation/scripts/codex.py` | no guide found |
| [trailofbits/coop](https://github.com/trailofbits/coop) | 836 | `scripts/guest/codex.sh` | none matched |
| [AltimateAI/altimate-code](https://github.com/AltimateAI/altimate-code) | 824 | `packages/opencode/src/plugin/codex.ts` | closes-outside-PRs, issue-first, AI-rules |
| [Abilityai/trinity](https://github.com/Abilityai/trinity) | 822 | `docker/base-image/agent_server/services/claude_code.py` | none matched |
| [ReflexioAI/claude-smart](https://github.com/ReflexioAI/claude-smart) | 797 | `plugin/scripts/codex-hook.js` | no guide found |
| [kitfunso/hippo-memory](https://github.com/kitfunso/hippo-memory) | 796 | `scripts/token-eval/codex.mjs` | CLA |
| [kharmanskyi/open-steps](https://github.com/kharmanskyi/open-steps) | 793 | `evals/agents/codex.sh` | none matched |
| [samuelfaj/distill](https://github.com/samuelfaj/distill) | 783 | `crates/codegen/distill-foreign-sessions/src/codex/db.rs` | CLA |
| [zavora-ai/adk-rust](https://github.com/zavora-ai/adk-rust) | 779 | `adk-model/src/opencode/mod.rs` | none matched |
| [onllm-dev/onWatch](https://github.com/onllm-dev/onWatch) | 778 | `internal/agent/codex_agent.go` | none matched |
| [ruvnet/metaharness](https://github.com/ruvnet/metaharness) | 767 | `examples-packages/codex/package.json` | none matched |
| [B-M-Capital-Research/honeclaw](https://github.com/B-M-Capital-Research/honeclaw) | 751 | `agents/codex_cli/Cargo.toml` | none matched |
| [0xnyn/airship](https://github.com/0xnyn/airship) | 747 | `packages/core/src/providers/codex.ts` | none matched |
| [MobiusQuant/OpenMobius-skill](https://github.com/MobiusQuant/OpenMobius-skill) | 740 | `platforms/codex.yaml` | no guide found |
| [mgechev/skillgrade](https://github.com/mgechev/skillgrade) | 737 | `src/agents/codex.ts` | no guide found |
| [CodeZeno/Claude-Code-Usage-Monitor](https://github.com/CodeZeno/Claude-Code-Usage-Monitor) | 734 | `src/poller/codex.rs` | issue-first, AI-rules |
| [chekusu/wanman](https://github.com/chekusu/wanman) | 728 | `packages/runtime/src/codex-adapter.ts` | none matched |
| [copperheadhq/copperhead](https://github.com/copperheadhq/copperhead) | 727 | `src/agent/providers/codex.ts` | CLA |
| [dragonked2/alphacode](https://github.com/dragonked2/alphacode) | 709 | `src/alphacode_base/auth/codex.rs` | none matched |
| [GeminiLight/MindOS](https://github.com/GeminiLight/MindOS) | 708 | `packages/web/app/api/agent-runtimes/codex/models/route.ts` | no guide found |
| [openyak/openyak](https://github.com/openyak/openyak) | 695 | `app/src/main/runtime/codex.ts` | none matched |
| [ericrisco/rsc-harness](https://github.com/ericrisco/rsc-harness) | 690 | `skills/roast-me/tools/adapters/codex.py` | no guide found |
| [PrismorSec/prismor](https://github.com/PrismorSec/prismor) | 681 | `prismor/runtime/transcripts/adapters/codex.py` | none matched |
| [infragate/capa](https://github.com/infragate/capa) | 680 | `src/shared/providers/entries/codex.ts` | none matched |
| [ojuschugh1/sqz](https://github.com/ojuschugh1/sqz) | 680 | `opencode.json` | CLA |
| [Tura-AI/tura](https://github.com/Tura-AI/tura) | 668 | `crates/provider/src/llm/providers/codex.rs` | issue-first |
| [lemma-work/lemma-platform](https://github.com/lemma-work/lemma-platform) | 662 | `desktop/agent-host/src/normalize/codex.rs` | CLA |
| [ecomfe/tempad-dev](https://github.com/ecomfe/tempad-dev) | 660 | `agent-plugin/targets/codex/.mcp.json` | no guide found |
| [gglucass/headroom-desktop](https://github.com/gglucass/headroom-desktop) | 660 | `src-tauri/resources/opencode/index.js` | no guide found |
| [jingkaihe/matchlock](https://github.com/jingkaihe/matchlock) | 654 | `examples/codex/entrypoint.sh` | closes-outside-PRs, issue-first, AI-rules |
| [railwayapp/cli](https://github.com/railwayapp/cli) | 634 | `src/commands/cloud_agent/codex.py` | none matched |
| [lokicorvus/crosspet](https://github.com/lokicorvus/crosspet) | 629 | `integrations/codex/hooks.json` | no guide found |
| [HazAT/ultimate](https://github.com/HazAT/ultimate) | 628 | `extensions/claude-code/api.ts` | none matched |
| [lightonai/next-plaid](https://github.com/lightonai/next-plaid) | 626 | `colgrep/src/install/codex.rs` | no guide found |
| [qybaihe/mu](https://github.com/qybaihe/mu) | 626 | `packages/kyrn-judge/src/import/codex.ts` | issue-first |
| [Continuum-AI-Corp/OrcaPromptVault](https://github.com/Continuum-AI-Corp/OrcaPromptVault) | 620 | `Codex/codex-cli-gpt-6-tools.json` | none matched |
| [FerroxLabs/wayland](https://github.com/FerroxLabs/wayland) | 618 | `src/process/connectors/codex.ts` | closes-outside-PRs, CLA, issue-first |
| [berabuddies/Semia](https://github.com/berabuddies/Semia) | 614 | `packages/semia-plugins/codex/.codex-plugin/plugin.json` | CLA |
| [ooples/token-optimizer-mcp](https://github.com/ooples/token-optimizer-mcp) | 597 | `bench/live/codex.mjs` | none matched |
| [agnt-gg/agnt](https://github.com/agnt-gg/agnt) | 595 | `backend/tests/provider-oracle/goldens/claude-code.json` | closes-outside-PRs, issue-first |
| [pixtuoid/pixtuoid](https://github.com/pixtuoid/pixtuoid) | 595 | `crates/pixtuoid/src/install/codex.rs` | none matched |
| [autonomous-ai/lampOS](https://github.com/autonomous-ai/lampOS) | 594 | `runtimes/codex/hal.go` | issue-first |
| [ai-driven-dev/framework](https://github.com/ai-driven-dev/framework) | 590 | `cli/assets/configs/codex/config.toml` | none matched |
| [hiroppy/tmux-agent-sidebar](https://github.com/hiroppy/tmux-agent-sidebar) | 584 | `src/adapter/codex.rs` | no guide found |
| [mixpeek/amux](https://github.com/mixpeek/amux) | 579 | `skills/codex/scripts/codex-new.py` | none matched |
| [wavyrai/tmux-ide](https://github.com/wavyrai/tmux-ide) | 578 | `packages/daemon/src/tui/integrations/opencode.ts` | none matched |
| [VILA-Lab/FigMirror](https://github.com/VILA-Lab/FigMirror) | 575 | `scripts/figcopy_runner/codex.py` | no guide found |
| [orwa-mahmoud/nightshift](https://github.com/orwa-mahmoud/nightshift) | 558 | `plugins/nightshift/hooks/codex/pulse.sh` | AI-rules |
| [vicoa-ai/vicoa](https://github.com/vicoa-ai/vicoa) | 555 | `backend/src/vicoa/agents/codex_acp.py` | issue-first |
| [stormzhang/token-tracker](https://github.com/stormzhang/token-tracker) | 545 | `src/token_tracker/adapters/codex.py` | no guide found |
| [sunchaokun/PPT-Design-Skill](https://github.com/sunchaokun/PPT-Design-Skill) | 531 | `installer/platforms/codex.json` | no guide found |
| [sudoprivacy/sudocode](https://github.com/sudoprivacy/sudocode) | 524 | `rust/crates/api/src/providers/codex.rs` | closes-outside-PRs, CLA, AI-rules |
| [openvetta/open-vetta](https://github.com/openvetta/open-vetta) | 521 | `packages/ecosystem-adapter/src/codex/hooks/index.ts` | CLA, issue-first |
| [cclank/tokei](https://github.com/cclank/tokei) | 513 | `windows/src/cards/codex.tsx` | no guide found |
| [trina-app/trina-ax](https://github.com/trina-app/trina-ax) | 511 | `server/src/engine/codex.ts` | none matched |
| [aiskillstore/marketplace](https://github.com/aiskillstore/marketplace) | 508 | `skills/softaworks/codex/skill-report.json` | none matched |
| [GlitterKill/sdl-mcp](https://github.com/GlitterKill/sdl-mcp) | 503 | `templates/codex.json` | no guide found |
| [wenlan-app/wenlan](https://github.com/wenlan-app/wenlan) | 502 | `crates/wenlan-cli/src/commands/codex_hooks.rs` | none matched |

## D. Pi appears only in docs, skills or config folders (50)

[affaan-m/ECC](https://github.com/affaan-m/ECC), [JuliusBrussee/caveman](https://github.com/JuliusBrussee/caveman), [rohitg00/ai-engineering-from-scratch](https://github.com/rohitg00/ai-engineering-from-scratch), [jnMetaCode/superpowers-zh](https://github.com/jnMetaCode/superpowers-zh), [get-bb/bb](https://github.com/get-bb/bb), [michael-denyer/pstack-claude](https://github.com/michael-denyer/pstack-claude), [NVIDIA/skills](https://github.com/NVIDIA/skills), [raullenchai/Rapid-MLX](https://github.com/raullenchai/Rapid-MLX), [edison7009/EchoBird](https://github.com/edison7009/EchoBird), [amElnagdy/delegate-skills](https://github.com/amElnagdy/delegate-skills), [GoogleCloudPlatform/scion](https://github.com/GoogleCloudPlatform/scion), [gastownhall/gascity](https://github.com/gastownhall/gascity), [NVIDIA-NeMo/Gym](https://github.com/NVIDIA-NeMo/Gym), [gufo-org/gufo](https://github.com/gufo-org/gufo), [Innei/artideck](https://github.com/Innei/artideck), [agentforce314/clawcodex](https://github.com/agentforce314/clawcodex), [opensec-git/Pi-Bolt](https://github.com/opensec-git/Pi-Bolt), [jsgrrchg/NeverWrite](https://github.com/jsgrrchg/NeverWrite), [peters/horizon](https://github.com/peters/horizon), [termio-sh/termio](https://github.com/termio-sh/termio), [WEIFENG2333/phistory](https://github.com/WEIFENG2333/phistory), [FradSer/dotclaude](https://github.com/FradSer/dotclaude), [Sidiora-Labs/hyperfide-oss](https://github.com/Sidiora-Labs/hyperfide-oss), [cristicretu/diri](https://github.com/cristicretu/diri), [Dicklesworthstone/ntm](https://github.com/Dicklesworthstone/ntm), [Sidiora-Labs/paxeer-monorepo](https://github.com/Sidiora-Labs/paxeer-monorepo), [cortexkit/aft](https://github.com/cortexkit/aft), [dualface/kander](https://github.com/dualface/kander), [crabtalk/cydonia](https://github.com/crabtalk/cydonia), [yonatangross/orchestkit](https://github.com/yonatangross/orchestkit), [DaydayupV/claude-foreman](https://github.com/DaydayupV/claude-foreman), [oliver-zehentleitner/keep-the-why](https://github.com/oliver-zehentleitner/keep-the-why), [first-fluke/fullstack-starter](https://github.com/first-fluke/fullstack-starter), [mattolson/agent-sandbox](https://github.com/mattolson/agent-sandbox), [nix-community/nur-combined](https://github.com/nix-community/nur-combined), [alanhuangyoo/crux](https://github.com/alanhuangyoo/crux), [AIDotNet/Octopus](https://github.com/AIDotNet/Octopus), [striderZA/OpenCodeGameStudios](https://github.com/striderZA/OpenCodeGameStudios), [lsaint/aikito](https://github.com/lsaint/aikito), [dkarter/dotfiles](https://github.com/dkarter/dotfiles), [jellydn/my-ai-tools](https://github.com/jellydn/my-ai-tools), [leapmux/leapmux](https://github.com/leapmux/leapmux), [synadia-ai/synadia-agents](https://github.com/synadia-ai/synadia-agents), [ZJU-REAL/ageval](https://github.com/ZJU-REAL/ageval), [yylo-dev/yylo](https://github.com/yylo-dev/yylo), [thrashr888/agentkernel](https://github.com/thrashr888/agentkernel), [yardr-dev/yardr](https://github.com/yardr-dev/yardr), [lyxhnu/my-pi](https://github.com/lyxhnu/my-pi), [QuesmaOrg/quesma-shipper](https://github.com/QuesmaOrg/quesma-shipper), [rjmurillo/ai-agents](https://github.com/rjmurillo/ai-agents)

## The previously uninspected projects

| Repository | Stars | Result |
|---|---:|---|
| [paperclipai/paperclip](https://github.com/paperclipai/paperclip) | 118,477 | Pi and other agents |
| [siteboon/claudecodeui](https://github.com/siteboon/claudecodeui) | 14,859 | agent files: claude, codex, opencode |
| [openchamber/openchamber](https://github.com/openchamber/openchamber) | 13,424 | agent files: claude, codex, opencode |
| [tryatlas/atlas](https://github.com/tryatlas/atlas) | 9,102 | no agent-named files |
| [builderz-labs/mission-control](https://github.com/builderz-labs/mission-control) | 6,535 | agent files: claude |
| [compozy/compozy](https://github.com/compozy/compozy) | 2,925 | Pi and other agents |
| [eneskirca/nodeterm](https://github.com/eneskirca/nodeterm) | 2,594 | agent files: claude, codex, gemini, opencode |
| [777genius/agent-teams-ai](https://github.com/777genius/agent-teams-ai) | 2,592 | agent files: codex, opencode |
| [leepokai/Codync](https://github.com/leepokai/Codync) | 2,566 | Pi and other agents |
| [Nexting-ai/nexting](https://github.com/Nexting-ai/nexting) | 2,418 | no agent-named files |
| [supabitapp/supacode](https://github.com/supabitapp/supacode) | 2,401 | no agent-named files |
| [microsoft/intelligent-terminal](https://github.com/microsoft/intelligent-terminal) | 2,289 | agent files: claude, codex, gemini, opencode |
| [the-open-engine/zeroshot](https://github.com/the-open-engine/zeroshot) | 2,256 | Pi and other agents |
| [inferstep/ATLAS](https://github.com/inferstep/ATLAS) | 2,110 | no agent-named files |
| [amplifthq/openmeld](https://github.com/amplifthq/openmeld) | 1,439 | agent files: claude, codex, opencode |
| [dohooo/helmor](https://github.com/dohooo/helmor) | 1,330 | agent files: claude, codex, opencode |
| [Ataraxy-Labs/opensessions](https://github.com/Ataraxy-Labs/opensessions) | 1,246 | no agent-named files |
| [hoangsonww/Claude-Code-Agent-Monitor](https://github.com/hoangsonww/Claude-Code-Agent-Monitor) | 1,224 | no agent-named files |
| [desplega-ai/agent-swarm](https://github.com/desplega-ai/agent-swarm) | 1,145 | Pi and other agents |
| [useLexora/Lexora](https://github.com/useLexora/Lexora) | 820 | no agent-named files |
| [termio-sh/termio](https://github.com/termio-sh/termio) | 714 | Pi and other agents |
| [HazAT/ultimate](https://github.com/HazAT/ultimate) | 628 | agent files: claude, gemini |
| [Enderfga/claw-orchestrator](https://github.com/Enderfga/claw-orchestrator) | 626 | no agent-named files |
| [y5ez3g/facadecode](https://github.com/y5ez3g/facadecode) | 612 | Pi and other agents |
| [madarco/agentbox](https://github.com/madarco/agentbox) | 589 | Pi and other agents |
| [jazzenchen/VibeAround](https://github.com/jazzenchen/VibeAround) | 539 | Pi and other agents |
| [savannahfeder/agentbox](https://github.com/savannahfeder/agentbox) | 474 | no agent-named files |
| [automagik-si/genie](https://github.com/automagik-si/genie) | 353 | Pi and other agents |
| [tuchg/Lucarne](https://github.com/tuchg/Lucarne) | 344 | Pi and other agents |
| [dualface/kander](https://github.com/dualface/kander) | 342 | Pi and other agents |
| [h0x91b/dev-3.0](https://github.com/h0x91b/dev-3.0) | 337 | Pi and other agents |
| [powerfooI/roamgate](https://github.com/powerfooI/roamgate) | 328 | Pi and other agents |
| [crabtalk/cydonia](https://github.com/crabtalk/cydonia) | 320 | Pi and other agents |
| [receptron/mulmoterminal](https://github.com/receptron/mulmoterminal) | 282 | agent files: claude, codex |
| [prassanna-ravishankar/repowire](https://github.com/prassanna-ravishankar/repowire) | 280 | Pi and other agents |
| [devilcoolyue/agentbox](https://github.com/devilcoolyue/agentbox) | 275 | agent files: claude, codex |
| [InsaneArts/atlas](https://github.com/InsaneArts/atlas) | 213 | Pi and other agents |
| [rcarmo/vibes](https://github.com/rcarmo/vibes) | 195 | no agent-named files |
| [rcarmo/agentbox](https://github.com/rcarmo/agentbox) | 154 | no agent-named files |
| [sesori-ai/sesori_apps_monorepo](https://github.com/sesori-ai/sesori_apps_monorepo) | 144 | agent files: opencode |
| [Opendray/opendray](https://github.com/Opendray/opendray) | 72 | agent files: claude, codex, opencode |
| [ebibibi/ebi-agent-chat-relay](https://github.com/ebibibi/ebi-agent-chat-relay) | 68 | Pi and other agents |
| [MaliNamNam/pi-phone](https://github.com/MaliNamNam/pi-phone) | 61 | no agent-named files |
| [theopenbee/openbee](https://github.com/theopenbee/openbee) | 57 | no agent-named files |
| [Crokily/pi-discord-gateway](https://github.com/Crokily/pi-discord-gateway) | 50 | no agent-named files |
| [robll-v1/mission-control](https://github.com/robll-v1/mission-control) | 3 | agent files: claude, codex, opencode |
| [adnanyogi88-dev/paperclip](https://github.com/adnanyogi88-dev/paperclip) | 0 | Pi and other agents |
| [atrium-cloud/pi-acp](https://github.com/atrium-cloud/pi-acp) | 0 | agent files: pi |
| [awcjack/agentbox](https://github.com/awcjack/agentbox) | 0 | no agent-named files |
| [cottrellashley/atlas](https://github.com/cottrellashley/atlas) | 0 | Pi and other agents |
| [emmahyde/Drive](https://github.com/emmahyde/Drive) | 0 | agent files: claude, codex, gemini, opencode |

## Queries

| Kind | Query | Matches | Fetched |
|---|---|---:|---:|
| repo | `topic:coding-agent` (50+ stars) | 648 | 648 |
| repo | `topic:coding-agents` (50+ stars) | 557 | 557 |
| repo | `topic:ai-coding-agent` (50+ stars) | 78 | 78 |
| repo | `topic:claude-code topic:codex` (50+ stars) | 2361 | 1000 |
| repo | `topic:opencode` (50+ stars) | 865 | 865 |
| repo | `topic:agent-client-protocol` (50+ stars) | 64 | 64 |
| repo | `topic:acp` (50+ stars) | 97 | 97 |
| repo | `topic:pi-coding-agent` (50+ stars) | 128 | 128 |
| repo | `topic:agent-orchestration` (50+ stars) | 377 | 377 |
| repo | `topic:agentic-coding` (50+ stars) | 241 | 241 |
| repo | `topic:ai-agents topic:cli` (50+ stars) | 586 | 586 |
| repo | `"coding agents" in:name,description` (50+ stars) | 2209 | 1000 |
| repo | `"codex" "opencode" in:description` (50+ stars) | 381 | 381 |
| repo | `"agent client protocol" in:name,description,readme` (50+ stars) | 342 | 342 |
| repo | `"parallel agents" in:name,description` (50+ stars) | 32 | 32 |
| repo | `"agent sessions" in:name,description` (50+ stars) | 63 | 63 |
| code | `"pi-coding-agent"` | 498688 | 1000 |
| code | `PI_CODING_AGENT_DIR` | 109312 | 1000 |
| code | `PI_CODING_AGENT_SESSION_DIR` | 11200 | 1000 |
| code | `"pi-acp"` | 17504 | 1000 |
| code | `"opencode" "codex" "claude" "pi" language:TypeScript` | 183153 | 1000 |
| code | `"opencode" "codex" "claude" "pi" language:Rust` | 52736 | 1000 |
| code | `"opencode" "codex" "claude" "pi" language:Go` | 29888 | 1000 |
| code | `"opencode" "codex" "claude" "pi" language:Python` | 64256 | 1000 |
| code | `"opencode" "codex" "claude" "pi" language:Swift` | 13648 | 1000 |
| code | `"agent_servers" "opencode" "codex"` | 1112 | 1000 |
| code | `"agentclientprotocol" "session/prompt"` | 13408 | 1000 |

# Reviewed leads: top 20 of sweep section A

Reviewed 2026-11-30 from source at each default branch's head commit (shown per
repository). These are the 20 highest-star entries in section A of
[sweep.md](sweep.md). **Nothing was run**: every "use today" line comes from
reading code. Nothing was submitted anywhere. Only the files relevant to the
integration were read, so "none found" is limited to those. Star counts are the
sweep's. typo v0.1.0 is released (GitHub archives, Homebrew tap); it is not on
npm or crates.io.

## Summary

| Verdict | Count |
|---|---:|
| PR now | 2 |
| PR with a gate | 4 |
| Config only, no PR | 10 |
| Reject | 4 |

| # | Repository | Stars | How Pi is used | Override today | Verdict |
|---:|---|---:|---|---|---|
| 1 | [open-webui/open-webui](https://github.com/open-webui/open-webui) | 159,904 | launches `pi --mode rpc` through Open Terminal | `OPEN_TERMINAL_PI_COMMAND` | **Config only** |
| 2 | [lobehub/lobehub](https://github.com/lobehub/lobehub) | 86,294 | launches external `pi`, RPC mode | per-agent command; bare semver check | **Config only** |
| 3 | [Alishahryar1/free-claude-code](https://github.com/Alishahryar1/free-claude-code) | 74,856 | launches external `pi` with its own extension | none (`shutil.which("pi")`); requires Pi >= 0.80.4 | **PR now** |
| 4 | [openinterpreter/openinterpreter](https://github.com/openinterpreter/openinterpreter) | 69,011 | emulates Pi's prompt and tool format | not applicable | **Reject** |
| 5 | [CherryHQ/cherry-studio](https://github.com/CherryHQ/cherry-studio) | 54,003 | embeds Pi SDK; also drives installed `pi` through a bundled ACP bridge | executable override and custom ACP agent | **Config only** |
| 6 | [omacom/omarchy](https://github.com/omacom/omarchy) | 47,847 | launches external `pi` from a fixed agent list | none for a custom agent | **PR with a gate** |
| 7 | [wshobson/agents](https://github.com/wshobson/agents) | 43,088 | generates Pi config only | `PI_CODING_AGENT_DIR` / `--config-dir` | **Config only** |
| 8 | [musistudio/claude-code-router](https://github.com/musistudio/claude-code-router) | 38,426 | writes Pi config and a wrapper that launches `pi` | profile env `CCR_PI_BIN` or `PI_BIN` | **Config only** |
| 9 | [simstudioai/sim](https://github.com/simstudioai/sim) | 30,245 | embeds Pi SDK; runs a pinned `pi` inside its own sandbox | no | **Reject** |
| 10 | [milind-soni/OpenMausBot](https://github.com/milind-soni/OpenMausBot) | 29,364 | launches external `pi`, RPC | instance `config.cli`; custom ACP driver | **Config only** |
| 11 | [nocobase/nocobase](https://github.com/nocobase/nocobase) | 25,069 | launches `pi` natively; other agents come from an ACP catalog | none; catalog is fixed in code | **PR now** |
| 12 | [screenpipe/screenpipe](https://github.com/screenpipe/screenpipe) | 22,610 | launches a managed, version-pinned `pi`; also an ACP host | custom ACP command | **Config only** |
| 13 | [kortix-ai/CompanyOS](https://github.com/kortix-ai/CompanyOS) | 20,832 | embeds Pi (or oh-my-pi) SDK in-process | `VOICE_PI_SDK` takes an SDK module, not a CLI | **Reject** |
| 14 | [experientiallabs/experiential](https://github.com/experientiallabs/experiential) | 20,124 | launches an installed `pi` in JSON mode | `executable` parameter / harness profile | **Config only** |
| 15 | [mindfold-ai/Trellis](https://github.com/mindfold-ai/Trellis) | 15,203 | generates Pi config; its extension spawns Pi for subagents | `TRELLIS_PI_CLI_JS` (a Node script) | **PR with a gate** |
| 16 | [tonhowtf/omniget](https://github.com/tonhowtf/omniget) | 14,798 | config and transcript target; optional `pi -p` runner | user TOML override; `PI_AGENT_DIR` | **PR with a gate** |
| 17 | [BasedHardware/omi](https://github.com/BasedHardware/omi) | 14,062 | runs its bundled Pi with an Omi-only provider | `PI_MONO_PATH` (test/dev override) | **Reject** |
| 18 | [nightly-labs/openbot](https://github.com/nightly-labs/openbot) | 12,983 | launches external `pi`, RPC | `OPENBOT_PI_PATH`, but Pi >= 1.1.0; custom ACP agents | **Config only** |
| 19 | [GoogleChrome/modern-web-guidance-src](https://github.com/GoogleChrome/modern-web-guidance-src) | 12,035 | eval harness launching `pi -p` | `PI_BIN` | **Config only** |
| 20 | [EKKOLearnAI/ekko-studio](https://github.com/EKKOLearnAI/ekko-studio) | 11,843 | launches external `pi`; writes its config | no override found | **PR with a gate** |

## Cross-cutting findings

- **Version floors reject typo.** free-claude-code (Pi >= 0.80.4) and OpenBot
  (>= 1.1.0) refuse `0.1.0`; NocoBase's native Pi adapter has the same kind of
  floor. ACP avoids it in OpenBot and NocoBase.
- **Config directory.** typo honors `PI_CODING_AGENT_DIR` only when
  `TYPO_AGENT_DIR` is unset, and otherwise uses `~/.typo/agent`. Tools that write
  into `~/.pi/agent` without setting the variable will not configure typo.
- **Test before documenting.** The config-only recipes are candidates for typo's
  docs once each has been run.
- **Order.** NocoBase first (small, generic ACP entry). free-claude-code second
  (larger, and outside merges are rare).
- **AI-assistance rules differ.** Read them before preparing any PR: NocoBase and
  modern-web-guidance forbid AI attribution trailers, screenpipe forbids agent
  submissions, and LobeHub requires disclosure.

## Notes per repository

### 1. open-webui/open-webui: Config only

[Repository](https://github.com/open-webui/open-webui). 159,904 stars. License: custom (unrecognized by GitHub). Read at `926f826` (committed 2026-11-25).

- **Integration.** `backend/open_webui/utils/agents/pi.py` only speaks RPC (`set_model`, `set_thinking_level`, `get_state`, `prompt`, `abort`, `extension_ui_request`, `agent_settled`). The process is started by the companion [open-webui/open-terminal](https://github.com/open-webui/open-terminal) (read at `a23c902`): `open_terminal/agents/pi.py` runs `pi --mode rpc --session-id <id>` (`--no-session` for discovery), and `sessions.py` lets `OPEN_TERMINAL_PI_COMMAND` replace the executable. No version check seen in those files.
- **Use today.** Set `OPEN_TERMINAL_PI_COMMAND=typo`. The agent still appears as "Pi". Alternative, listed as its own agent: `OPEN_TERMINAL_ACP_AGENTS='{"typo":{"name":"typo","command":"typo acp"}}'` (documented in the Open Terminal README). typo's source has the RPC commands and `--session-id`; not run.
- **Developer fit.** Yes for the terminal feature.
- **PR files (not recommended).** open-terminal `open_terminal/agents/typo.py`, `sessions.py`, `README.md`.
- **Policy.** `.github/pull_request_template.md`: "Do not open a code pull request unless a maintainer has explicitly requested it or the change is limited to i18n/localization." Also requires a CLA and the `dev` branch. Open Terminal has no `CONTRIBUTING.md` or PR template; whether the same rule applies there is UNVERIFIED.

### 2. lobehub/lobehub: Config only

[Repository](https://github.com/lobehub/lobehub). 86,294 stars. License: custom (unrecognized by GitHub). Read at `d630399` (committed 2026-12-01).

- **Integration.** `packages/heterogeneous-agents/src/adapters/pi/rpc/stdioClient.ts` spawns the resolved command. `config.ts` (`resolveHeterogeneousAgentCommand`) takes a configured command over the default. `spawn/resolveCliCommand.ts` accepts a custom command if `--version` matches `^v?\d+\.\d+\.\d+...`; typo prints `0.1.0`, which matches. No minimum version seen in that validator.
- **Use today.** Set the Pi agent's command to `typo`. The settings UI for this field is UNVERIFIED. It stays labelled Pi, and the Desktop provider binding writes a Pi `models.json` (`drivers/pi.ts`), untested with typo.
- **Developer fit.** Yes (its coding-agent hosting).
- **PR files (if wanted later).** `packages/heterogeneous-agents/src/{config.ts,types.ts,adapters/registry.ts,spawn/resolveCliCommand.ts,spawn/spawnAgent.ts,spawn/input/buildAgentInput.ts,providerBinding/*.ts}`, `apps/desktop/src/main/modules/heterogeneousAgent/drivers/`, plus UI (not mapped). Large.
- **Policy.** `CONTRIBUTING.md`: "open a Pull Request (PR). Our maintainers will review your work." The PR template requires an AI-assistance section from non-members; PRs without acceptance evidence are labelled `pr:incomplete` and closed after 14 idle days (`.github/scripts/pr-admission-check.cjs`). None of the last 40 merged PRs came from a fork.

### 3. Alishahryar1/free-claude-code: PR now

[Repository](https://github.com/Alishahryar1/free-claude-code). 74,856 stars. License: custom (unrecognized by GitHub). Read at `63490e5` (committed 2026-11-30).

- **Integration.** `src/free_claude_code/cli/launchers/pi.py` runs `pi -e pi_extension.ts --models "free-claude-code/**"` with `FCC_PI_BASE_URL` and `FCC_PI_API_KEY`. `runner.py` and `common.py` resolve the binary by name on `PATH`. The version check fails for typo's `0.1.0`, so a symlink named `pi` does not work either.
- **Use today.** Only by hand: run `typo -e <their pi_extension.ts> --models "free-claude-code/**"` with both variables set and the FCC server running. typo's source handles `registerProvider`, `before_provider_headers` and `before_provider_request`; not run.
- **Developer fit.** Yes.
- **PR files.** New `cli/launchers/typo.py` (reuse the extension, own version floor), `pyproject.toml` (`fcc-typo`), `README.md`, `scripts/{install,uninstall}.{sh,ps1}`, `smoke/capabilities.py`, `smoke/product/test_client_product_live.py`, installer, entry-point and launcher tests, `uv.lock` if the version metadata changes it. The owner's [PR 1583](https://github.com/Alishahryar1/free-claude-code/pull/1583) (adding Aider) shows the footprint. Effort M.
- **Policy.** `CONTRIBUTING.md` has no issue-first or new-harness restriction. It says "Keep changes focused", requires a `patch:`/`minor:`/`major:` title and `./scripts/ci.sh`, and reserves standalone docs PRs for the owner. Acceptance risk is high: 1 of the last 40 merged PRs came from a fork, and the harness additions seen were the owner's.

### 4. openinterpreter/openinterpreter: Reject

[Repository](https://github.com/openinterpreter/openinterpreter). 69,011 stars. License: Apache-2.0. Read at `c172332` (committed 2026-11-28).

- **Integration.** `codex-rs/core/src/harness/pi.rs` builds a model request that imitates Pi's system prompt and tools. It launches no process and imports no Pi code (`harness/mod.rs`). There is nothing to swap for typo.
- **PR files.** None.
- **Policy.** `docs/contributing.md`: "Before opening a pull request, open or join an issue so the behavior and scope are clear." The template redirects generic changes to `openai/codex`.

### 5. CherryHQ/cherry-studio: Config only

[Repository](https://github.com/CherryHQ/cherry-studio). 54,003 stars. License: AGPL-3.0. Read at `60500a0` (committed 2026-11-30).

- **Integration.** `src/main/ai/runtime/pi/piSdk.ts` imports the SDK (not swappable). Separately, `packages/agent-runtime-pi-acp` runs an installed `pi` through the `pi-acp` bridge, setting `PI_ACP_PI_COMMAND`. `src/shared/ai/localAgent.ts` allows `executableOverride` and `args`, including a custom ACP agent with no preset.
- **Use today.** Add a custom ACP agent: executable `typo`, argument `acp`. Do not just override the Pi preset's executable: `cliProgram.ts` then skips the bridge setup, so the arguments must be `acp` as well. The UI steps are UNVERIFIED.
- **Developer fit.** Partly (general AI desktop app with a coding-agent area).
- **PR files (not needed).** A new `packages/agent-runtime-typo-acp/`, `src/shared/data/presets/localAgents.ts`, `src/main/ai/runtime/acp/acpPresets.ts`.
- **Policy.** `CONTRIBUTING.md`: commits must carry `Signed-off-by`; new contributors' PRs get `needs-ok-to-test`. "Before submitting a PR, you can contact the developers first". Outside contributors do get merged.

### 6. omacom/omarchy: PR with a gate

[Repository](https://github.com/omacom/omarchy). 47,847 stars. License: MIT. Read at `885482a` (committed 2026-11-30).

- **Integration.** `bin/omarchy-agent` runs a hard-coded command per agent (`pi`, with `--session` / `--continue`); `bin/omarchy-default-agent` accepts only listed names. Pi ships in the base packages. `default/agents/pi/` is Pi extensions Omarchy installs.
- **Use today.** Not as a selectable default. A user can install and run typo, and point the usage collectors at `~/.typo/agent` with `PI_CODING_AGENT_DIR` for that process (UNVERIFIED).
- **Developer fit.** Yes.
- **Gate.** Every agent must be a package in Omarchy's own repository (`omacom/omarchy-pkgs`), so that package comes first and is a maintainer curation decision. Treat typo's lack of users as a serious obstacle (judgment, no written bar found).
- **PR files.** `bin/omarchy-agent`, `bin/omarchy-default-agent`, `bin/omarchy-install-ai-cli`, `bin/omarchy-agent-instructions`, `default/omarchy/omarchy-menu.jsonc`, `default/i18n/en/menu.json`, `default/polkit/org.omarchy.pkg-add-curated.policy`, `default/applications/omarchy-agent-typo.desktop`, icons under `applications/icons/` and `icons/{arcade,papercraft}/`, `manual/17-ai.md`, `test/shell.d/default-agent-test.sh`. Open precedents: [20809](https://github.com/omacom/omarchy/pull/20809), [20540](https://github.com/omacom/omarchy/pull/20540).
- **Policy.** No `CONTRIBUTING.md` and no restrictive rule found. `agents/skills/mise-tools.md`: "A coding agent is a package on the fast ring ... Add a new agent there". The PR template wants verification and screenshots for visible changes. Default branch is `quattro`.

### 7. wshobson/agents: Config only

[Repository](https://github.com/wshobson/agents). 43,088 stars. License: MIT. Read at `c96b5f6` (committed 2026-11-24).

- **Integration.** `tools/adapters/pi.py` writes a `.pi/` tree; `tools/install_pi.py` symlinks it into `~/.pi/agent` or `PI_CODING_AGENT_DIR`.
- **Use today.** `PI_CODING_AGENT_DIR="$HOME/.typo/agent" make install-pi`, or run typo inside the generated tree and approve project trust. Skills and prompts should load; the generated subagent files assume Pi's example `subagent` extension (compatibility with typo UNVERIFIED).
- **PR.** Not worthwhile: it would duplicate the Pi adapter.
- **Policy.** `CONTRIBUTING.md`: "Open an issue first (template-driven) ... wait for a maintainer to reply before you start the pull request." Speculative integrations "will be declined".

### 8. musistudio/claude-code-router: Config only

[Repository](https://github.com/musistudio/claude-code-router). 38,426 stars. License: MIT. Read at `6b6ca0c` (committed 2026-11-21).

- **Integration.** `packages/core/src/agents/pi/profile-config.ts` writes `models.json`; `profiles/service.ts` generates a wrapper that sets `PI_CODING_AGENT_DIR` and `PI_CODING_AGENT_SESSION_DIR`, then runs `<bin> --provider ... --model ...`. The binary is `CCR_PI_BIN` or `PI_BIN` from the profile environment, else `pi`. No Pi version check seen.
- **Use today.** In a Pi profile, set environment variable `PI_BIN=typo`. typo reads both directory variables; do not also set `TYPO_AGENT_DIR`, which takes precedence. Not run; whether the UI exposes profile env is UNVERIFIED.
- **Developer fit.** Yes.
- **PR files (optional).** A `typo` agent kind would touch `contracts/app.ts`, `config/config.ts`, `profiles/{service,launch-core}.ts` and the UI profile files. Not justified.
- **Policy.** No `CONTRIBUTING.md`, PR template or contribution section in the README found. Fork PRs are merged.

### 9. simstudioai/sim: Reject

[Repository](https://github.com/simstudioai/sim). 30,245 stars. License: Apache-2.0. Read at `62b6433` (committed 2026-11-30).

- **Integration.** `apps/sim/executor/handlers/pi/core/sdk.ts` imports `@earendil-works/pi-coding-agent` (pinned `1.5.0`). `cloud/shared.ts` runs `pi -p --mode json` in a sandbox image built by Sim and fails unless `pi --version` equals the pinned package version. typo cannot be swapped in.
- **Developer fit.** Workflow builder; Pi is one block.
- **PR files.** A change would be a new execution backend plus sandbox images. Not realistic.
- **Policy.** `.github/CONTRIBUTING.md`: contributors grant Sim a right to "Re-license your contributions under a different license at any time in the future".

### 10. milind-soni/OpenMausBot: Config only

[Repository](https://github.com/milind-soni/OpenMausBot). 29,364 stars. License: Apache-2.0 (plus an enterprise directory). Read at `ed31694` (committed 2026-12-01).

- **Integration.** `server/drivers/pi.ts` spawns `config.cli` (default `pi`) in RPC mode. The health check only needs `--version` to print something. It sends `negotiate_protocol` (the code notes vanilla Pi refuses it; typo also answers unknown commands with an error) and runs `update --models`, which typo parses.
- **Use today.** Point a `pi` instance at `"config": {"cli": "typo"}`, or add a `customAcp` instance with `"cli": "typo acp"` (`server/drivers/acp/custom.ts`). Neither was run; the Pi route loads their extensions, which is the riskier path.
- **PR files (optional).** A preset in `server/drivers/acp/` and `server/drivers/builtIn.ts`, plus UI and tests.
- **Policy.** `CONTRIBUTING.md`: "community PRs have already shipped in this repo, and more are welcome"; "Big changes: open an issue first". A CLA is required only for changes under `enterprise/`.

### 11. nocobase/nocobase: PR now

[Repository](https://github.com/nocobase/nocobase). 25,069 stars. License: custom (unrecognized by GitHub). Read at `99a369c` (committed 2026-12-01).

- **Integration.** `packages/app/agent-runner/src/agent/adapters/pi.ts` finds `pi` on `PATH` and requires >= 0.80.4, so typo cannot replace it. But `packages/libs/acp-bridge/src/catalog.ts` lists ACP agents and `adapters/registry.ts` drives any of them generically.
- **Use today.** No custom-agent setting found in the runner.
- **Developer fit.** Yes (coding-agent runner).
- **PR files.** `catalog.ts` (`CATALOG_IDS` and an entry `program('typo', ['acp'])`), `packages/plugins/app-plugin-agents/client/locales/*.ts`, `packages/plugins/app-plugin-agent-sessions/client/components/agent-badge.tsx`, a `.changeset/*.md`, `packages/libs/acp-bridge/tests/agents.test.ts`. Precedent by a member: [11314](https://github.com/nocobase/nocobase/pull/11314) (DeepSeek Harness, 16 files). Effort S/M.
- **Before opening.** Run it live. Detection calls `initialize` then `session/new` and treats success as signed in unless the entry sets `signInUnconfirmable`; what typo returns without credentials is UNVERIFIED and decides that flag.
- **Policy.** `README.md`: "Contributions are welcome." A CLA is checked by cla-assistant (seen on [11718](https://github.com/nocobase/nocobase/pull/11718)); a person must sign it. `AGENTS.md`: branch `feat/v3-...`, never a `claude/` or `codex/` prefix, and "no attribution to an AI tool" in commits or PR text; changelog table in English, Chinese and Japanese. Only 1 of the last 100 PRs came from a fork (still open).

### 12. screenpipe/screenpipe: Config only

[Repository](https://github.com/screenpipe/screenpipe). 22,610 stars. License: custom (unrecognized by GitHub). Read at `1789a2b` (committed 2026-11-30).

- **Integration.** `crates/screenpipe-core/src/agents/pi.rs` installs and pins Pi (`0.84.1`) with patches and looks only for `pi`; not swappable. `assets/acp/agents.json` lists ACP agents, and `acp-agent-picker.tsx` has a "custom" command and arguments.
- **Use today.** Custom ACP agent: command `typo`, argument `acp` (not run).
- **PR files (not recommended).** `assets/acp/agents.json`, an image under `apps/screenpipe-app-tauri/public/images/acp/`.
- **Policy.** `CONTRIBUTING.md`: "do not use an autonomous agent to submit an outside issue, pull request, or comment"; AI use must be disclosed. `.github/workflows/close-new-contributor-prs.yml` automatically closes first-time contributors' PRs.

### 13. kortix-ai/CompanyOS: Reject

[Repository](https://github.com/kortix-ai/CompanyOS). 20,832 stars. License: custom (unrecognized by GitHub). Read at `624d0b5` (committed 2026-12-01).

- **Integration.** `packages/voice/src/agents/pi.ts` works on an SDK `AgentSession` or an extension API; `loadSdk()` imports `createAgentSession`. The sandbox harness (`apps/kortix-sandbox-agent-server/src/harness/pi/`) is Pi-library based as well, judged from its layout (not read in full). typo exposes no Node SDK.
- **PR files.** None sensible.
- **Policy.** `CONTRIBUTING.md` describes a maintainer-oriented flow (PR into `dev`, local stack, demo video). No external-contributor rule found.

### 14. experientiallabs/experiential: Config only

[Repository](https://github.com/experientiallabs/experiential). 20,124 stars. License: Apache-2.0. Read at `d705662` (committed 2026-11-30).

- **Integration.** `exp/runtime/agents/pi.py` (`PiAgentRuntime(executable="pi")`) runs `--mode json --no-session --offline --no-builtin-tools ... -e <extension> --provider --model` with a private `PI_CODING_AGENT_DIR`. `factory.py` `ActorHarness` takes an absolute executable, its SHA-256, a declared version and dependency pins. No version check seen.
- **Use today.** Select kind `pi` with the typo binary's absolute path. Caveat: the child `PATH` is only the executable's directory plus the OS default, and typo needs Node for that extension, so Node must be in one of those places. All flags and event parsing untested.
- **PR files (optional).** `exp/runtime/agents/pi.py` (a configurable Node path or inherited entry) and its test.
- **Policy.** No `CONTRIBUTING.md` or PR template found; `AGENTS.md` holds engineering rules only (skimmed by keyword).

### 15. mindfold-ai/Trellis: PR with a gate

[Repository](https://github.com/mindfold-ai/Trellis). 15,203 stars. License: AGPL-3.0. Read at `f089cb3` (committed 2026-09-29).

- **Integration.** `packages/cli/src/configurators/pi.ts` writes `.pi/` and `.agents/skills/`. The extension template `templates/pi/extensions/trellis/index.ts.txt` resolves a Pi `cli.js` (env, argv, npm folders) and falls back to `pi`. It runs the script with Node, so it cannot be pointed at a binary.
- **Use today.** `trellis init --pi` output is read by typo. For subagents, `TRELLIS_PI_CLI_JS` could name a small JavaScript wrapper that execs `typo`; otherwise an installed Pi may be picked up. Session memory honors `PI_CODING_AGENT_DIR`. All untested.
- **PR files.** The extension template (add a binary override), `packages/cli/test/templates/pi.test.ts`, docs.
- **Gate.** Issue first. Last commit on the default branch is 2026-09-29.
- **Policy.** `CONTRIBUTING.md`: "New features (please discuss in an issue first)".

### 16. tonhowtf/omniget: PR with a gate

[Repository](https://github.com/tonhowtf/omniget). 14,798 stars. License: GPL-3.0. Read at `255939f` (committed 2026-11-27).

- **Integration.** `src-tauri/omniget-core/src/core/agentkit/targets/data/pi.toml` describes paths, runner (`cmd = "pi"`) and transcripts. `targets/mod.rs` merges user files from the agentkit `targets/` folder. `sessions/parsers/pi.rs` reads `~/.pi/agent/sessions` and also `$PI_AGENT_DIR/sessions`.
- **Use today.** Add a `typo.toml` target (copy of `pi.toml` with typo's binary and paths); set `PI_AGENT_DIR=~/.typo/agent` to index sessions (they show as Pi). Whether a user target's transcripts are indexed is UNVERIFIED.
- **Developer fit.** Partly: a media downloader that also manages coding agents.
- **PR files.** `targets/data/typo.toml`, `EMBEDDED` in `targets/mod.rs`, optionally `sessions/parsers/`.
- **Gate.** Run it in the app, `pnpm verify`, and a person signs off commits (DCO). Discussing first is advised for larger ideas.
- **Policy.** `CONTRIBUTING.md`: "A pull request that was never run gets closed"; "A large generated diff nobody asked for is not reviewed"; "There is no CLA to sign."

### 17. BasedHardware/omi: Reject

[Repository](https://github.com/BasedHardware/omi). 14,062 stars. License: MIT. Read at `28876df` (committed 2026-11-30).

- **Integration.** `desktop/macos/agent/src/adapters/pi-mono.ts` spawns the bundled `pi-coding-agent` `cli.js` in RPC mode with the Omi extension and `--provider omi`. It is an internal engine, not a user's choice of agent. A separate Windows copy lives under `desktop/windows/src/main/codingAgent/`.
- **Developer fit.** No (consumer assistant).
- **PR files.** None.
- **Policy.** `CONTRIBUTING.md`: "Core PRs are welcome under the quality bar in the guide"; large features start as an issue.

### 18. nightly-labs/openbot: Config only

[Repository](https://github.com/nightly-labs/openbot). 12,983 stars. License: custom (unrecognized by GitHub). Read at `aa6570d` (committed 2026-11-30).

- **Integration.** `src/backend/pi-client.ts` runs `<cli> --mode rpc`. `src/backend/cli.ts` reads `OPENBOT_PI_PATH` and rejects Pi older than 1.1.0, so typo's `0.1.0` fails.
- **Use today.** Add a custom ACP agent (`CustomAcpAgentDialog.tsx`) running `typo acp`. Not run.
- **PR files (later).** A provider needs the nine steps in `docs/architecture/integrations.md`: `packages/contracts/src/agent-providers.ts`, `src/backend/{provider-drivers,cli}.ts`, renderer, logo, translations and more. Effort L.
- **Policy.** `CONTRIBUTING.md` allows without an issue "A new provider, MCP app, or connector"; other features need an `approved` issue. A CLA must be signed by a person ("A coding agent never signs or sends the agreement for you").

### 19. GoogleChrome/modern-web-guidance-src: Config only

[Repository](https://github.com/GoogleChrome/modern-web-guidance-src). 12,035 stars. License: Apache-2.0. Read at `48ba143` (committed 2026-11-30).

- **Integration.** `src/harness/agents/pi-agent.ts` runs `config.environment.piBin` (`PI_BIN`, default `pi`) with `-p --offline` and model and effort flags. No version check seen in the adapter.
- **Use today.** `PI_BIN=typo`. The harness copies credentials only from `~/.pi/agent` into a temporary `PI_CODING_AGENT_DIR`, so typo needs credentials there or in the environment. Results would be labelled Pi. Not run.
- **PR files.** None needed.
- **Policy.** `CONTRIBUTING.md`: "all pull requests require an agreed-upon issue first"; Google CLA; "Strip any AI `Co-Authored-By:` commit trailers"; one open PR per outside contributor.

### 20. EKKOLearnAI/ekko-studio: PR with a gate

[Repository](https://github.com/EKKOLearnAI/ekko-studio). 11,843 stars. License: Business Source License 1.1 (non-commercial). Read at `dd9b9f2` (committed 2026-11-30).

- **Integration.** `packages/server/src/modules/coding-agents/services/pi/definition.ts` fixes `command: 'pi'`; `services/index.ts` runs `pi --mode rpc` with its own extension, `--approve`/`--no-approve` and `PI_CODING_AGENT_DIR=~/.pi/agent`, and requires the `pi-mcp-adapter` package. No command setting found in the coding-agent service (the whole app was not searched). No minimum version seen in the status check.
- **Use today.** None found.
- **PR files.** New `services/typo/`, `services/registry/definitions.ts`, `services/index.ts`, `runtime/run-manager.ts`, studio contracts and services, and client `utils/` and views. About 50 files name `pi`. Effort L.
- **Gate.** Open an issue first: the size and the non-commercial license need maintainer and typo-owner decisions (our recommendation, not a written rule).
- **Policy.** No `CONTRIBUTING.md` or PR template found. `DEVELOPMENT.md` sets PR shape and checks (`npm run harness:check`, `npm run build`). Fork PRs are merged.

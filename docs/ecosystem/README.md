# Where to add Typo support

Researched 2026-11-30 from public repositories and docs. **Nothing was run
against these tools**, so every "works today" below comes from reading their
code. Nothing has been submitted anywhere. Star counts and policies change;
re-check a target before opening a pull request.

Detail, file paths and sources are in:
[orchestrators](orchestrators.md) · [GUI, web and mobile clients](clients.md) ·
[editors and ACP](acp.md) · [tooling, packaging and lists](tooling.md).

A second, [systematic sweep](sweep.md) then checked the file lists of about 4,000
more repositories, including those the reports had named without inspecting. It
found 330 with a dedicated Pi adapter file, 185 more with Pi elsewhere in their
source, and 247 larger multi-agent projects without Pi. Those are **unreviewed
leads**. No search can show that every project was found; `sweep.md` states the
cutoffs.

## The 20 largest leads, reviewed

Their source was read; nothing was run. Details are in
[reviewed-leads.md](reviewed-leads.md). The other sweep results remain
unreviewed.

| Verdict | Projects |
|---|---|
| Pull request now | NocoBase (needs a signed contributor agreement; forbids AI attribution), free-claude-code (new `fcc-typo` launcher) |
| Pull request with a gate | Omarchy, Trellis, omniget, ekko-studio |
| Configuration only | Open WebUI, LobeHub, Cherry Studio, wshobson/agents, claude-code-router, OpenMausBot, screenpipe, experiential, openbot, modern-web-guidance |
| Rejected | Open Interpreter, Sim, CompanyOS, omi |

Both "pull request now" targets rarely merge outside forks, so expect a slow or
negative response.

## The two named targets do not take a pull request

| Project | Policy | What to do instead |
|---|---|---|
| [herdr](https://github.com/herdrdev/herdr) | Auto-closes pull requests from unapproved accounts | Herdr documents self-integration: Typo calls `herdr pane report-agent` itself. Work stays in our repo. Stopgap: `HERDR_AGENT=pi typo` |
| [T3 Code](https://github.com/pingdotgg/t3code) | Auto-closes new providers | Users add a "Local ACP command": `typo` with argument `acp`. The richer Pi route is blocked by the version check below |

## Fix in Typo first

| # | Gap | What it blocks | Size |
|---|---|---|---|
| 1 | `--version` prints `0.1.0`, which tools compare with Pi's version numbers | T3 Code (needs Pi ≥ 0.84.3) and ccteam (≥ 0.83.0) reject it; Jean and Multica change behavior | S, needs a decision |
| 2 | ACP `authMethods` is empty and there is no non-TUI login | The official ACP registry | S/M |
| 3 | Release archives put the binary in a versioned folder | The ACP registry's auto-updater would keep a stale path | S |
| 4 | Child processes are told `AI_AGENT=pi` | Agent detection (Hugging Face and others) counts Typo as Pi | S, needs a decision |
| 5 | No npm package | Tools that auto-install agents through npm (registry `npx`, Emdash, vibe-kanban-style catalogs) | M |
| 6 | No Herdr state reporting | First-class Herdr support | S |

Item 1: T3 Code treats a swapped Pi binary as unsupported, so reporting a Pi
version is a workaround that the project does not endorse.

## Pull requests, in order

v0.1.0 was released on 2026-11-30 (GitHub Releases and the
`TheFreeIntelligenceCompany/tap/typo-code` Homebrew formula), after the
research reports were written. "A release" below is therefore satisfied. Typo
is still not on npm or crates.io.

### Wave 1: no popularity bar found

| Target | Change | Needs |
|---|---|---|
| [awesome-cli-coding-agents](https://github.com/bradAGI/awesome-cli-coding-agents), [awesome-pi](https://github.com/bubbleptr/awesome-pi), [best-of-Agent-Harnesses](https://github.com/RyanAlberts/best-of-Agent-Harnesses), [awesome-agent-harness](https://github.com/Picrew/awesome-agent-harness) | List entry | A release |
| [ACP protocol docs](https://github.com/agentclientprotocol/agent-client-protocol) | Add to the agents and clients pages | A release |
| [openclaw/acpx](https://github.com/openclaw/acpx) | Built-in `typo acp` agent | A release and a live test |
| [agtx](https://github.com/fynnfluegge/agtx) | Agent spec; invites these directly | A release |
| [workmux](https://github.com/raine/workmux) (issue first), [ccmanager](https://github.com/kbwo/ccmanager), [parallel-code](https://github.com/johannesjo/parallel-code), [tuios](https://github.com/Gaurav-Gosain/tuios) | Agent preset or status detection | A release |
| [avante.nvim](https://github.com/avante-corp/avante.nvim) | One config entry | A release |
| [slopus/happy](https://github.com/slopus/happy) | ACP alias; slow review | A release and a video |

### Wave 2: highest reach, needs code in Typo

| Target | Change | Needs |
|---|---|---|
| **[ACP registry](https://github.com/agentclientprotocol/registry)** | Two files: `agent.json`, `icon.svg`. Picked up by Zed, JetBrains, Qt Creator, DeepChat, Codeg and others | Gaps 2 and 3, a release. The drafted `docs/brand/mark-a-slip.svg` follows the 16×16 `currentColor` rule (not yet run through their validator) |
| [huggingface.js](https://github.com/huggingface/huggingface.js) harness registry | One entry | Gap 4 |
| [agent-deck](https://github.com/asheshgoplani/agent-deck), [CLI Agent Orchestrator](https://github.com/awslabs/cli-agent-orchestrator), [hcom](https://github.com/aannoo/hcom) | Fuller status integration | A release |
| Session and usage tools: [agentsview](https://github.com/kenn-io/agentsview), [deja-vu](https://github.com/vshulcz/deja-vu), [toktrack](https://github.com/mag123c/toktrack), [splitrail](https://github.com/Piebald-AI/splitrail), [fast-resume](https://github.com/angristan/fast-resume), [tokscale](https://github.com/junhoyeo/tokscale) | Read `~/.typo/agent` sessions | Sample sessions |
| [numtide/llm-agents.nix](https://github.com/numtide/llm-agents.nix), AUR, winget, aqua, [Docker sbx kits](https://github.com/docker/sbx-kits-contrib), [coder/registry](https://github.com/coder/registry) | Packaging | A release |

### Wave 3: wait for users

| Target | Gate |
|---|---|
| [multica](https://github.com/multica-ai/multica) | Demanding review; license terms |
| [Emdash](https://github.com/generalaction/emdash) | Declined a five-day-old agent on 2026-11-28; wants an npm package |
| [Orca](https://github.com/stablyai/orca), [Paseo](https://github.com/getpaseo/paseo) | Linked issue required / pull requests closed by default |
| [Paradev](https://github.com/ParadevAI/Paradev), [cmux](https://github.com/manaflow-ai/cmux), [Warp](https://github.com/warpdotdev/warp) | Contributor license agreement |
| CodeCompanion, agent-shell, agentic.nvim, Obsidian Agent Client, Goose | Discussion or issue first |
| [Harbor](https://github.com/harbor-framework/harbor) | A user has to ask |
| homebrew-core, mise, Scoop Main, Ollama launch, rulesync | Star counts or vendor curation |

Some projects restrict AI-assisted submissions (for example codeburn rejects
Claude co-author trailers, and Homebrew and nixpkgs require disclosure). Read
the contribution rules before each pull request.

## Usable today without a pull request

All untested. Document these after trying each one.

| Tool | Configuration |
|---|---|
| Zed, JetBrains, Neovim plugins, Toad, acpx | Custom ACP agent: `typo acp` |
| T3 Code | Local ACP command: `typo acp` |
| Paseo | Provider `{"extends":"pi","command":["typo"]}` |
| happy | `happy acp -- typo acp` |
| workmux | `agents: {typo: {type: pi, command: typo}}` |
| claude-squad | `cs -p typo` |
| ccusage | `--pi-agent-dir ~/.typo/agent` |
| Tools that read `PI_CODING_AGENT_DIR` | Set it to `~/.typo/agent` for that command only; do not export it globally |

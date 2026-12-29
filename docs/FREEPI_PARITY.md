# FreePi CLI feature inventory and Typo parity checks

The published reference is [FreePi CLI 0.6.42](https://www.npmjs.com/package/free-pi-cli/v/0.6.42), whose verified npm `gitHead` is `95f3d4395ee8b68c60f121b41c8dc5377a74ba46`. Its package tree matches the source inspected at `73259a06b9eaa05860ff34d0a646d72c9e2cbaf5`. The earlier 0.6.41 reference had npm `gitHead` `c3c9bcd6f911e81bdd1f96bccbe7dd5fd8f9b877`. Bundled workflow files retain their 0.6.41 attribution. The original Typo 0.1.19 baseline is `c6dfab0b6fd110c5778cae10585b44bd0b5c8b32`. Terminal media landed at `04b77a4b9463c91fccefda2f79042ae6d26c5219` and provider setup at `9e175e82e4a0ae33c3f77b0c74d02fb24d9480d1`. The comparison covers the command-line product and its interactive terminal. FreePi source paths below are relative to `packages/cli/src`.

## Changes checked against FreePi CLI 0.6.43

Typo now identifies itself as `0.6.43`. These items were compared with the `packages/cli` source on the `free-pi` `origin/main` branch at `db9da9e2d`: the private-pair ad opt-out, ad impression rules, Gravity context and pixel, error wording, subagent session ids, the `healthy` catalog field and route suggestion, the 850,000 context window for Claude Opus 5.6 and Sonnet 5.6, `/bug`, deferred `--redeem` and the streak line. They were checked with unit tests only. The rest of this document records the 0.6.42 comparison.

## Feature list

These are the behaviors to compare. A tool name alone does not establish a match. Some entries depend on an account, an available model, a feature flag or an installed program.

| Area | FreePi features | Where to check |
| --- | --- | --- |
| Image output | Generate one image, choose aspect ratio and name, save to the project, show the result, open the original | `image-tool.ts`, `image-card.ts`, `local-open.ts` |
| Image input | Clipboard paste, file paths, individual and side-by-side previews, native model vision and text-model image questions | `paste-polish.ts`, `image-paste.ts`, `image-grid.ts`, `vision-tool.ts`, `provider.ts` |
| Screenshots | Preview an existing file, capture a local desktop or a loopback URL at desktop or mobile size, attach to vision models | `screenshot-tool.ts` |
| Vector images | Convert an image to SVG, poll a queued conversion, save and open the file | `svg-tool.ts`, `media-job.ts` |
| Video creation | Discover models, supply beats, cuts, camera, aspect ratio, audio, start and end images, references and trimmed URL clips | `video-tool.ts`, `video-link.ts`, `video-mp4.ts` |
| Video cost and recovery | Quote in credits, confirm once per price, submit with a ceiling, report progress, notify on completion, resume by job ID without submitting again, save the MP4 | `video-tool.ts` |
| Video display | Probe format, dimensions, frame rate and duration, display four frames, open the file in the local player, retain text without FFmpeg | `video-card.ts` |
| Audio | Decode PCM and float WAV, use FFmpeg for other supported formats, show a waveform and elapsed time, play, stop and clean up | `audio-card.ts` |
| 3D | Parse OBJ and binary or ASCII STL, report bounds and triangle count, render the shaded mesh with wireframe and grid, drag to rotate | `render-3d.ts`, `../skills/3d-cad` |
| Terminal | Inline graphics, truecolor half blocks, text fallback, narrow terminals, resizing, scrolling, input, local click targets, SSH restrictions, transcript replay | `image-pixels.ts`, `cli-chrome.ts`, `tool-view.ts`, `pi-launch.ts` |
| Startup | Help, version, logout, MCP, device login, referral, source, redemption, model, new, continue, resume, session and import flags | `cli-args.ts`, `main.ts`, `run.ts` |
| Accounts | Consent, guest trial, sign-in, sign-out, session reset, account dashboard, terms, privacy, feedback, bug reports, invites, referrals, redeem and owner gifts | `auth-flow.ts`, `guest-handoff.ts`, `commands.ts`, `bug-report.ts` |
| Plans and credits | Usage, plan, buy credits, free and premium balances, saved-credit preference, large-turn choices, paid fallback and replay | `usage-tool.ts`, `saved-credits.ts`, `big-turn.ts`, `free-fallback-prompt.ts` |
| Models | Catalog and cache, context limits, access tiers, reasoning level, model-switch cost notice, personal keys, fusion, confidential inference and proof | `provider.ts`, `model-picker.ts`, `byo.ts`, `fusion.ts`, `timp-e2ee.ts` |
| Common tools | Read, edit, write, search, shell, background jobs, MCP, code mode, tool search, web search, docs, builder stack, sites, todos and tool display | `pi-launch.ts`, `bg-shell.ts`, `web-tools.ts`, `sites-tool.ts`, `todo-tool.ts` |
| Sessions | Clear, rename, resume, import Claude Code, Codex and OpenCode history, copy code by number or picker, keyboard shortcuts, checkpoints and undo | `commands.ts`, `import-sessions.ts`, `import-opencode.ts`, `copy-code.ts`, `checkpoints.ts` |
| Agent workflows | Goals, project and global dreams with nonblocking review, one run per folder, status, apply and discard, single/parallel/chain/planner-led subagent modes, messages, plan submission, external coding agents, interactive choices, reverse engineering | `goal-mode.ts`, `dream.ts`, `subagents.ts`, `external-agents.ts`, `choice-tool.ts`, `commands.ts` |
| Local and connected tools | HTML artifacts, draft posts, Agent Drive, iOS simulator and Android emulator, Hive, Telegram remote sessions, Herdr and yearly recap | `artifact-tool.ts`, `tweet-tool.ts`, `agent-drive-tool.ts`, `mobile-tool.ts`, `hive.ts`, `remote.ts`, `herdr.ts`, `year-recap.ts` |
| Reliability and privacy | Trust, command and credential guards, Secret Shield, context warnings, loop and stall recovery, compaction, limits and retry policy | `project-trust.ts`, `secret-shield-ext.ts`, `loop-guard.ts`, `reasoning-stall.ts`, `compact-fallback.ts`, `error-notice.ts` |
| Distribution and defaults | Onboarding, ads, credits footer, help, updates, What's New, session resilience, on-demand skill guides, and a one-time follow-up hint | `header.ts`, `onboarding.ts`, `self-update.ts`, `whats-new.ts`, `skill-tool.ts`, `skill-helper-files.ts`, `../skills`, `../skills-gated` |

## FreePi CLI 0.6.42 comparison

The following behaviors are present in the inspected 0.6.42 source and current Typo worktree. These are source findings, not claims that the hosted service or account flow was exercised.

| Feature | FreePi CLI 0.6.42 source behavior | Typo implementation notes |
| --- | --- | --- |
| On-demand guide lookup | `find_skill` accepts exactly one short query, exact guide ID, or resource handle. Search returns up to three choices. Exact lookup returns one guide, and resource lookup returns a resource belonging to a previously loaded guide. | `find_skill` is available only in hosted FreePi mode. Typo validates selector and reply shapes, limits response size, and leaves local skill search available. Hosted lookup availability and service responses are unverified. |
| Privacy and model scope | Lookups can send the public FreePi model ID and a profile token. Trusted top-level project stack labels may be included. | Typo omits query search for private or unknown-origin models and asks for the returned name list instead. Exact IDs must match that list. Project stack labels are sent only for trusted projects and public origins. Query text is screened for credential patterns, Secret Shield values and crypto seed spans. The request does not include transcript or file fields. |
| Guide pins and resources | The CLI pins guide releases in session data and uses release-bound resource handles. It restores the latest guide after compaction. | Typo stores up to 16 pins in session custom data, re-reads a changed guide at its pinned release, checks that resource handles belong to loaded guides, and cancels stale lookups when session or model changes. |
| Direct guide command | `/skill:<id>` loads an exact hosted guide and appends optional task text. A local skill command with that ID takes precedence. Large-turn handling runs before sending. | Typo preserves local command precedence in the terminal and RPC. Interactive sessions check saved-credit consent before fetching a guide and estimate the expanded message before recording the pin. A declined or deferred command returns to the editor. |
| Specialized and conditional guides | The CLI requests `create-video` and `freepi-sites` guidance before relevant tool work. It can expose specialized guide variants based on account and project context. | Typo uses the active agent’s allowed tools and checks the video catalog before a first-turn guide request. The local fallback uses project markers and video eligibility. Hosted guide delivery is unverified. |
| Local guide helpers | The CLI allows five helper files: geometry and layout audits, coverage-ledger and findings validators, and a report schema. | Typo resolves only those five names to bundled local assets. It reuses the two existing audits, and materializes the other three files under the agent directory without executing them. |
| First-run follow-up | The CLI may show a non-blocking suggestion after a successful first completed assistant turn. A marker limits this to once per machine, and `FREEPI_NO_INTRO` suppresses it. | Typo checks for a visible successful reply and stores an agent-directory marker. An interactive resume without a startup prompt is eligible. The marker and eligibility checks have automated coverage. The hint has not been observed with a live FreePi account. |
| Subagent modes | FreePi's `subagent` accepts one task, parallel tasks, sequential chain steps or a workflow goal. FreePi's workflow mode uses a planner's structured plan, parallel workers and a reviewer. | Typo's `subagent` takes one task or up to 100 parallel tasks. Ordered steps and the planner workflow are the `workflow` tool (`dependsOn`, and the built-in `build`). Typo preserves custom single-agent selection and strictly validates grouped shapes, built-in roles and the 16 KiB per-task/goal limit. It uses the native permission and cancellation path. Groups in one session share four slots within the parent's lower limit. Each child keeps the selected provider and model. Typo returns progress updates and a summary of each run. With a local model, we observed parallel results in input order, a chain that passed the first reply to the reviewer and a structured plan followed by two workers and a reviewer. The workflow ran both in process and through separate Typo RPC children. Two groups of three tasks shared the four slots. Aborting an eight-task group stopped the four queued tasks. When a separate Typo process exited mid-reply, the chain stopped without starting the next step. |

The source lookup contract is `POST {baseUrl}/tools/skills` with a bearer token, selector, client/version/platform metadata, up to 128 active public tool names, and up to 16 eligible project-stack labels. The client rejects redirects and bounds requests and replies. The route deployment, guide catalog, account sign-in, model-specific responses, and live resource retrieval remain unverified here.

## Baseline checks

**Source match** means a corresponding code path exists. **Partial** names a specific difference. **Missing** means no corresponding entry point was found in the baseline source. None of these labels imply successful execution or a published release.

| Area | Baseline finding | Typo evidence |
| --- | --- | --- |
| Image output and vision | Partial. The tool returns raw generation JSON. The vision tool reads the whole file and infers its type from the extension. Every FreePi catalog entry advertises text input only. | `src/freepi/tools.rs`, `src/freepi/catalog.rs` |
| Screenshot, SVG and 3D | Missing. The baseline CLI regression stops at the missing `preview_3d_model` definition. | `src/freepi/tools.rs`, `tests/terminal_media.rs` |
| Audio, grid and video presentation | Missing. FreePi contains audio and grid components but its CLI source does not instantiate them. Treat their interactions as requirements and check that a user can reach them in Typo. | `src/interactive/transcript.rs`, `src/terminal_image.rs` |
| Video generation | Partial. Typo submits a prompt or fetches one status response. It lacks the quote dialog, reference handling, completion polling, file download and storyboard. | `src/freepi/api.rs`, `src/freepi/tools.rs` |
| Terminal | Partial. Typo already handles Kitty and iTerm2 placements, clipping and session replay. The other media types need controls and text or truecolor alternatives. | `src/terminal_image.rs`, `src/editor_viewport.rs` |
| Startup and account commands | Source match for help, version, logout, MCP, device login, attribution, redeem, model, continue, resume, session, sign-in, account links, feedback and referrals. Partial for guest handoff, owner gating, new and import flags. | `src/lib.rs`, `src/freepi/auth.rs`, `src/freepi/commands.rs` |
| Plans and models | Partial. Usage, purchase links, ads, personal providers and TIMP exist. Check subscription labels, spend choices, fallback, model tiers, windows, fusion and cache notices separately. | `src/freepi/credits.rs`, `src/freepi/catalog.rs`, `src/interactive.rs`, `src/timp_command.rs` |
| Common tools | Source match for file operations, foreground shell, MCP, code mode, search, docs, stack, sites and todos. Background jobs use `background_shell` and `/shells`. Check the FreePi names and arguments. | `src/tools.rs`, `src/agent.rs`, `src/freepi/tools.rs`, `src/background_shells.rs` |
| Sessions | Partial. Clear, rename, resume, Pi JSONL import and numbered code copy exist. Check external history import, shortcut and picker support, file checkpoints and undo. | `src/interactive.rs`, `src/session.rs` |
| Agent workflows | Partial. Goals, dreams, subagents, messages and external harnesses exist. Check limits, plan and choice tools, agent discovery and command names. | `src/agent.rs`, `src/dream.rs`, `src/subagent.rs`, `src/harness/` |
| Local and connected tools | Missing dedicated entry points for artifacts, draft posts, Drive, mobile devices, Hive, Telegram, Herdr and yearly recap. | `src/freepi/tools.rs`, `src/interactive.rs` |
| Reliability and privacy | Partial. Typo has separate permission, credential, retry and compaction logic. Check reversible secret masking, stall recovery, escalation and automatic fallback independently. | `src/permissions.rs`, `src/freepi/guard.rs`, `src/retry.rs`, `src/compaction.rs` |
| Distribution and defaults | Partial. Typo ships a distinct welcome screen, help, signed update path and built-in skills. Check the bundled workflows and update handling independently. | `src/builtin_files.rs`, `src/interactive/startup.rs`, `src/freepi/header.rs` |

## Checks after implementation

**Observed** means the real Typo binary or tool ran with local files and real programs. **Tested** identifies narrower automated checks. **Implemented** identifies code present without an end-to-end check of the service, device or account. The results below describe the development build. See [Using FreePi in Typo](FREEPI.md) for commands and prerequisites.

| Feature | What was checked | Limit or difference |
| --- | --- | --- |
| Image output | Observed a 512 × 512 PNG in the terminal. Tested private, collision-safe file creation, generation arguments and the daily allowance and regeneration instructions exposed by `--describe`. | Generating an image against a live account and launching a desktop viewer were not exercised. |
| Image input | Observed a pair of images side by side. Tested paste identifiers, attachment ownership, file limits and session replay. Implemented both direct vision input and the text-model vision service. | No live vision model request or physical clipboard operation. |
| Screenshots | Observed a real project file and Chromium captures of a loopback page at 1440 × 900 and 390 × 844. Tested rejection of parent paths, remote hosts and URL credentials. | Operating system desktop capture and sending images to a model were not exercised. |
| Vector images | Implemented upload, queue polling and SVG output under `svgs/`. Tested local input and output restrictions and polling with a missing, relative or foreign URL. | No hosted conversion or desktop viewer launch. |
| Video creation | Observed two separate linked clips processed by yt-dlp and FFmpeg in one request and cleaned up afterward. Tested model schema generation, prompt requirements and incompatible inputs. | No hosted render was submitted. |
| Video cost and recovery | Tested missing confirmation, premium and purchased balances, refund messages, model availability and job ID validation. Implemented interactive quotes, price ceilings, polling, notifications, MP4 saving and `resume_video`. | Quoted prices, billing and recovery of a live paid job were not exercised. |
| Video display | Observed four distinct frames, dimensions, duration and frame rate from a 1280 × 720 MP4, plus the size fallback without FFmpeg. | The desktop player is unavailable over SSH, as in FreePi. |
| Audio | Observed an MP3 waveform with a 13-second duration. Tested WAV decoding, progress bars, the stop redraw, play and stop symbols, and SSH restrictions. | Audible playback on a local sound device was not exercised. |
| 3D | Observed a shaded 960-triangle OBJ, drag rotation in fullscreen and directional rotation in the scrolling terminal. Tested OBJ indices, ASCII and binary STL, bounds, oversized files, broken geometry, keyboard rotation of the newest preview and replacement of a model at the same path. | Dragging uses fullscreen mouse reporting. Directional commands work in both modes. |
| Terminal | Observed the regular and fullscreen interfaces at 1440 and 390 pixels wide with a real pseudo-terminal, xterm.js and Chromium. In regular mode, xterm.js decoded the iTerm2 inline images for the PNG, grid, video frames and mesh. Tested clipping, size limits, text fallback, replay and image placement. | Fullscreen uses Kitty or falls back to truecolor blocks when available. Physical Kitty and iTerm2 displays were not inspected. |
| Startup | Tested argument handling, help layout, session flags and `--describe` schemas in `tests/arguments.rs` and `tests/terminal_media.rs`. | Typo retains its startup screen and command names. |
| Local skills and help | Observed Typo RPC connecting to a real local llama.cpp server, expanding `/skill:cad-print-mesh` and handling a separate second prompt. Inspected the help view at 390 px and 1440 px in Chromium. | No hosted skill lookup or account-backed guide request was exercised. |
| Accounts | Tested guest entry, issuer-bound account storage, sign-in selection, account changes across all three FreePi routes and command validation. Implemented guest transfer, owner-only gifts, account links and feedback. | A trial starts explicitly with `/login guest`. No live account changes or feedback submissions. |
| Plans and credits | Tested plan labels, unknown prices and balances, template expansion, steering and queued follow-ups, large-turn decisions, saved credits and fallback rules in `freepi::credits` and `freepi::spending`. | No purchases, redemptions or paid model requests. |
| Models | Tested cached pricing, scoped private-model startup, aliases, model limits, personal provider origin checks, Fusion handoff and rejection of unpinned private models. | No live private model was available. See the [bridge verification limits](../src/freepi/timp/README.md#verification-boundary). |
| Common tools | Tested a real background process and its timeout, job controls, aliases, todo IDs, tool display modes, web parameters, site manifests and exclusion of local artifacts and hard links. | Hosted search, tracking and site management were not exercised against an account. |
| Sessions | Tested external history readers, code selection and shortcuts, file checkpoints, conflicting changes and recovery of a missing session file without duplicate RPC entries. | External application histories depend on locally available files. |
| Agent workflows | Observed `/dream status`, `apply`, `discard` and `--dry-run` in an empty project. Tested cancellation, duplicate jobs, pending proposals, session changes, review cutoffs, backups and file conflict checks. Also tested choice and plan validation and agent discovery. | Typo retains its own goal and subagent runtime. Applying reviewed changes requires macOS or Linux. The project dream review and external agent sessions were not tested with a live model. The optional reverse-engineering launcher is absent. |
| Local and connected tools | Tested artifact paths, Drive symlinks and size limits, mobile device selection, paginated room prompts, filtering real file searches, Herdr status and recap handling. | No live Drive operation by Typo, simulator control, Hive session, Telegram link or social post. |
| Reliability and privacy | Tested Secret Shield on short and split stream fragments, interleaved tool calls, escaped JSON strings, oversized fields, scan limits and hosted tool arguments. Also tested prompt eligibility, badge visibility, stalled replies, limits, compaction and session recovery. | No provider outage or account lockout was induced. |
| Distribution and defaults | Tested skill discovery, project-specific activation, user overrides and package contents. | Typo uses its signed updater and built-in browser skill. Typo’s security review covers defensive maintenance and verification of fixes. It omits the penetration-testing workflow. No release was published. |

### Reproducing local checks

Run the [preview examples](GETTING_STARTED.md#in-terminal-media-preview) from the directory containing your files. The offline integration tests use the actual CLI and project image. The focused library tests cover file handling, rendering and the FreePi command and tool logic.

```sh
cargo test --locked --test terminal_media
```

```sh
cargo test --locked --lib -- media:: mesh:: audio_card:: \
  video_card:: waveform:: media_file:: screenshot_tool::
```

The optional Chromium and linked-clip tests in `src/screenshot_tool.rs` and `src/freepi/video.rs` require local inputs and installed helpers. They are ignored by default. A successful local check cannot establish whether a provider accepted a request or charged the quoted price.

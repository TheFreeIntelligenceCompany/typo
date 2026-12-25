# FreePi in Typo

Typo includes FreePi and personal providers in one harness. The [startup preference](CONFIGURATION.md#free-mode-at-startup) is on by default. Choosing a personal model switches off FreePi behavior for that session, regardless of the preference, except [web search](#web-search-with-any-model).

## Web search with any model

Once you have signed in to Freepi with `/login`, every model gets `web_search` and `docs_lookup`: your own OpenRouter or other API key, a sign-in with another provider, or a local model. Typo shows them as **Web search (Freepi)** and **Docs lookup (Freepi)**. A guest trial does not include them.

- **What is sent:** only when the model calls one of these tools, Typo sends Freepi the search query (for docs lookup the library name, query and library ID), the number of results asked for, your Freepi sign-in and the client version. It does not send the conversation, your files or your other provider's key. Secrets that Typo recognizes in the query are masked before it leaves, with Secret Shield on or off. These requests ask for no sponsored results.
- **Cost:** lookups count against your Freepi account, as they do with a Freepi model.
- **Failures:** an expired sign-in, no connection or a reached limit shows as a failed tool result that says which, and the reply continues.
- **Switching it off:** add `"-web_search"` and `"-docs_lookup"` to [`defaultTools`](CONFIGURATION.md), run with `--exclude-tools web_search,docs_lookup` (or `--tools` without them, `--no-tools`, `--offline`), or add a `deny` permission rule (`typo guide permissions`). Ask mode asks before each call and read-only mode refuses it.
- A tool of your own with the same name (extension or SDK) replaces Freepi's.

No other Freepi tool, ad or account request starts in such a session.

Use `/free` to switch providers in a running session. You can also use `/free on`, `/free off` or `/free MODEL`. The FreePi model picker shows whether a model uses the daily allowance, unlimited free access or paid credits. The usage multiplier comes from the catalog. If a refresh fails, the picker flags the cached list. When switching would resend at least 2,000 tokens to a more expensive model, Typo explains the cost before you send another message. Keyboard cycling stays in the current mode. When you bring an existing personal conversation to FreePi, Typo explains how FreePi uses data and lets you continue, start fresh or cancel.

The selected model controls the tools, prompt, footer and account requests. In FreePi mode you see an allowance meter and, when available, a banner above the editor. Choosing a personal provider restores the standard Typo controls. A bare `/model refresh` on a personal account skips FreePi. Session history stays in the selected session.

## Skill guides

Use `/skill:<id>` to load a specialized guide by its exact ID, followed by optional task text. A matching local skill takes precedence. In the terminal, Typo asks about saved credits before fetching the guide. It then estimates the cost with the guide and your task included. If you cancel or choose to shorten the conversation first, the original command stays in the editor. If the hosted guide cannot be loaded, Typo tells the model to continue with your task without that guide. Local skills remain available offline.

During a hosted FreePi turn, the model can call `find_skill` with one short task query, an exact guide ID, or a resource handle from a guide already loaded in the session. A query can return up to three guide choices. The model can then load an exact guide or one of its listed resources. Specialized workflows can load guidance for video creation or FreePi Sites when those features are available.

Guide lookup sends the selector and limited client context to the configured FreePi API. It may include the active public FreePi model, a profile token returned by FreePi for later lookups, and top-level project-stack labels only when the project is trusted. Private or unknown-origin models use guide-name lookup instead of sending a task query. Lookup text is checked for recognized credentials, Secret Shield values and crypto seed phrases. Typo does not add chat history or file contents to the lookup request. In shared rooms, the host must approve each lookup, even before anyone else has sent a message. If an extension changes the request after approval, Typo blocks the change and requires a new request. Automatic restoration skips any lookup that would need your permission.

Typo pins loaded hosted guides to their release in the session and restores the latest pin after compaction. Resource handles must belong to a guide loaded in that session. The geometry audit, layout audit, coverage validator, findings validator and report schema come from Typo’s bundled files. Typo writes the files a guide needs under the agent directory. Looking up a guide never runs the helper scripts.

Typo can suggest a follow-up once after a successful FreePi reply in a new or resumed interactive session. Starting with a prompt or attachment skips the suggestion. Empty replies and failed turns leave it available for later. The marker is stored under the agent directory. Set `FREEPI_NO_INTRO=1` or `FREEPI_NO_INTRO=true` to suppress the suggestion.

See the [feature inventory and verification record](FREEPI_PARITY.md) for the version and scope of the comparison.

## Creating and inspecting media

You can use [local previews](GETTING_STARTED.md#in-terminal-media-preview) without an account, including in an offline session. A preview reads files inside the project. Quoted paths work. For example, use `/preview "front view.png" "side view.png"` to compare two pictures. Ask for a preview in a FreePi conversation to use the same renderer through a tool.

| What you want to do | What Typo does |
| --- | --- |
| Generate a picture | `generate_image` accepts a prompt, an optional filename hint and a ratio of 1:1, 16:9, 9:16, 4:3 or 3:2. It saves one image under `images/` and displays it. Each call uses part of your daily allowance. The tool instructions tell the model to generate or regenerate only on request. |
| Ask about an image | `look_at_image` accepts a PNG, JPEG or WebP up to 5 MiB. A vision model receives the image. A text-only model uses FreePi's vision service. Pasting an image into the FreePi editor adds a numbered attachment you can remove as a unit. |
| Capture a screenshot | `capture_screenshot` can inspect an existing project image, use Chrome, Chromium or Edge for a desktop or mobile view of a loopback URL, or use the local desktop capture tool. New captures go to `.freepi/screenshots/`. |
| Convert an image to vectors | `image_to_svg` waits for the conversion if queued, then saves an SVG under `svgs/`. |
| Inspect a mesh | `preview_3d_model` draws a shaded OBJ or binary or ASCII STL with its triangle count and bounds. The limits are 25 MiB and 250,000 triangles. Drag inside the model in fullscreen, or use `/preview --left FILE`, `--right`, `--up` or `--down`. |
| Inspect local media | `preview_media` shows up to four pictures, video details and four sampled frames, or an audio waveform. `/preview --play FILE` controls local playback. `/preview --stop` stops it. Use `/preview --open FILE` to open the original. |

Typo supports Kitty and iTerm2 image placement, truecolor text graphics and a plain summary. Video previews use `ffprobe` and `ffmpeg`. PCM and float WAV waveforms work without those binaries. Windows native playback supports WAV files. Opening files, sound playback and desktop capture are disabled over SSH. See [media configuration](CONFIGURATION.md) for local player requirements. Previewing media inside a terminal does not play a movie inline. The video card shows four frames and opens the full file in a local player.

### Video generation and recovery

In an interactive FreePi session, ask for a short video and describe the subject, shots, camera, lighting, setting, style, sound and duration. Typo discovers the models available to the signed-in account. The `create_video` tool and matching workflow appear when the catalog contains a usable model. Options include cuts between beats, a first and last frame, reference images and clips. For linked clips, install `yt-dlp` and FFmpeg and specify start and end times in seconds. The limit is three reference videos in all, up to 60 seconds per linked clip and 120 seconds of linked footage total. Typo removes the temporary clips after reading the references.

Typo shows which balance the render will use, how many credits it costs and how many you have. Check whether the quote uses premium or purchased credits, then select **Render video** or **Cancel**. The submitted job has a price ceiling. An unattended prompt, print command or RPC client cannot approve a new video. Keep the job ID. You can wait for the result or continue working while Typo follows the job in the background.

To collect an existing job after an interruption, ask Typo to use `resume_video` with its ID. This reads the existing job without submitting a second render. When it finishes, Typo saves the MP4 under `videos/` and shows the preview. If the service refunds a charge, the refund goes to premium credits even when the original charge used purchased credits. A timeout or cancellation of local polling does not cancel an already submitted job. If `/new`, `/resume`, `/fork`, `/clone`, `/import` or a provider switch stops the background follow, Typo shows the job ID to use with `resume_video`.

## Privacy boundaries

- A session on another provider cannot start a subagent on FreePi. Switch the session to FreePi with `/model` first.
- **Use an existing FreePi token** in `/login free-pi` asks for the token and checks it with FreePi before saving it.
- `--api-key` is used for FreePi only when the model is named with `--model free-pi/<id>` or the key is a FreePi token.
- After you switch providers, FreePi requests send `x-ad-context: none` while the latest exchange came from another provider. Switching away stops pending FreePi account and banner requests.

Typo refreshes your account (`GET /me`) once per model reply. The interactive app does it when the reply ends. Print, RPC and subagent runs do it when the request is sent, because they can exit right after the reply. FreePi limits accounts that send requests without checking in, so keep this while ads are off.

## Ads

**Ads are off until Typo launches.** `ADS_ON` in `src/freepi/mod.rs` is `false`, so Typo requests, shows and reports none, and every request opts out of ad context (`x-ad-context: none`). Web search returns no sponsored results. The rest of this section describes how they work when it is on.

Typo asks for and reports ads only while an interactive terminal is showing them. Print, JSON, RPC and subagent runs send no impressions. Each message you send to FreePi asks for one ad, including messages queued while Typo is working. The first message reuses the ad fetched at launch. When FreePi has no ad for a message, the card disappears. Private models and other providers show no ads, and Pro and Max plans are ad-free. The ad context includes your latest message and the latest reply, with recognized secrets masked. Secret Shield can stay on: ads remain relevant to the conversation. Gravity ads also get the `x-gravity-context` header, and their tracking pixel is fired once, when at least half of the card is on screen. The card is labeled `Sponsored` and shows the complete ad text. Its link goes straight to Gravity (`x-ad-clicks: direct`), and Typo reports the click to FreePi (`clicked` on `POST /ads/impression`) when it opens your browser. Gravity counts Typo separately from the FreePi CLI, under the placement `freepi-cli-typo`.

## Errors, outages and bug reports

FreePi errors are shown as plain text with a next step. A model that no route can serve is marked `no route` in `/model`. When such a request fails and FreePi suggests a free model, Typo offers to switch and resend. In FreePi mode `/bug <what happened>` sends the text to FreePi. Other providers keep the Pi bug report flow.

## Account and session controls

- Use `/login guest` to start a trial where available. `/login free-pi` signs in or connects a guest account. Choosing Free Mode at startup leaves account consent to the sign-in flow. A returning guest gets a sign-in reminder. Signing in again refreshes the active FreePi model, including Defense and private routes, and clears the previous account’s credit decisions and secret mappings.
- `--redeem CODE` before you sign in keeps the code and redeems it once sign-in completes. An active streak of two days or more is shown at startup and in the footer.
- `/usage` shows available credits, plan and refill information. `/spend-bonus-credits ask` and `/spend-bonus-credits auto` set the saved-credit preference. When Typo is using a cached list, a model previously offered against the daily allowance may now use premium credits. In Ask mode, Typo requests separate approval for this. If the balance or access tier is unknown, Typo offers to send once or go back to editing. If a premium model lacks rates for an estimate, Typo stops the request. Typo checks the expanded message, including templates, and rechecks queued messages before sending them. A declined follow-up returns to the editor after the turn ends. Large requests may offer editing, compaction with an available free model or a fresh session. A suggested model change leaves the resend decision with you.
- `/dashboard`, `/buy-credits`, `/invite`, `/referrals`, `/redeem`, `/close-other-session`, `/tos`, `/privacy-policy`, `/feedback` and `/bug` cover account and support actions. Only an owner account can use `/gift`. `/d` dismisses a yearly recap when one is available.
- `/secret-shield on` masks recognized secret patterns before sending text to FreePi. Local operations can use the original text. Typo masks it again before forwarding arguments to hosted tools. It also masks the password inside a database or other address, such as `postgres://user:PASSWORD@host/db`, `user:PASSWORD@tcp(host)` and `Server=…;Password=…`, and leaves the user, host and database name readable. The model sees a placeholder and Typo puts the exact password back when a tool runs. Variables such as `${DB_PASSWORD}` stay as written. A password on its own, away from an address, is masked only when a label such as `password=` or a known key format identifies it. The reversible mapping lives in memory for the session. If an individual text field exceeds 2 MiB or the scanner reaches a limit, Typo stops the request. Shorten or split the text and try again. `/secret-shield status`, `clear` and `off` inspect or reset it. `FREEPI_NO_GRAVITY_PIXEL=1` separately opts out of ad context.
- `/import` opens the session importer for Claude Code, Codex, OpenCode or Pi JSONL. A long history keeps its newest 5000 messages and says how many older ones were left out. `/copy-code N` selects a recent fenced block, newest first. `/copy-code pick` opens the chooser.

 `/tools compact` shortens tool output and counts repeated calls of one tool in a single row. Choose `full` for details or `hidden` to suppress routine output. Media cards and tool failures remain visible.
- `/jobs` lists background commands. `/jobs output ID` reads output, `/jobs stop ID` stops a running command and `/jobs clear` removes finished entries. `/agents` lists supported external agents. Delegating to an external harness requires the Unix subagent runtime and local confirmation.
- `/hive` hosts a shared session. Manage it with `/hive take`, `/hive kick USER` and `/hive end`. `/remote` links Telegram and `/remote off` ends the link. Shared sessions keep a trust marker across resumes. You can read long incoming prompts page by page before choosing Send. Shared searches filter protected paths from each result. Decisions about local privileges stay in the terminal.

### Reviewing past sessions

In a trusted FreePi session, use `/dream --dry-run` to preview improvements to project and global instructions and skills. Typo asks before sending review material to the selected model. It uses up to ten previous sessions from this folder, excluding the current conversation, shared sessions and private-model sessions. The review uses the selected model’s credits. The dry run leaves the files and review date unchanged.

On macOS or Linux, run `/dream` to start a review in the background. You can keep using the terminal. Only one review runs per folder. If a proposal arrives while you’re working, Typo holds it until you’re ready.

- `/dream status` shows whether the review is running or a proposal is ready.
- `/dream apply` opens the proposal so you can review the changes and decide whether to save them.
- `/dream discard` drops the pending proposal and leaves your files alone.

The pending proposal stays in memory for the current session. Changing sessions or accounts clears it. On Windows, use `/dream --dry-run` to see the edits and apply them manually. Typo checks the files again before applying a change and backs up existing files under `dream-backups/` in the agent directory. Use `/dream --reset` to include older sessions again. A user-defined `dream` prompt or extension keeps its existing behavior. The local `typo dream` digest is available independently of FreePi.

### Subagent delegation

Use the native `subagent` tool for one task or a group. A single task can use a custom agent mode. Groups use four built-in roles. Every role has the same tools and permissions as the session that starts it. Add `read_only: true` to one task, or to the whole call, to limit agents to reading. A group member cannot start more agents. A single task resolves named local modes first, then matches built-in roles regardless of capitalization. Typo rejects an unknown name before launching a worker. If you have an agent file named after a built-in role, its `mode: read_only` and `tools` limits also apply to that role in groups and workflows. When you have trusted a project’s files, its rules and hooks also apply to subagents in the same folder, including when you chose **Trust this session only**.

- Use `tasks` for 1 to 100 independent tasks. All agents of a session share its `maxSubagents` slots (100); further tasks of a group wait for one.
- Use `chain` for one to eight steps in order. Each `{previous}` marker inserts the preceding step's reply. The chain stops at the first failure.
- Use `workflow` for a goal that needs planning and review. The planner, which only reads, submits one structured plan with up to eight tasks. Typo runs workers in parallel and gives the reviewer the goal, complete plan and a bounded summary of each result. If the planner omits the plan or submits more than one, Typo marks the planner as failed and stops.

This chain asks a scout to summarize a parser and a reviewer to check the summary.

```json
{"chain":[{"agent":"scout","task":"Find the parser entry point and summarize its inputs."},{"agent":"reviewer","task":"Check this summary for gaps. {previous}"}]}
```

For a planner-led review, send the goal as the only property inside `workflow`.

```json
{"workflow":{"goal":"Check how the parser handles invalid input and identify any missing tests."}}
```

On FreePi, subagent requests are filed under the parent session, so parallel children are not refused as concurrent sessions.

`background: true` with `tasks` starts each task as its own background agent with its own handle and returns at once; tasks over `maxSubagents` are named as not started. `chain` and `workflow` run in the foreground and say so.

Use one mode per call. Empty fields (`null`, `""`, `[]`) are ignored, as are keys that cannot change what a child may do, such as `handle` or `background`. `read_only: true` (or `mode: "read_only"`) limits every child to reading. Anything else that sets scope or runtime (`tools`, `cwd`, `model`, `agent`) is refused on a group, and the error says what to send. `timeout_secs` and `max_turns` are accepted and apply to each child. A grouped task or goal can contain up to 16 KiB of text. Typo limits each reply in the group result to 16 KiB (`wait_subagent` with one `subagent_id` returns the whole report) and each expanded chain step to 32 KiB. Cancel the parent turn to stop the group, including tasks waiting for a slot. The result then holds the reports of the children that had finished. Each member has a ten-minute limit unless `timeout_secs` says otherwise, never more than the parent's time allowance. Read-only members can inspect git with `git_inspect`, and `send_message` continues a completed member (see the [subagent guide](../src/guide/subagents.md)). The result includes each child's role, status, elapsed time and reply or error. These calls do not create saved workflows managed by `workflow_save`, `workflow_run` or `workflow_status`.

### Workflows and connected tools

Use `web_search` for search, `docs_lookup` for library documentation and `freepi_stack` for product tracking and reports. `create_website` publishes a project folder with a root `index.html` or an inline file map. `manage_websites` lists sites, versions and data. Directory publishing omits the project’s local `artifacts/` folder and linked copies of those files. Rollback and unpublish require interactive confirmation.

`create_artifact` saves a self-contained HTML file and refreshes `artifacts/index.html`. `draft_tweet` prepares a draft. For queued SVG or post jobs, Typo uses the configured FreePi endpoint even if the reply omits a polling URL. Use `/drive setup` with the Agent Drive CLI to enable `agent_drive_save`, `agent_drive_get` and `agent_drive_list`. Drive checks the resolved upload path, including symlinks, and installs a download only after it finishes within the size limit. `mobile_device` controls supported local simulators and emulators when the platform tools are installed.

When offline, using only an inference key or running with hosted guide lookup disabled, the FreePi prompt includes the applicable [bundled workflows](../src/builtin_skills/freepi/) from [free-pi-cli 0.6.41](https://www.npmjs.com/package/free-pi-cli/v/0.6.41) under its [MIT license](../src/builtin_skills/freepi/LICENSE). Typo supplies its own browser skill and a defensive `freepi-security-audit` workflow for configuration, user data, dependencies and verification of fixes. User-defined skills take precedence. Project markers enable the relevant stack-specific workflows. In Fusion, the agent gathers context, uses `fusion_plan` to prepare a checklist, then hands the plan to the executor. `ask_user` appears when choice prompts are enabled. A planner can submit a structured plan with `submit_plan`.

### Private models and personal keys

When the catalog provides a private target with pinned enclave measurements, Typo routes that model through the [TIMP bridge](../src/freepi/timp/README.md). This requires Node 24. If the saved private model is missing from the enabled models, Typo waits for you to choose a model with `/model`. A missing pin, failed verification or unavailable bridge stops the request. Typo does not downgrade it to a public request. `/proof` shows the most recent accepted proof for that model and session. The bundled verifier checks the quote and measurements. It does not evaluate current Intel revocation and TCB collateral. A separate upstream gateway needs its own token.

Set `FREEPI_BYO=1` to enable `/connect` and `/disconnect` for supported personal providers. Keys entered here use the provider's own adapter and origin and are stored in Typo's local credential store. The provider picker and standard `/login` remain available.

### Session recovery

The FreePi loop guard defaults to 40 autonomous turns or three automatic compactions. Typo can retry a silent answer once. A failed automatic summary caused by a capacity limit can use shorter summaries, bounded chunks or a local checkpoint. If a FreePi session file disappears, Typo can restore it from the complete in-memory transcript. Existing or concurrently replaced files are never overwritten by this recovery path. RPC consumers receive only new entries after the file is restored.

### Chromatic

In the [Typo Chromatic Mac app](../examples/chromatic/README.md), accept the current terms if you agree, scan the one-time Web Connect QR code and match the code on your phone. Approval renews outdated consent on your account. Sign-out ends the local session and leaves other devices signed in. The standalone cartridge's public QR signs in the phone only.

Chromatic checks for `free_unlimited` access before each turn. FreePi can still spend bonus or purchased credits if its free route fails. Read the credit notice and press **Start** on **Send once** to confirm each prompt.

## Architecture Overview

The provider modules live under `src/freepi/`. The interactive host, editor and renderer are shared with the rest of Typo.

| Module | Responsibility |
| --- | --- |
| `src/freepi/mod.rs` | Provider IDs (`free-pi`, `free-pi-defense`, `free-pi-private`), origin normalization, env helpers, shared `RuntimeState` (`session_id`, `turn_id`, credits, active ad token, telemetry buffers) |
| `src/freepi/http.rs` | Blocking HTTP JSON client via `curl --config -` stdin transport (tokens never appear in `argv`) |
| `src/freepi/credentials.rs` | Symlink-safe, origin-bound `0600` storage for `credentials.json`, `consent.json`, `attribution.json`, `pending-login.json` (also reads legacy `~/.free-pi/agent/credentials.json`) |
| `src/freepi/api.rs` | Typed FreePi API client for `/client-version`, `/auth/*`, `/me*`, `/session/reset`, `/bug-reports`, `/tools/*`, and `/sites/*` |
| `src/freepi/auth.rs` | Interactive consent (`CONSENT_VERSION = "4"`), version gate (`min`/`latest`), guest trial, browser connect login, GitHub device-code login, and `logout` (`/auth/logout-all`) |
| `src/freepi/catalog.rs` | Dynamic catalog sync via `GET /client-version` cached in `models-store.json`, `free-pi-defense` splitting, per-model context windows, optional `prompt_cache` lifetimes, and `compat.supportsDeveloperRole = false` |
| `src/freepi/credits.rs` | Display-only credits math (`CREDITS_PER_USD = 40000 / 3`), footer credits meter, low-credit warnings, and `/usage` formatting |
| `src/freepi/errors.rs` | Full FreePi `ERROR_CODES` taxonomy, user-friendly error rewriting, and non-retryable classification (`hourly_ceiling`, `concurrent_session`, `daily_cap`, etc.) |
| `src/freepi/ads.rs` | `/ads/next` & `/ads/impression` (sends `x-ad-layout: 2` `x-ad-placement: freepi-cli-typo` and `x-ad-clicks: direct`), framed above-editor ad card, 5 rows or more for long copy, (`┌ Sponsored ──┐`) with lavender normal / amber hover highlight, full-banner OSC 8 + SGR click handling, and secret-redacted `x-ad-context` (`x-ad-context: none` when opted out) |
| `src/freepi/header.rs` | FreePi compact startup header (`›π free-pi v… · 🔥 … · Free Unlimited: limited time`, `cwd (branch)`) and amber-bordered `Update Available` banner when `/client-version` advertises a newer release |
| `src/freepi/guard.rs` | Tool credential guard (blocks reading/exfiltrating `credentials.json`, `auth.json`, `byo-credentials.json`) and FreePi-scoped completion headers (`x-session-id`, `x-turn-id`, `x-client-version`, `x-freepi-*`) |
| `src/freepi/tools.rs` | Provider-scoped tool schemas, interactive capability checks and dispatch. See `typo --describe` for the complete tool list. |
| `src/media.rs`, `src/media/view.rs`, `src/mesh.rs`, `src/waveform.rs` | Project file previews, transcript replay, rendering and local controls |
| `src/freepi/commands.rs`, `src/interactive/freepi.rs` | Account, session, sharing and spending commands |

## CLI Subcommands & Flags

- `typo logout` — Revoke server-side FreePi sessions (`POST /auth/logout-all`) and clear local credentials.
- `--device-login` — Force GitHub device-code login (`POST /auth/github/device`).
- `--redeem <code>` — Redeem a FreePi credit or promo code on startup.
- `--ref <code>` / `--src <channel>` — Persist first-touch referral and signup attribution.

## Update Channel (Coexisting with `free-pi-cli`)

- Typo sends `x-client-name: typo` and `x-typo-version: <Cargo.toml version>` alongside `x-client-version` (`0.6.43`) on FreePi API requests so `api.freepi.ai` can manage Typo releases separately from npm `free-pi-cli`.
- `GET /client-version` may return an optional `typo: { min, latest, notice }` object; the `Update Available` banner only appears when `typo.latest` / `typo.min` is newer than the running Typo binary.
- `GET /client-version` models may carry an optional `prompt_cache: { supported, short, long, supports_long_retention }` (seconds), mapped to `promptCache.short` / `promptCache.long` and `compat.supportsLongCacheRetention` for both `free-pi` and `free-pi-defense`. A completion may carry `freepi_cache: { ttl_seconds, expires_at }`, which wins for that turn. Missing or malformed values mean the lifetime is unknown. See [Idle compaction](CONFIGURATION.md#idle-compaction).
- Running `/update` inside Typo invokes `typo update --self` (SHA-256–verified GitHub Release update, or npm for a global npm install) and prompts `/reload` to hot-reload in place.

## Environment Variables

- `FREEPI_BASE_URL` — Override API base URL (default `https://api.freepi.ai`).
- `FREEPI_API_KEY` — Inference key when no account is signed in. Sign in to use account tools, including video generation.
- `FREEPI_DEVICE_LOGIN=1` — Force GitHub device-code sign-in.
- `FREEPI_NO_GRAVITY_PIXEL=1` — Opt out of ad context (sends `x-ad-context: none`).
- `FREEPI_REF` / `FREEPI_SRC` — Default referral code / signup channel.
- `TYPO_CHROME_PATH` selects an installed Chromium-based browser by absolute executable path for localhost screenshots.
- `FREEPI_NO_TIPS=1` hides the reminder to review earlier sessions.
- `FREEPI_BYO=1` enables the personal key commands.
- `FREEPI_NO_CHOICE=1` disables interactive choice prompts. `FREEPI_CHOICE=1` requests them when the local setting permits.
- `FREEPI_MAX_AUTONOMOUS_TURNS` and `FREEPI_MAX_AUTONOMOUS_COMPACTIONS` set loop thresholds. `FREEPI_NO_LOOP_GUARD=1` disables these pauses.

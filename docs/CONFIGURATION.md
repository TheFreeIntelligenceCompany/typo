# Typo Configuration Reference

Typo keeps global configuration in `~/.typo/agent/` by default.

> **Pi 1.0.0 compatibility:** Typo checks `TYPO_*` environment variables first and seamlessly falls back to Pi's `PI_*` variables so existing Pi workflows continue to work unchanged.

## Free Mode at startup

Global `freeModeAtStartup` defaults to `true`. Choose **Free Mode at startup** in `/settings` to change automatic selection for future launches. When you have no saved model, Typo prefers an available FreePi account. If you explicitly choose Free Mode and FreePi is unavailable, Typo waits for you to sign in or choose a personal account. It never substitutes a personal key for that choice. Set it to `false` to exclude both FreePi providers from automatic selection, including saved FreePi defaults. You can still select FreePi explicitly.

`/model` shows each model's price per million tokens when the catalog knows it. A provider you signed in to with an account says `your subscription` instead (`your ChatGPT sign-in` for **Sign in to ChatGPT**). `/favourites` (also `/favorites` or `/scoped-models`) picks your Favourite models: **Enter** adds or removes, **Ctrl+S** saves, **Esc** discards unsaved changes. Ctrl+P switches between them, and a `/model` search with no favourite match searches every model. The first model you choose with `/model` is saved as the default. Later choices last for the session unless you press **Ctrl+S** in the picker. Typo starts on the saved default even when it is not a favourite; if it is no longer available, it starts on the first favourite. `--models` limits a run to the models you name.

A thinking level you pick in the chat, with `/thinking` or `Shift+Tab`, or in `/model`, where `Shift+Tab` changes the level of the highlighted model and **Enter** applies both, is remembered for that model (`modelThinkingLevels` in settings), so `off` stays `off` after a restart. `Shift+Tab` during a reply applies from the next model call. **Ctrl+S** in `/thinking` also makes it the default for models you have not set. Clear a remembered level in `/settings` → **Default thinking level per model**. RPC, the SDK and `--thinking` change only the current run.

With your own provider, Typo contacts that provider and `pi.dev`, which supplies the public model catalog. It sends `pi.dev` the provider name and no key. Set `TYPO_OFFLINE=1` to skip catalog refreshes. FreePi is not contacted, unless you have signed in to Freepi and the model calls [`web_search` or `docs_lookup`](FREEPI.md#web-search-with-any-model), which send Freepi only the query.

An explicit model, command-line model scope or available restored session model takes priority. A saved personal provider stays personal even if its model is unavailable. If a saved session model disappears, Typo looks for a replacement on the same provider. The startup chooser runs on ordinary interactive launches without an existing choice or configured default. Esc opens Typo without saving a choice, and Typo asks again next time. Scripted prompts, explicit models, resumed sessions and `--offline` skip the chooser.

Use `/free` to switch the current session or `/model` to select a model. The active provider controls credits, hosted tools and automatic FreePi requests; [web search](FREEPI.md#web-search-with-any-model) comes with every model once you have signed in. Keyboard model cycling stays within the current mode. FreePi is ad-supported and may use conversations for training. [FreePi account and privacy details](FREEPI.md)

[Typo Chromatic](../examples/chromatic/README.md) starts each FreePi login with a new private directory for `HOME`, `TYPO_AGENT_DIR` and `TMPDIR`. This keeps the Mac app separate from your CLI settings, keys and sessions. The app uses the default macOS sound input and a bundled English speech model.

## Environment Variables

| Variable | Fallback | Purpose |
|---|---|---|
| `TYPO_AGENT_DIR` | `PI_CODING_AGENT_DIR` | Global agent config directory (default: `~/.typo/agent`) |
| `TYPO_SESSION_DIR` | `PI_CODING_AGENT_SESSION_DIR` | Default directory for session JSONL files |
| `TYPO_OFFLINE` | `PI_OFFLINE` | Set to `1`/`true` to skip startup network checks and tool downloads |
| `PI_PACKAGE_DIR` | — | Override bundled docs/examples discovery path |
| `TYPO_DEV_RELOAD` | — | Set to `1` while developing Typo: a rebuilt executable is switched to by itself, as if `/reload` were typed, once no turn is running and the prompt is empty. A draft is never discarded. Unix and macOS only |
| `TYPO_SELF_BUILD` | — | Internal builds only (`--features self-build`): set to `1` to start with Self-Build Mode enabled (`/self-build on\|off\|status\|repo <path>`). Automatically dispatches background Claude Code investigations in an isolated worktree on turn failures, tool errors, operational warnings, and `/feedback <message>`, streams progress to the Aside panel, opens a PR, builds, and reloads in place at the next idle prompt |
| `TYPO_SELF_BUILD_REPO` | — | Internal builds only (`--features self-build`): path to the local Typo git repository (defaults to `CARGO_MANIFEST_DIR` or walking up from the executable) |
| `TYPO_SELF_BUILD_TIMEOUT_SECS` | — | Internal builds only (`--features self-build`): per-job Claude Code timeout in seconds (default: `900`, clamped to `60..=3600`) |
| `PI_CACHE_RETENTION` | — | Set to `long` for extended prompt cache retention on supported models |
| `NO_COLOR` | — | Honoured by non-interactive output. The interactive screen keeps the chosen theme, as Pi does, because a parent shell often sets `NO_COLOR` for its children; only `TERM=dumb` removes its colour |
| `HTTP_PROXY` / `HTTPS_PROXY` | `httpProxy` in `settings.json` | Outbound HTTP(S) proxy |

## Directory Layout

```text
~/.typo/agent/
├── settings.json          # User preferences (model, thinking, retry, compaction, TUI)
├── models.json            # Custom providers, endpoints, headers, and model overrides
├── auth.json              # Stored API keys and OAuth tokens (mode 0600, lock-protected)
├── secrets.json           # Secrets vault for `typo secret` (mode 0600, lock-protected)
├── mcp.json               # Global MCP stdio & HTTP server definitions
├── keybindings.json       # Custom TUI editor and picker shortcuts
├── models-store.json      # Cached remote model catalogs and prices
├── bin/                   # Managed or user-supplied binaries (e.g., rg, fd) on tool PATH
├── sessions/              # Per-project Pi v3 JSONL session transcripts
├── checkpoints/           # Private /undo copies for folders that are not Git projects
├── renewing/              # Empty marks of the Typos that are renewing a sign-in right now
├── prompts/               # Global slash-command prompt templates
├── skills/                # Global skill directories
├── themes/                # Custom terminal & HTML export themes
└── extensions/            # Global JS/TS extensions (loaded when Node.js is available)
```

Project-local overrides live in `<project>/.pi/` (gated by project trust unless `--approve` is passed or `defaultProjectTrust` is configured).

The trust prompt marks settings that run code, including `packages`, `extensions` and `externalEditor`. A settings file must be a regular file under 64 MiB. Typo renames a legacy `.pi/commands/` to `.pi/prompts/` at startup, unless either path is a symlink.

Typo does not start while a configured npm or git package cannot be installed; the error says to start with `--offline` to skip it or to run `typo remove`. Package commands (`typo list`, `typo remove`) keep working then. A local package whose folder was moved or deleted is named in a warning at start, with the `typo remove` command that drops its entry, and marked `(missing)` by `typo list`. A git package whose first install was interrupted is cloned again. A git source may be pinned with `@` to a branch, a tag or a commit id, short or full. Passwords and tokens in HTTP package URLs are hidden in Typo's messages, though git still receives them, so prefer a credential helper. Package git commands ignore `GIT_DIR` and related variables.

Skill and prompt frontmatter whose YAML aliases expand to more than 100,000 values, or that nests more than 100 levels deep, is rejected.

The trust prompt lists what the folder would load, items that run code first. Coordinator profiles (`.pi/coordinators.json`) are listed as choosing the model, tools and prompt. Project settings that run or load code (`shellPath`, `shellCommandPrefix`, `npmCommand`, `packages`, `extensions`) are named there. Claude Code settings in the folder (`.claude/settings.json`, `.claude/settings.local.json`) are named too: a Claude Code agent that Typo starts follows them only in a trusted folder.

A project `sessionDir` is stricter than in Pi, because the session is chosen before the trust prompt. A distrusted project (`--no-approve` or a saved refusal) chooses nothing. Until trust is decided, only a plain folder inside the project counts; anywhere else needs `--approve`, a saved decision in `trust.json` or `defaultProjectTrust: "always"`.

At startup a legacy `commands/` directory is renamed to `prompts/`. For the project this happens before trust, so it is skipped when `.pi` or `.pi/commands` is a symlink.

## `settings.json`

At start and after `/reload`, Typo names each known key whose value it cannot use and what the key accepts. It ignores keys it does not know.

Common settings:

```json
{
  "defaultProvider": "openrouter",
  "defaultModel": "openai/gpt-4o-mini",
  "defaultThinkingLevel": "medium",
  "defaultTools": ["read", "bash", "edit", "write", "grep", "find", "ls"],
  "tuiMode": "fullscreen",
  "fullscreenExitOutput": "resume-hint",
  "editorPaddingX": 1,
  "outputPad": 1,
  "fullscreenBottomMargin": 1,
  "showResponseStats": true,
  "permissionMode": "unrestricted",
  "sessionSpendLimit": 5,
  "defaultClassifierModel": "typesafe/jev-latest",
  "shellPath": "/bin/zsh",
  "shellCommandPrefix": "",
  "httpProxy": "",
  "retry": {
    "enabled": true,
    "maxRetries": 3,
    "baseDelayMs": 1000,
    "maxAgentDelayMs": 60000
  },
  "maxSubagents": 100,
  "maxSubagentsTotal": 1000,
  "maxRequests": {"openrouter": 20},
  "idleCompaction": true,
  "compaction": {
    "enabled": true,
    "reserveTokens": 16384,
    "keepRecentTokens": 20000
  },
  "contextBudget": {
    "taskRetention": "deterministic",
    "telemetry": false,
    "modelOverrides": {
      "local/qwen3-16k": {
        "reserveTokens": 4096,
        "keepRecentTokens": 8192,
        "bytesPerToolToken": 1.0
      }
    }
  },
  "images": {
    "autoResize": true,
    "blockImages": false
  }
}
```

When a provider answers with `Retry-After`, Typo waits at least that long before trying again, also for the summary of a compaction and over a Codex WebSocket. The working line shows the retry, and Esc ends the wait. If it asks for longer than `retry.maxAgentDelayMs`, Typo does not try again and says how long to wait.

`defaultTools` also supports modifiers relative to defaults, e.g. `["+grep", "+find", "-write"]`. With only modifiers, the terminal keeps its subagent tools unless you remove one of them, for example with `"-subagent"`. A plain list replaces the defaults, subagent tools included. `"-web_search"` and `"-docs_lookup"` switch off [Freepi web search](FREEPI.md#web-search-with-any-model).

Set `shellToolTimeoutSeconds` to a positive number to bound native bash and PowerShell tool calls that omit a timeout. Each tool call can set its own timeout, including a longer one for an install or build. The setting defaults to 600 seconds; the output so far comes back with the timeout message, so the command can be run again with a longer `timeout` of its own, or with `background: true`. Raise it if your builds routinely take longer than ten minutes. It also bounds the `bash` tool of `typo mcp serve`, where `background` is refused, so a client with a long build should pass its own `timeout`. It bounds foreground calls; a `background: true` command is limited only by a `timeout` it passes. These commands run with `GIT_EDITOR=true`, so git never waits for an editor: `git commit` without a message fails, and `git rebase --continue` keeps the prepared one.

Long shell output is cut to its last 2000 lines or 50 KB and saved whole to a log in the temporary directory. If that log cannot be created or written (no space, no temporary directory), the command still runs to the end and the cut output is returned without a log path.

### Journals

Periodic model-generated journals are off by default. Use `/journal on` to enable them, or `/journal off` to stop. They may incur charges. The terminal uses only the current saved session and the active provider for these summaries. If the model's summary fails, the journal is written on your computer and labelled with the model that failed. Stopping `/journal now` with `Esc` saves nothing. The summary takes your `/undo` and `/workflow run` into account. This is separate from the automatic local checkpoint below.

The standalone journal command covers all saved sessions in the requested time window. It runs locally by default. Supplying a personal model with `--model` can send excerpts from those sessions to that provider. If that model cannot be used or its request fails, the command reports the error instead of writing a local summary. A reply that is empty or cut off counts as a failed request.

`httpIdleTimeoutMs` (default 300000, `0` for no limit) is how long a model request may stay silent, over HTTP and over the Codex WebSocket. `retry.provider.timeoutMs`, when set, takes its place.

### Idle compaction

In the terminal, **Idle compaction** is on by default. Switch it off in `/settings` or set `"idleCompaction": false` in the global settings file. This leaves ordinary context-limit compaction alone. Turning off **Auto-compact** disables both.

After a successful turn that reports a cache read or write, Typo uses the selected model's `promptCache.short` or `promptCache.long` lifetime in seconds. It checks once near 90% of that lifetime, at least ten seconds before expiry, after a minute without terminal input, including time spent waiting for a reply. If the model rejects extended retention, Typo uses its short lifetime. With a five-minute lifetime, the check becomes eligible four minutes and thirty seconds after the request started. Typo skips expired or unknown lifetimes, in-memory sessions, Freehand, and sessions configured for idle cache warming.

For FreePi models the lifetime comes from the server. Each reply can carry its own report (`freepi_cache`), because one model can be served from places with different cache lifetimes; Typo uses that report first. If a server that sends these reports leaves it out, or gives no expiry, the lifetime is unknown and Typo skips idle compaction for that turn. Many FreePi models have no known cache lifetime today, including the free default models, so they skip it. An older FreePi server sends none of this, and nothing changes. Cache warming never runs on FreePi models, so with a server that sends reports the idle cache warming setting does not stop idle compaction there. After a retry, the lifetime counts from the attempt that was answered.

Typo keeps the normal recent context budget and only compacts when the older part contains at least 4,096 estimated tokens. It saves a Markdown work log under `handoffs/` in the agent directory and displays its path. The checkpoint includes the relative log filename so later turns can locate it. The log includes excerpts of requests and responses, file paths, tool outcomes and recent work. Shell commands excluded with `!!` do not count toward compaction or appear in the log. Treat it as private session data. It can omit details from long conversations. The original session entries remain in the JSONL file.

The built-in summary is local. It makes no extra model request and does not extend the provider's cache lifetime. A shorter context can reduce the cost of the next cache miss. Actual savings depend on the model and cache behavior.

### Model-Aware Context Budgets (`contextBudget`)

Typo resolves a unified context budget across CLI, RPC, SDK, ACP, MCP, and compaction on every turn (recomputing dynamically on `/model`, `set_model`, or failover):

1. Explicit per-model override (`contextBudget.modelOverrides["provider/model"]`, falling back to legacy `compaction.modelOverrides`)
2. Explicit global override (`contextBudget.*`, falling back to legacy `compaction.*`)
3. Shipped verified model profile (keyed by exact `provider/modelId`, always bounded by the endpoint's declared `contextWindow`)
4. Deterministic scaled fallback: keeps Pi 1.0.0 defaults (`reserveTokens: 16384`, `keepRecentTokens: 20000`) on large (`>= 65,536`) or unknown windows, and scales proportionally on small `16K–32K` endpoints (`reserveTokens = window / 4`, `keepRecentTokens = window / 2`) so local models do not over-compact or fail summarization.

Supported fields under `contextBudget` (and per-model overrides):
- `reserveTokens`, `keepRecentTokens`, `outputHeadroomTokens`: safe integer token budgets
- `toolPreviewFraction`: `(0.0, 1.0]` fraction of remaining input budget allocated to tool previews
- `safetyMarginFraction`: `[0.0, 0.5]` estimator error margin (default `0.0625`)
- `bytesPerToolToken`: `[0.5, 4.0]` byte-per-token ceiling for dense tool output (default `1.0`)
- `taskRetention`: `"off"` | `"deterministic"` (default; prioritizes error/stack-trace outputs when debugging and head samples for log aggregation) | `"classifier"` (optional abstaining System-1 hook seeing metadata only)
- `classifierModel`: optional `provider/id` for `"classifier"` retention
- `telemetry`: `true` emits metadata-only `context_budget` events (profile source, endpoint class, token/byte counts; never raw prompts or tool bodies).

## Spending limit (`sessionSpendLimit`)

There is no limit unless you set one. To set one, open `/settings` and choose **Spending limit per session**, put `"sessionSpendLimit": 5` in `settings.json`, or pass `--spend-limit 5` for one run. Amounts are dollars, such as `5` or `0.50`; `off` or an empty value removes the limit. A project's `.pi/settings.json` can set a lower limit than yours, never a higher one or none.

- **What counts** is everything the session has spent, the same total as the footer and `/panel` Cost: replies, agents, tools and summaries. A resumed session keeps what it spent earlier.
- **When it is checked:** before each model request, before an agent starts and before each model call a `codemode` script makes (`models.classify`, `models.generateImages`), never in the middle of an answer. One request can therefore go past the limit.
- **At the limit** Typo asks. `Continue, and ask again after another $5.00` allows that much more; `Stop here` or `Esc` ends the turn, and the conversation stays usable. The next turn asks again, also one that a schedule or a finished agent starts.
- **`-p` and `--mode json`** print the reason on stderr and exit with code 3, keeping the output already written. **RPC and ACP** end the turn with an error message; no question is asked.
- **Agents** of Typo get the money that is left as their own limit and stop with `stopped at the spending limit`. Agents running side by side share it: once they have spent it together, each stops before its next request. External agents (Claude Code, Codex, ACP) cannot be limited while they run: Typo only refuses to start one once the limit is reached.
- **Summaries Typo starts itself** (automatic and idle compaction) wait while you are over the limit. `/compact` still works.
- **Models the limit cannot apply to:** FreePi models, subscriptions, free models and models whose price Typo does not know. Typo says so once.

## Provider setup and credential storage

`/login llama.cpp` takes the router's address with or without `http://`; if the server does not answer, the address stays in the field to correct. Paste an address into the `/login` search or go straight to `/provider custom`. Typo recognizes Fireworks, Boundless, Anthropic, Google, OpenAI, OpenRouter, LM Studio and Ollama. You can also paste a base URL or a full API route such as `localhost:11434/v1/chat/completions`. Typo fills in the scheme, removes the request suffix and shows the resulting destination before asking for a key. If the model list is not at the pasted address, Typo also tries `/v1` and the Anthropic format there. A path containing `/anthropic` selects Anthropic Messages. Local and private-network servers are tried without a key first. If the name is taken, Typo saves the new provider under a free one, such as `deepseek-anthropic`. Use a URL without a username, password, query string or fragment. Text shaped like a key, including keys with dots or slashes, is masked and refused instead of being read as a host name. Press **Tab** while adding a provider to edit its name, URL or protocol. The protocols are OpenAI Chat Completions, OpenAI Responses, Anthropic Messages and Google Gemini.

**Ollama context size.** Ollama cuts off the start of a request that does not fit the context it loaded, so the model can miss its instructions without any error. In the interactive mode, after a request to a server on your computer or network, Typo asks it (`/api/ps`) what it loaded, shows that size in the footer and compacts to it. A `contextWindow` you set for the model in `models.json` wins. Under 16,000 tokens Typo warns and leaves compaction alone: quit Ollama and start it with `OLLAMA_CONTEXT_LENGTH=64000 ollama serve`, or raise **Context length** in the Ollama app's settings.

The masked key field accepts the raw key, a Bearer token, an `Authorization: Bearer …` or `x-api-key: …` header, or a quoted assignment such as `export SERVICE_API_KEY="…"`. Typo extracts the value without executing the pasted text. It drops zero-width characters and refuses other non-ASCII ones, such as the `…` of a shortened copy. At the original address, leave the field blank to reuse a saved key, a configured `apiKey` or a provider environment variable. Model discovery resolves environment references without saving a copy of the key or running credential commands. A blank key also works for servers without authentication. A provider ID takes priority over a matching display name. Manage FreePi accounts through `/login free-pi`.

- **Manage** your providers with `/provider`. It lists the ones you connected, added or set through an environment variable, grouped as Subscriptions (as the footer counts them, and Claude Code when it is installed), Pay as you go, On your computer or network (local and private addresses) and Free, laid out and moved like `/panel`. A subscription's row shows the account's email and its tightest limit as what is left (`76% left`, `used up until January 11`); the right side shows every limit and the provider's status. For OpenRouter and DeepSeek the row shows the account's balance, and the right side shows it with, for OpenRouter, the key's own limit and how to set up auto top-up (**T** opens OpenRouter's credits page). Typo reads a balance with the provider's main key, also one from your environment, only from the provider's own `https` address, and only when the key goes there anyway: not when an extension registers the provider, `models.json` gives it or its models another address or custom headers, or `models.json` cannot be read. It reads only while `/provider` is open, at most once a minute, and not offline (`--offline`, `TYPO_OFFLINE` or `PI_OFFLINE`). Keys and addresses are looked up in the background, so the page opens at once with `reading…`; they are looked up again after a minute or when `auth.json` or `models.json` changes; after a change nothing is read until the new lookup is done, and the figures of a removed key are forgotten. A `!command` key still running when you leave Typo is stopped with it. A balance that cannot be read says "not available". Other providers say "connected". A short sentence beside the title (under it, wrapped, when it does not fit there) says whether anything is low: a limit under 25% left, also an OpenRouter key's own limit, or a balance under 5 in its currency. It waits until the reads that were running have ended, or 3 seconds at most, so it never says all is well just before a figure that says otherwise. The right side always says something: when nothing is known yet, what Enter opens. Press **Enter** to open a provider, **A** on Codex or Claude to add another account, **C** (or **+ Connect another**) to connect a provider, add a model, set up an external coding agent or add a provider by address, and **/** to search. The search forgives punctuation and a wrong letter (`deep-seek` finds DeepSeek). Text that matches nothing, such as an address, leads to adding a provider by address. A pasted key is never searched or shown: choose its provider, then paste it there. **Remove the key** forgets only the key and keeps the address and models; a server on this computer then works without one. **Remove the provider** (**Remove** when only a key is saved, or `/provider remove [id]`) deletes the saved key or sign-in from `auth.json` and the entry from `models.json`, and forgets it as the default provider in `settings.json`. For Codex with several accounts it signs out all of them, and the question says how many; to remove one, use its row.
- **Load models** with `/provider models [id]`. Pick a model to switch and make it the default, or save the list without switching. Typo preserves manual entries and refreshes the discovered ones. Selecting a new default also adds it to an existing restricted model list. In `/model`, search matches IDs and names in the selected provider tab. Left and right arrows change tabs.
- **Use several keys for one provider** to run more agents at once: in `/provider`, choose the provider, then **Add another key**. Extra keys share the work between them, and help when each key has its own request limit (several keys of one account often share one limit). **See or remove extra keys** lists them by their last four characters. Replacing the main key keeps them; **Remove** and `/logout` delete all of them; adding a key that is already saved changes nothing. FreePi, TIMP, llama.cpp, account sign-ins and `/connect` keys have one credential only. In `auth.json` they are an array beside the main key, `"moreKeys": ["…", "$SECOND_KEY"]`, each resolved like `key` with the same `env`; older Typo and Pi ignore it.
- **Repair a key** with `/provider key [id]`. Typo checks keys by requesting the model list and by sending an empty request to the chat address, which a provider refuses without generating or charging anything. NVIDIA, Amazon Bedrock, Google Vertex AI and Cloudflare cannot confirm a key this way. A 401 or 403 leaves the old key in place and opens the field again. **Esc** cancels. If the list is unavailable for another reason, retry or enter an ID manually. During setup you can also save without checking models. A provider with its own `baseUrl` has its key sent only to that address, never to the built-in one. Offline mode skips discovery.
- **Sign in** with `/login codex` or `/login chatgpt`. The browser link stays selectable and **Tab** requests a clipboard copy. After the browser step, return to Typo to check whether sign-in completed. If the browser says Typo is still waiting, open the latest sign-in link from the terminal. If automatic return fails, paste the current callback URL and press **Enter**. Codex also accepts a code. ChatGPT needs the full URL. Duplicate codes or states and redirects that include a provider error leave the prompt open. Typo ignores the code in a failed redirect. Fireworks and Boundless use API keys through `/login fireworks` and `/login boundless`. Anthropic also takes an API key, through `/login anthropic`. Typo does not sign in to a Claude subscription or send a subscription token (`sk-ant-oat…`); use Claude Code as a subagent for that. A Claude sign-in saved earlier stays in `auth.json` until `/logout`, and is not used.

#### Claude Code as a model

With Claude Code installed, `/model` lists its models under **Claude Code**, priced by who pays: `your subscription`, `your API key` or `your cloud account`, and `your Claude sign-in` until Claude Code has said which. Choose one there or with `--model claude-code/opus`. Typo starts `claude` only when it is installed and you have chosen a Claude Code model and sent a message, or to read its limits for `/provider` (below); it never picks Claude Code by itself. The list shows Opus, Sonnet and Haiku until Claude Code has run once, then every model it has reported (kept in `claude-code.json` in the agent folder; delete the file to start over). A short name such as `--model opus`, or a pattern such as `*`, does not select it; name the provider. Cycling through models passes it by, a project's settings cannot make it the default, and a model can start agents on it only while you use it yourself.

- **What Claude works with:** Typo's prompt, tools, permission rules, hooks, skills, MCP servers and agents, as with a Claude model over the API. Claude Code's own tools, settings, CLAUDE.md loading and MCP servers are off. Tool calls run in Typo, so every mode and every `deny` rule applies, and `/undo` covers the changes.
- **Sign-in:** Claude Code signs itself in and decides what pays: a Claude subscription, an API key, or Bedrock, Vertex or Foundry. Typo never reads or stores the sign-in, and passes on `ANTHROPIC_API_KEY` and the other variables Claude Code reads. The footer shows what Claude Code reported: `Claude subscription`, `Claude API key` or `Claude cloud account`. When the terminal has `ANTHROPIC_API_KEY` or `ANTHROPIC_AUTH_TOKEN`, Typo asks once what should pay, before your first message, and saves the answer as `claudeCodeUseApiKey` in `settings.json`. Until you answer, nothing else, such as `/compact` or a workflow, runs on Claude Code. Remove that line to be asked again; a changed answer counts from the next message. A cloud account comes before both, so Typo does not ask then. Claude Code's own settings files are not read, so set a key or a cloud account in the terminal. Without an answer, as in `typo -p` and RPC, the key pays, as it does with `claude -p`.

- **Thinking:** Typo's level is passed on as Claude Code's effort. Press `Shift+Tab` in `/model` to set it while you choose the model, or in the chat later. `/model` offers the levels Claude Code reports for each model, and low to max until it has run once. A change while a tool runs starts with your next message.
- **Long conversations:** Claude Code keeps the conversation within its limits by itself. `/compact` works too: Claude writes the summary, and a new Claude conversation starts from it.
- **Switching and reopening:** the session file holds the same messages as with any other model, plus the id of Claude's conversation. A reopened session goes on in that conversation. After a jump in `/tree`, `/compact`, a fork or a turn with another model, Claude is given what it does not have as text.
- **Limits in `/provider`:** Claude is listed there when Claude Code is installed or in use, under Subscriptions, or under Pay as you go once Claude Code said a key or a cloud account pays. Its limits are known while a conversation runs. While `/provider` is open, Typo also reads them on its own, but only when Claude Code is the provider in use or has run in Typo before (`claude-code.json` exists): it starts `claude` the same way as for a message, asks only for its limits, sends no message (so it costs nothing and uses none of your limits), keeps no Claude Code conversation, and stops it after 10 seconds or when the page closes. Not offline, at most once a minute, not when a conversation has just reported them, not when a key or a cloud account pays, and not while a key in the terminal waits for your answer on what pays. The row says `reading…` meanwhile. When Claude Code answers without its limits, the page says so and Typo asks again about 10 seconds later, at most twice, then once a minute as usual. Enter on it offers to choose a model; Typo stores no key or address for it. With a key in the terminal, Enter also offers **Choose what pays for Claude Code** (first, while unanswered; the page says `Press Enter to choose.`) or **Change what pays** once answered: the same question Typo asks before the first Claude message. A new answer forgets the other payer's limits and reads them again at once.
- **Cost:** when an API key or a cloud account pays, Typo counts the dollars Claude Code reports after every step, and `sessionSpendLimit` covers them. A subscription costs nothing per reply, so there Typo counts nothing. Tokens are not shown for Claude Code.
- **Subscription usage:** the footer shows how much of the 5-hour and weekly limits is left and when they reset, such as `5h 88% left, resets in 3h · week 60% left, resets in 6d`. A positive balance below 1% reads `under 1% left` in the footer, on the usage and provider pages and when Typo offers another account. `/provider` and **8 Usage** in `/panel` (or `/usage`) show each limit as a thin line of what is left, when it is back to full, and, once a tenth of the window has passed, when it runs out at the pace so far. When several limits are used up, the account row shows the latest known reset among them. The line is grey, yellow under 25% left and red under 10%. Limits your plan does not have are left out. A Codex sign-in is shown the same way, with the number of early resets you have; Typo asks ChatGPT for it after a Codex reply and when you open the section, at most once a minute, and not in offline mode. At a usage limit Typo says which limit it is and when it resets.
- **Program:** `command` and `args` of the `claude` entry in your `harnesses.json` are used here too. Turning that entry off hides the models.

The default agent directory is `~/.typo/agent`. Credentials go in `auth.json`. Endpoints and model definitions go in `models.json`. Typo marks providers created here with `typoSetup` and managed model definitions with `typoDiscovered`. Remove the latter marker to keep an edited row across discovery. For bundled providers, `typoModelIds` and `typoModelsAt` record which models the endpoint exposed and when. A newer account refresh takes precedence.

**Images on a custom endpoint.** A model takes images only if its entry in `models.json` lists them: `"input": ["text", "image"]`. Without it Typo reads an image file but leaves the picture out of the request, and says so in the tool result. Discovery never writes it: a discovered row carries the id, name, context window, output limit and cost, so every endpoint whose models take images needs the field added by hand. Add it only for a model you know accepts images: a model that does not will reject the request.

A server you add in OpenAI Chat Completions format gets `"compat": {"requiresStringContent": true}`: a message that is only text is sent as a string, which every such server accepts. Messages with images are still sent as a list of parts. Providers you write into `models.json` by hand send a list, as Pi does; add the setting if a server rejects it.

If you remove the provider your default model is on, `settings.json` records `removedDefaultProvider` and Typo starts with no model until you choose one with `/model`. It never picks another provider by itself.

#### Several accounts

A Claude or Codex subscription can hold several accounts, for example a personal and a work one. For a ChatGPT plan, use **Sign in to OpenAI Codex** (`/login openai-codex`); **Sign in to ChatGPT** holds one account. Typo never switches between them by itself, also not at a limit: you choose, and the choice is saved for every session.

An open `/provider` page checks for changes to the saved account files once a second. If you rename an account to a name already in use, Typo adds a number such as `work 2`. A numbered name is shortened as needed to keep the number within 32 characters.

Claude: each account is a Claude Code config folder, given to the unmodified `claude` as `CLAUDE_CONFIG_DIR`, as Anthropic documents for staying signed in to several accounts. The first account is the one `claude` uses without Typo choosing (no `CLAUDE_CONFIG_DIR`, or the one already in your terminal). The accounts and the one in use are saved globally in `accounts.json` in the agent folder (0600), under `claude-code`: `{"active": "a3f09c2b81d4e", "accounts": [{"id": "a3f09c2b81d4e", "name": "work", "dir": "/home/you/.claude-work"}]}`. An id is random and never changes or comes back; `first` is the folder from your terminal. Every change is made under a lock on what the file holds at that moment, so two Typo windows do not undo each other, and fields Typo does not know are kept. A damaged `accounts.json` is shown as an error on `/provider` and nothing is changed until you fix or remove it. Accounts Typo adds get a new folder `claude-accounts/<id>` (0700) in the agent folder, never one that exists already. An account other than the first is signed in by its folder alone: for its requests, limits, sign-in, sign-out and status checks Typo leaves out every variable that Claude Code would prefer over that folder (`CLAUDE_CODE_OAUTH_TOKEN`, `CLAUDE_CODE_OAUTH_REFRESH_TOKEN` and its scopes, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY`, `ANTHROPIC_PROFILE`, the federation pair, `ANTHROPIC_BASE_URL`, and the switches to a cloud provider such as `CLAUDE_CODE_USE_BEDROCK`, `_VERTEX`, `_FOUNDRY`, `_MANTLE`, `_ANTHROPIC_AWS` and `_ANTHROPIC_GOOGLE_CLOUD`, which would bill the cloud under that account's name), by name without reading them; the first account keeps your terminal's, with your answer on what pays. Only the first account asks what pays and offers **Choose what pays**; an added folder never offers the terminal's key. Who pays is kept per account, and each Claude process counts cost by what it said itself, so usage reads, cost and the spending limit follow the account of the request. Typo never reads, copies or passes on anything inside these folders, never switches accounts by itself, and a name is shown only, never used as a path. Everything one message of yours sets off stays on the accounts in use when you sent it: tool calls and their results, retries, compaction, continuations, the coordinator's answers to agents (on the accounts that agent began with; when that account is gone, you are asked instead), and every subagent with its own subagents, also one that runs inside Typo, and an external Claude Code agent, which runs on that account's folder alone (one whose account is gone does not start, with the same sentence). A switch elsewhere, in `/provider` or another Typo window, counts from your next message, and the conversation is handed over then; only **Switch and resend** changes the account at once. When the account a request uses is removed meanwhile, the request stops and says which one and what to do; Typo never carries on with another account. On `/provider`, with two or more accounts each has its own row (`Claude · work`) with its own limits, read at most two at a time and each at most once a minute while the page is open; the ✓ marks the one in use, an account that is not signed in says so (Typo asks `claude auth status`), and one for which Claude Code gives no limits says "no limits given" once Typo has asked again. Enter on an account opens **Sign in** (when it is not signed in), **Use this account**, **Choose a model**, **Rename**, **Add another account** and **Remove from Typo**, then what pays. **Add another account** lists Claude Code folders in your home directory: `~/.claude-*`, and one level down in `~/.claude-*/accounts/*` and `~/.claude-accounts/*` (judged by their file names only), shown by their email when Claude Code reports it: the list opens at once with short paths, emails take their place as Claude Code answers (three folders at a time, each at most 20 seconds), typing filters it as in every menu, and Esc closes it at once, as in every menu, ending what still runs. An account that is already here, the same whole email and organisation in another folder, is not added twice ("Already here as Claude · work."); after a new sign-in that check runs while the menu answers keys, ends at the first match, and Esc ends it and keeps the new account. The list also has **Sign in to a new one**, which lends the terminal to `claude auth login` in a new folder; if that sign-in does not finish, nothing is kept. Ctrl+C there ends the sign-in, not Typo, and a sign-in that failed or was cancelled says so in a warning, never as done. **Remove from Typo** forgets the account and says where its folder is; no folder is deleted. When the account in use is nearly used up and another has clearly more left, the sentence at the top says so. With several accounts the footer names the one in use. When the account in use reaches its limit and another one is not known to be signed out, the message names it with what it has left and offers **Switch and resend** (**Stay on this account** comes first, so Enter alone never switches); when the others are used up too it says when the first is back. `typo -p`, `--mode json` and RPC open no dialog: the error they report ends with the other account and "Choose it on /provider to use it.", in the assistant message itself (its `message_end` event and the saved message), so RPC clients read it too. Each Claude conversation stays with the account and folder it began in: switching back continues that account's own conversation, and what was said since through another account or model is handed over to it. The whole earlier text is handed over only when the account has no conversation yet, Claude Code no longer has it, or it no longer fits (after a rewind, a compaction or an edit of earlier text). A subagent keeps the account it began with, also when it is continued later.

Codex: **Add another account** in Codex's menu on `/provider` runs Typo's Codex sign-in and keeps the result only when it succeeded. A ChatGPT sign-in is told apart by its workspace and user, both read from the sign-in's token: signing in again to one that is saved updates it instead of adding it twice, and two people in one workspace are two accounts. When that cannot be read, both are kept. Everything lives in `auth.json` (always 0600, a deliberate difference from Pi, which keeps the file's mode) and changes in one write under its lock. With one Codex account the file is exactly as Pi and older Typo write it: the sign-in under `openai-codex` and nothing else. Only a second account adds `moreAccounts.openai-codex`: `{"inUse": {"id", "name", "identity"}, "parked": {"<id>": {"name", "identity", "record"}}}`; it goes again when one account is left that you did not name. An id is derived from the workspace and user (a short SHA-256), so every Typo window finds the same one without writing, and the same person signed in again is the same account; without a user in the token, a recorded account is recognised by the refresh token Typo last saved for it, and two such sign-ins are never taken for one. An account you do not name is called by the email its sign-in names, else by its plan, else `account 2` and so on. When an older Typo or another tool changed or removed the sign-in in use, Typo notices on the next read: a sign-in it knows becomes that account again, an unknown one becomes a new account, and with none every saved account stays on `/provider`; nothing is dropped. A damaged `auth.json` is an error and nothing is changed. A refresh writes back only to the sign-in it came from, also after a switch, and once it is sent it finishes (at most 15 seconds) and its new token is saved even when you stop the reply meanwhile; a stop before it is sent, or before any further attempt, sends nothing more. As with Claude, a message's requests and its agents keep the account in use when it was sent. Each account has its own row, menu, limits and footer name as with Claude (figures are kept by account id and never shown for another account; **8 Usage** in `/panel` names each one, such as `Codex · work`; a limit whose reset time has passed counts as available everywhere, also in the offer at a limit), and the right side shows the email and plan its sign-in names. **Remove from Typo** asks first and removes only that sign-in; removing the one in use puts a saved account that has a sign-in in its place, or leaves none in use; the others keep their rows and **Use this account**, also one alone. `/logout` names the account in use and signs out only that one, also when you answer later; the others stay on `/provider`. `/login codex` with the ChatGPT account in use updates it; with one of the others it updates that one and uses it; with a new one it adds it as another account and uses it, keeping the previous one. A switch keeps every account's limits; only an account whose sign-in changed or was removed has them read again.

## Custom Providers (`models.json`)

`models.json` supports `//` line comments and trailing commas. Typo writes plain JSON, so before `/provider` or `/model` rewrites a file that holds comments, or before Typo rewrites a `models.json` or `settings.json` that is not UTF-8, the old file is copied beside it as `models.json.bak` (or `.bak.2`, and so on; an earlier copy is never replaced), with the same permissions. For `models.json` a message says where. A `models.json` that cannot be used is named at start (on stderr in print, JSON and RPC modes). Values prefixed with `$` read environment variables, and values prefixed with `!` execute a shell command. Without the `$` a name is sent as it is written; `typo auth check --provider <id>` and a refused key both point that out. `typo guide models` has a short version of this section.

```json
{
  "providers": {
    "local-vllm": {
      "baseUrl": "http://127.0.0.1:8000/v1",
      "api": "openai-completions",
      "apiKey": "$LOCAL_LLM_KEY",
      "headers": {
        "X-App": "typo"
      },
      "models": [
        {
          "id": "qwen3-coder",
          "reasoning": true,
          "contextWindow": 131072,
          "maxTokens": 16384,
          "cost": { "input": 0.22, "output": 0.66, "cacheRead": 0.007, "cacheWrite": 0 }
        }
      ]
    }
  }
}
```

Use `https` for an address on the internet: with `http`, the key and your messages can be read on the way. `/provider` warns about it, and Amazon Bedrock refuses it. `http` is fine for this computer, your local network and private networks such as Tailscale.

`baseUrl` may end in `/v1`, or in the full route, for any `api`. Typo does not repeat that part when it builds the request address.

`cost` is in US dollars per million tokens and drives the footer's running total. Without it, a model added to a provider that charges shows `cost unknown`.

Supported `api` values: `openai-completions`, `openai-responses`, `openai-codex-responses`, `anthropic-messages`, `google-generative-ai`, `google-vertex`, `bedrock-converse-stream`, `azure-openai-responses`, `mistral-conversations`, and `pi-messages`.

Header precedence (lowest to highest, case-insensitive):
1. Provider `headers`
2. `modelOverrides[id].headers`
3. Matching `models[]` entry `headers`

`!command` and `$VARIABLE` are resolved only in headers you write yourself
(`models.json` and extensions). Headers that arrive with a fetched model catalog
(pi.dev, a Radius gateway) are sent exactly as received.

## MCP Servers (`mcp.json`)

Manage stdio or Streamable HTTP MCP servers via CLI or by editing `mcp.json`:

```sh
# Add a stdio MCP server
typo mcp add echo --exposure direct -- python3 examples/mcp_echo_server.py

# Add a Streamable HTTP MCP server (--url may be left out before an http or https address)
typo mcp add docs --url https://mcp.example.com/mcp --header "Authorization: Bearer \${DOCS_TOKEN}"

# Inspect server health, tools, and resources
typo mcp list --json

# OAuth sign-in / sign-out for protected HTTP MCP servers
typo mcp login docs
typo mcp logout docs
```

Inside Typo, `/mcp add <name> <command or URL>` adds a server to the global `mcp.json` and connects it, and `/mcp remove <name>` removes it after asking. A server whose program is missing shows `could not start: "<program>" not found`. A command typed without a name, such as `/mcp add npx -y pkg`, adds nothing and asks for the name. Bare `/mcp` lists the servers; **Enter** on one shows its whole error and offers Reconnect, Exposure, Disable and Remove, and **Esc** goes back one screen. A server that cannot start says why as soon as it is added, and each change is confirmed. An `mcp.json` that cannot be used is named at start, as a `config error:` line (on stderr in print, JSON and RPC modes).

Inside Typo, `/panel mcp` lists every server with its state, tools and errors, and can sign in, reconnect or turn a server on and off (`/mcp enable docs`, `/mcp disable docs`).

Signing in from inside Typo (`/mcp login docs`) opens the browser and shows the sign-in link in a box. **Tab** copies the whole link. If the browser cannot reach this machine, paste the address it was redirected to and press **Enter**. If that is not the address of this sign-in, the box says so and keeps the text to correct. **Esc** cancels. A sign-in that runs out of time says so and names the command to try again.

Exposure modes:
- `direct` — declared in the model tool list at startup
- `deferred` — discovered dynamically via `tool_search`
- `codemode` — exposed inside Code Mode scripts (default)
- `hidden` — disabled from model exposure

When a stdio server is closed, its whole process group gets SIGTERM and, shortly after, SIGKILL, so helper programs do not outlive it.

A stdio message over 16 MB, or one cut short, ends the connection; the error names the server and the next call restarts it.

An HTTP server's event stream that ends within a second is reopened after at least half a second, whatever `retry` the server sends.

A tool result passes PNG, JPEG, GIF and WebP images to the model. An SVG image is read as text; any other image, or one without valid base64 data, becomes a note that names the server.

Code Mode needs Node.js (`node` on `PATH`). Without it, use `direct` or `deferred`; `typo mcp list` says so beside each codemode server. Server names that differ only by `-` and `_` would give tools the same names, so `typo mcp add` refuses the second. A tool name a server lists twice is used once, and when two servers would still give a tool the same name the first keeps it; both are warned about.

A script should `await` every tool call. Calls still running when it returns are cancelled, and its output then names them, as it names any `edit` or `write` that failed.

### Saved Code Mode tools

A Code Mode script can save a function for later with `await saveTool({name, description, inputs, run, example, scope})`. Typo runs the function on `example` first and saves it only if that and the rest of the script succeed. Later scripts find it with `searchTools()` and call it as `tools.<name>(args)`. Saved tools can call each other. Up to 200 tools are kept; saving a new one past that is refused. A script may output 33,554,432 characters of text and images at most.

| Scope | Folder | When it is saved |
|---|---|---|
| `project` (default) | `<project>/.pi/codemode/` | Without asking, unless your permissions or hooks ask about writes. Saving and loading need a trusted project |
| `global` | `~/.typo/agent/codemode/` | After you approve it. If you decline, it is not saved. With no one to ask, as in `-p`, it is saved in the project |

Each tool is one `.js` file: a `// @tool` line with the description and input schema, then the function. Commit the project folder to share its tools. A project tool hides a global one with the same name, and the built-in, MCP and extension tools in a session always keep their names. A project that contains saved tools or workflows asks for trust when you open it, so a cloned repository cannot add any silently. Replacing a tool keeps the version before it as `<name>.previous`.

A saved tool runs inside the calling script, so every tool it uses follows your permissions as usual. Sessions without the `write` tool and shared sessions cannot save.

`/codemode` lists saved tools. `/codemode show <name>` prints one, `/codemode global <name>` moves a project tool to every project, and `/codemode delete <name>` removes it.

Code Mode turns on by itself when an MCP server uses it or a saved tool exists. To have it always on, add it to your settings:

```json
{ "defaultTools": ["+codemode"] }
```

## Color-blind friendly colors (`colorBlindFriendly`)

`"colorBlindFriendly": true` (or press `c` in the first-run color picker, or use the toggle in `/settings`) shows success, added lines, code and numbers in the palette's blue instead of green, and the panel behind a successful tool in the neutral color. Red still means errors and amber warnings, so no meaning rests on telling red from green.

## Terminal media (`terminal.*`, `images.*`)

The interactive transcript uses [terminal image settings](terminal-image.md#settings-and-precedence) for media cards. `terminal.showImages` controls pixel previews and `terminal.imageWidthCells` sets the preferred width. Both are available in `/settings`. `terminal.images` selects `"kitty"`, `"iterm2"` or `false` to disable native image protocols. `terminal.trueColor` controls the colored half-block fallback, and whether themes use 24-bit colour. Typo uses it when the terminal says it can (`COLORTERM=truecolor` or `24bit`, or a terminal it knows) and the 256-colour palette otherwise, keeping text contrast; set `terminal.trueColor` to `true` or `false` to decide yourself. Use [the preview guide](GETTING_STARTED.md#in-terminal-media-preview) to try a file.

| File type | Local decoder and limits |
| --- | --- |
| PNG, JPEG, GIF, WebP, BMP | In-process, up to 10 MiB and 4096 pixels per side. |
| OBJ, ASCII or binary STL | In-process, up to 25 MiB and 250,000 triangles. |
| MP4, MOV, M4V, WebM, MKV, AVI | Up to 500 MiB. `ffprobe` reads metadata and `ffmpeg` extracts the storyboard. Without these tools you get the format and file size. |
| WAV, MP3, M4A, AAC, Ogg, FLAC, Opus | Up to 50 MiB. Typo reads PCM and float WAV directly. Other waveforms use `ffmpeg`. Playback uses `afplay` on macOS, `ffplay` on Linux and the system WAV player on Windows. |

`SSH_TTY`, `SSH_CONNECTION` or `SSH_CLIENT` disables open, play and desktop capture on the remote machine. Typo strips inherited credentials from the environment of external media helpers.

The upload settings are separate. `images.autoResize` defaults to `true` and resizes image attachments for model input. `images.blockImages` defaults to `false` and controls image blocks sent to the model. A local preview needs no upload. An image of more than 128 megapixels, or a damaged one, is left out with a message saying why, whether or not resizing is on.

For a Chrome installation outside the usual browser folders, set `TYPO_CHROME_PATH` to its absolute executable path. URL capture uses a temporary profile. The desktop viewport is 1440 × 900 and mobile is 390 × 844.

`freepiSecretShield` and `spendBonusCredits` default to `false`. The first eligible local FreePi session offers Secret Shield. The footer shows its status when enabled. Secret Shield also masks recognized secrets in arguments sent to hosted tools. It stops a request if any text field exceeds 2 MiB or the scanner cannot finish checking it. Split large text into smaller inputs. This text limit excludes image data. In Ask mode, Typo checks the expanded text and any queued follow-up before sending. Set them with `/secret-shield on|off` and `/spend-bonus-credits ask|auto` in FreePi mode. See [FreePi account and session controls](FREEPI.md#account-and-session-controls).

## Status line (`statusLine`)

`{ "statusLine": { "type": "command", "command": "~/bin/statusline.sh", "refreshInterval": 30 } }` shows up to three lines from a command under the built-in footer. The command receives a JSON object (session, model, directory, git branch, token totals, cost, context use) on standard input, runs in the background whenever that changes, and keeps its previous output if it fails or exceeds 3 seconds; only color escape sequences are kept. The shape follows Claude Code's. See `typo guide statusline`.

## Scheduled jobs and triggers (`typo cron`, `typo trigger`)

`typo cron` keeps durable jobs in `automation/jobs.json` (mode 0600) and runs them as headless `typo -p` processes even when no Typo is open: `typo cron install` registers a launchd agent (macOS) or a crontab line (Linux) that runs `typo cron tick` every minute. Each run's output is kept in `automation/runs/<job>/` — the `automation` tree is owner-only (0700 directories, 0600 files) because logs hold prompts and model output — a job never overlaps itself, a run is stopped after its `--timeout` (SIGTERM first, so Typo reaps its tools), and cron expressions are local time. Background commands a run started stop when it ends. A job cannot be named `all`, which `typo cron rm` uses for every job, and `typo cron next` shows at most 1000 runs. A job that has used all its `--max-runs` cannot be resumed. The `scheduled_job` tool exposes the same operations to the agent, with the job's permission mode capped at the session's. `--permission-mode` (a general flag) sets the mode for one run.

`typo trigger serve` listens on loopback (default `127.0.0.1:7717`) and starts a run for `POST /trigger/<name>`. Triggers live in `triggers.json`; each needs a bearer token (`tokenSecret`) or an HMAC-SHA256 signature secret (`hmacSecret`) from the vault, and a trigger with neither is refused at startup. Re-adding an existing name updates the trigger and keeps its credentials — pass `--token-secret` or `--hmac-secret` to change them; the secret they name must already exist (`typo secret set NAME`). A generated token never replaces an existing one: when two names would share a vault name (`a-b` and `a_b`), the later one gets a numbered name. `typo trigger rm` deletes the trigger and the token `add` generated for it, never a secret you named. The prompt template fills in `{{body}}`, `{{body.a.b}}`, `{{header.x}}` and `{{query.x}}`. Runs default to the read-only permission mode because the payload is untrusted. `typo trigger install` keeps the listener running (launchd on macOS, a systemd user unit on Linux). See `typo guide schedule`.

Scheduled runs set `TYPO_AUTOMATION=1` and `TYPO_AUTO_UPDATE=off`, and do not inherit your shell environment: keep API keys in `/login` or the vault.

## Hooks (`hooks`)

Shell commands that run at fixed points of a session, in Claude Code's format. Add a `hooks` object to `settings.json` (a trusted project's `.pi/settings.json` adds to the global list). Events: `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Stop`, `Notification`. Each command receives one JSON object on standard input and answers with its exit code (0 continue, 2 block with standard error as the reason) and optionally a JSON object on standard output (`decision`, `hookSpecificOutput.permissionDecision` / `updatedInput` / `additionalContext`, `systemMessage`). `matcher` is a case-insensitive regular expression over the whole tool name. A setting in the wrong shape (an event that is not an array of groups, a group without a `hooks` array, a `matcher` that is not a string, a `timeout` that is not a positive number) is reported as a warning. Hook warnings are shown at start, after `/reload` and in `/hooks`. What a hook reports while it runs (a failed exit, `systemMessage`, a tool call it changed) is shown in the chat, or in the terminal after Typo closes for `SessionEnd`. Commands for an event run in parallel, time out after 60 seconds by default, are killed when you stop the turn with Esc or Ctrl+C (`SessionEnd` hooks still run), and cannot override the hard safety floor or a `deny` rule. Their output passes through private (0600), randomly named temporary files that are removed at once. See `typo guide hooks` for the full reference and `/hooks` to list what is loaded. Direct tool calls made to `typo mcp serve` are checked by the permission rules but do not run these hooks. These are separate from JavaScript extension events (`pi.on("tool_call", ...)`), which keep working.

## Auto-update (`autoUpdate`)

An interactive Typo checks GitHub for a newer release at most every 12 hours, on a background thread a few seconds after start (never in `-p`, `--mode json` or `--mode rpc`, and never with `--offline`). What happens next depends on how Typo was installed:

| Installed with | Result |
|---|---|
| `install.sh` / `install.ps1` (managed `releases/` folder) | the verified release is installed and made current |
| a plain copy of the program (for example in `~/.local/bin`) | the verified release replaces the file, atomically |
| npm (`npm i -g`) on macOS and Linux | npm installs the new version in the background; if it cannot, a notice names `/update` |
| Homebrew, Cargo, or npm on Windows | a notice with the upgrade command (`brew upgrade free-typo-code`, `npm i -g free-typo-code@latest`, `cargo install --locked --force free-typo-code`) |
| a Cargo build output (`target/debug`, `target/release`, or any directory Cargo holds a `.cargo-lock` in) | nothing |

Open sessions keep running the old program until you type `/reload`, which switches to the new one and keeps your session. Downloads are checked against the release's SHA-256 manifest. The archive may take up to 15 minutes, and stops earlier if it stalls. An interrupted update of a plain copy leaves a `.typo-update-*` directory that a later update removes after an hour. Many sessions starting together do not all check: one takes a lock and the rest skip. The last check is kept in `update-state.json`.

Set `"autoUpdate": "off"`, `"notify"` (check and say, never install) or `"install"` (the default) in `settings.json`, or set `TYPO_AUTO_UPDATE` to the same words, which wins. `typo update --self` updates a managed install, a global npm install or a plain copy right now. It skips a development build (any Cargo output directory), and when the update server cannot be reached it says so with curl's error.

## Secrets (`typo secret`) and `typo guide`

Keep tokens and passwords out of chats, shell history and config files:

```sh
typo secret set GITHUB_TOKEN            # paste at a hidden prompt
typo secret set GITHUB_TOKEN --clipboard   # read the clipboard, then clear it
echo "$VALUE" | typo secret set GITHUB_TOKEN --stdin
typo secret list                        # names, lengths and dates; never values
typo secret run GITHUB_TOKEN -- gh api user   # put it in a command's environment
typo secret rm GITHUB_TOKEN
```

At the hidden prompt, Enter or Ctrl+D finishes, Backspace deletes a character, Ctrl+U clears the line and Ctrl+C cancels at once. Values of any length are kept whole. The prompt takes one line: pasting several (a PEM key, say) stores nothing and reads all of them, so none reaches your shell; use `--stdin` or `--clipboard` for those.

Values are stored in `secrets.json` (mode 0600, written atomically under a lock) and are never printed. If `secrets.json` is a symlink (a dotfiles folder, say), the link is kept and its target is written; a link to a missing file is an error. `typo secret get NAME` writes a value to a pipe for `!typo secret get NAME` in config, and refuses a terminal unless `--show` is given. Wherever configuration accepts `${NAME}` or `$NAME` (`mcp.json` headers and environment, `models.json` keys and headers, `auth.json` key templates), the environment is checked first and the vault is the fallback, so a token never needs to be written into the file.

Vault values that show up in the output of a tool, or of a `!command` (or RPC `bash`) run by you, are replaced by `[secret NAME]` before the output is saved and sent to the model; what you see live on screen is unchanged. Values under 8 characters are left alone.

The agent cannot read `auth.json`, `secrets.json` or the TIMP wallet files in any permission mode, `unrestricted` included, and cannot run the commands that print a saved key, token or secret (`typo secret get` and `path`, `typo auth print-api-key`, `typo auth print-bearer-token`, `typo auth check --credentials`; see the credential-file notes under Tool Permissions for what the shell check covers); `typo secret run` is the supported way for it to use a secret. The system prompt tells the agent never to ask for a secret in chat and to send the user to the vault or to write a script that reads the clipboard.

`typo guide [topic]` prints Typo's own documentation from inside the binary (topics: `settings`, `tools`, `mcp`, `skills`, `secrets`, `subagents`, `hooks`, `schedule`, `statusline`, `permissions`, `automation`). The system prompt points the agent at it, so it can answer how to add MCP servers or skills for the version you are running, including installs without a docs folder.

## The built-in `typo` skill, `/plan` and `/dream`

`/plan <what to build>` asks the agent for a short plan first and builds it once you agree. `/plan off` (or `/plan cancel`, `/plan stop`, or a bare `/plan` while planning) leaves plan mode without a model call.

Typo keeps a `typo` skill in the skill list of every session. It teaches the agent to change settings (which key, which file, `/reload` afterwards), to pick the smallest mechanism for a new capability (setting, MCP server, skill, hook, schedule, extension) and to follow the secrets rule. Its guide topics are written beside it as files, so the agent reads text that matches the running version and does not depend on the `typo` found on the PATH.

[FreePi skill guides](FREEPI.md#skill-guides) load on demand from the signed-in service. Use `--exclude-tools find_skill` to keep local discovery but disable hosted lookups. Offline mode also skips guide requests. Inference keys alone do not enable account tools, so Typo keeps the bundled workflow list available in those sessions. The `--no-skills` flag disables both automatic skill discovery and guide lookup. Set `FREEPI_NO_INTRO=1` or `FREEPI_NO_INTRO=true` to hide the one-time suggestion after your first successful FreePi turn.

With a FreePi model, `/dream` reviews completed sessions in this folder in the background and proposes instruction and skill updates. Check progress with `/dream status`, review pending changes with `/dream apply` or drop them with `/dream discard`. Use `/dream --dry-run` for a preview or `/dream --reset` to include previously reviewed sessions. See [reviewing past sessions](FREEPI.md#reviewing-past-sessions) for scope, model use and backups.

With a personal provider, `/dream` reviews how agents have been working. It runs `typo dream`, a digest of your recorded sessions (tools that fail, shell commands and file reads that repeat, the largest tool outputs, how sessions start, where you corrected the agent), then looks at the few most expensive signals in the session files and proposes changes: better prompts or `AGENTS.md` rules, new skills, scripts that return less output, settings. It changes nothing until you say which suggestions to apply. `/dream 7d` limits the period (`24h`, `7d`, `all`; default 14 days).

```sh
typo dream [--since 24h|7d|all] [--dir SESSIONS] [--limit N]
```

Output is shortened and has vault values replaced by their names. `--no-skills` leaves out the `typo` skill and `--no-prompt-templates` leaves out the personal-provider `/dream` template. Both are kept in `<agent folder>/builtin/` and rewritten when Typo is updated, so do not edit them: to change one, create your own skill named `typo` or template named `dream`, which wins.

## Long-term memory with Honcho (`@honcho-ai/pi-honcho`)

Typo does not keep memory between sessions on its own. [Honcho](https://honcho.dev) is a memory service that stores conversations and derives facts about you from them, and its official Pi extension runs on Typo. It needs Node.js 24+, like every JS/TS extension.

```sh
typo install npm:@honcho-ai/pi-honcho
```

What the extension does:

- **At session start** it adds what Honcho knows about you (your "peer card") and a summary of earlier sessions to the system prompt.
- **Before each answer** it asks Honcho about your message and adds the reply under it. This waits at most 30 seconds, then the turn continues without it.
- **After each run** it saves your messages and the agent's replies to Honcho. Tool output is not saved.
- **Tools and commands:** the agent gets `honcho_chat` and `honcho_search`; you get `/honcho` (status), `/honcho login`, `/honcho logout`, `/honcho config`, `/honcho on` and `/honcho off`.

Settings are kept in `~/.honcho/config.json` (edit them with `/honcho config`). Environment variables win over that file: `HONCHO_API_KEY`, `HONCHO_BASE_URL`, `HONCHO_WORKSPACE`, `HONCHO_PEER_NAME`, `HONCHO_AI_PEER`, `HONCHO_SESSION_STRATEGY`, `HONCHO_ENABLED=false` and `HONCHO_CONFIG_PATH`. The extension's own README lists every setting.

**Where your conversations go.** By default the extension sends them to Honcho's hosted service (`https://api.honcho.dev`), which is a paid service run by another company; sign in with `/honcho login` and read its privacy policy first. To keep the text on your own machines, run the open-source Honcho server yourself and point the extension at it:

```sh
export HONCHO_BASE_URL=http://127.0.0.1:8000   # your Honcho server
export HONCHO_API_KEY=local                    # any value when the server runs with AUTH_USE_AUTH=false
```

A self-hosted server needs its own chat model with tool calling and an embedding model; local models served through an OpenAI-compatible API work.

Things to know:

- With the default session mapping (`per-directory`), every Typo session started in the same directory shares one Honcho session. Use `chat-instance` for one Honcho session per Typo session.
- `/honcho` commands show their output in the TUI and in RPC mode. In print mode (`-p`) they print nothing.
- After `/honcho off`, `/honcho on` does not reconnect until Typo is restarted (extension 1.0.1).
- Memory quality depends on the model behind the Honcho server. Check what it has stored with `/honcho` and `honcho_search` before relying on it.

Tested with `@honcho-ai/pi-honcho` 1.0.1 against a self-hosted Honcho server 3.8.0: saving, session-start memory, per-turn recall, both tools and recall in a new session all worked. Honcho's hosted service has not been tested with Typo.

## Context Files, Templates, and Skills

- **Context files:** Loaded automatically from `~/.typo/agent/` and ancestor project directories (`AGENTS.md`, `CLAUDE.md`, etc.). A file may be up to 64 MiB. In a project you have not trusted, a link must lead to a Markdown file or stay in its folder. Disable discovery with `--no-context-files` (`-nc`). This also skips these files for native subagents.
- **System prompt:** The default prompt encourages one-process bulk work, small trials before full-scale changes, and verification of each explicit requirement with the available toolchain. For multiple required execution paths it asks the agent to exercise each on the same small example, using a temporary standalone runtime where practical, and to report any path it could not run. When a shell is available, it also reminds the agent to check and recover partial state after a timeout. After Pi 1.0.0's rules it adds three of typo's own: fix the same bug in related and sibling code, make user-facing messages actionable (what went wrong, what to do next, an example), and claim only what was verified. A `SYSTEM.md` or `--system-prompt` replaces all of these. Override with `--system-prompt` or extend with `--append-system-prompt` (accepts inline text or a file path), or place `SYSTEM.md` / `APPEND_SYSTEM.md` in trusted project resources.
- **Prompt templates:** Markdown files under `prompts/` become `/template-name` slash commands. A template that is empty or has a space in its file name is not loaded, and in the terminal a built-in command wins over a template of the same name; all three are listed at start.
- **Skills:** Skill directories under `skills/` can be invoked with `/skill:name`.
- **Agent modes (`agents/*.md`):** Claude-style agent personas with YAML frontmatter (`name`, `description`, `harness`, `provider`, `model`, `thinking`, `mode: read_only|coding`, `tools`) loaded from `~/.typo/agent/agents/` and trusted `.pi/agents/`. Activate in the main session with `/agent <name>` (alias `/mode`), or delegate via `subagent(agent: "<name>", task: "...")`. In the main session a `tools` list limits every tool call, including calls made in a batch and calls made from Code Mode scripts or extension tools. A file that cannot be loaded is named at start, with the reason.
- **Coordinator profiles (`coordinators.json`):** Multi-model delegation profiles stored in `~/.typo/agent/coordinators.json` (and optional trusted `.pi/coordinators.json` overrides). Configure a top-level Coordinator and specialist sub-agents (starter: `planner`, `implementor`, `reviewer`, plus custom roles) with per-agent provider/model, `whenToUse` triggers, Advanced per-tool allowlists, default-model AI description polishing & conflict auditing (`/coordinator check`), and opt-in nested sub-coordinator delegation. A file that cannot be read is named at start, after `/reload` and on the `/coordinator` screen. Activate via `/coordinator <profile>` or `--coordinator <profile>`, and exit with `/coordinator off`.
- **Aside live narrator (`settings.json`):** Configure `asideEnabled` (boolean), `asideModel` (`"provider/modelId"`, or omit to auto-select a fast/cheap model), and `asideIntervalSecs` (`10`–`120`, default `20`). Streams live progress summaries over changed files, tokens, todos/goals, and tool activity above the prompt, and answers non-interrupting side questions via `? <question>` or `/aside <question>` even mid-turn. `/aside` alone chooses its model. `/aside clear` hides the answer box; `/aside off` also turns the narrator off and drops an answer still on its way. If an auto-selected model is refused, the session model answers instead; a model you chose is never swapped.
- **Session triage (`/feedback`):** Run `/feedback` (or `/feedback triage [focus]`) after a session to have the default model analyze tool errors, loops, and friction points, save a shareable Markdown postmortem under `~/.typo/agent/feedback/`, and let you either copy/share the doc or generate a reusable `SKILL.md` (`~/.typo/agent/skills/` or `.pi/skills/`) to prevent the issue from recurring.

## Extensions

JavaScript and TypeScript files in `~/.typo/agent/extensions/` and in a trusted project's `.pi/extensions/` load at start. `extensions` in either `settings.json` adds more files or folders, `-e PATH` adds one for a run and `-ne` skips all but those. `typo extension new|list|check` creates, lists and tests them, and `/extensions` shows what a session loaded. See [EXTENSIONS.md](EXTENSIONS.md) for load order, trust, the API and troubleshooting.

## Hot-Reload & Self-Extending Harness

Configure hot-reload permissions in `settings.json` (or `/settings`):

```json
{
  "hotReloadPolicy": "ask",
  "allowSelfBinaryExec": false,
  "hotReloadMaxPerWindow": 5
}
```

- `hotReloadPolicy`: `"ask"` (default — prompts interactively), `"auto"` (autonomous for RL / self-improvement loops with a 5-minute circuit breaker), or `"deny"`. Under `ask`, a binary `exec` reload shows the resolved path of the binary, and "Allow for this session" is kept separately for it: allowing resource reloads or saves does not allow running a binary. The prompt behaves like a tool approval: keys typed in its first half second do not approve, and Esc denies. Every approval treats typing as a message, not an answer: when the message box holds text, or a key arrived in the last second, it opens with nothing selected and Enter does nothing until an arrow key or a click picks a choice. Whatever you type while it is open lands in the message box.
- `allowSelfBinaryExec`: when `hotReloadPolicy` is `"auto"`, opt in to allowing `reload_harness(mode: "exec")` to swap the running Typo binary in-place (verified with `--version` before `exec()`).
- Binary hot-restart: Typo shows `↻ New typo binary ready on disk` and `/reload` switches to it, keeping the session and its `/loop` and `cron_*` jobs. A newer build counts when it is a file rebuilt or reinstalled at the running path (`cargo build`, `cargo install`, npm), a newer release made current in a managed install (`install.sh`, `typo update --self`), or, on an explicit `/reload`, a newer `typo` found on `PATH` (Homebrew). Development builds (any Cargo output directory) are never replaced by an installed release, only a copy running from inside a managed install moves to that install's current release, `PATH` entries that are empty or relative are ignored, and an older release never replaces a newer one. Unix and macOS only. `/reload-app` forces the restart even when nothing changed. Running background subagents stay alive in isolated process groups and automatically reconnect to Typo's Tree Bus. An unsent draft and messages still queued return to the prompt after the switch; they are not sent by themselves.

## Official External CLI Harnesses (`harnesses.json`)

Orchestrate official first-party CLIs—**Claude Code (`claude`)**, **OpenAI Codex (`codex`)**, **OpenCode (`opencode`)**, **Gemini CLI (`gemini`)**, and custom ACP/CLI agents—inside Typo without ever scraping OAuth tokens or spoofing vendor headers. External subagents automatically connect to Typo's Tree Bus via `typo mcp bus-bridge`, enabling multi-model adversarial reviews and peer messaging across harnesses. When your session asks for approval, OpenCode, Gemini and other ACP agents may read and edit files, and Typo asks you before they run a command, delete a file or fetch a web page. Limits in your own OpenCode settings still apply, and MCP tools you added to OpenCode follow those settings. The `opencode-run` harness cannot show questions, so its commands are refused in such a session; use `opencode`.

> **Terms of Service note:** Typo intentionally omits Google Antigravity (`agy acp`) because Section 6 of Google Antigravity's Additional Terms of Service prohibits accessing Antigravity via third-party software/harnesses. For automated or commercial multi-agent orchestration on any provider (including Gemini CLI, Claude Code, and Codex), review each vendor's terms and prefer API-key / commercial authentication (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, Vertex/Bedrock, OpenRouter, or OpenCode with your own keys/local models).

```sh
# Check installed official CLIs and authentication status
typo harnesses list
typo harnesses check --json
```

Manage harnesses, launch official CLI login (`claude auth login`, `codex login`, `opencode auth login`, `gemini`), or register custom ACP/CLI harnesses interactively via `/provider harnesses`. Custom harnesses are stored in `~/.typo/agent/harnesses.json` (or trusted `.pi/harnesses.json`). If either file cannot be read or is not a JSON object, Typo names it at start and in `typo harnesses list`/`check`, and every external agent is off, including Claude Code models, until the file is fixed or deleted:

```json
{
  "harnesses": {
    "my-acp-agent": {
      "displayName": "My ACP Agent",
      "protocol": "acp",
      "command": "my-agent",
      "args": ["acp", "--stdio"],
      "enabled": true
    }
  }
}
```

An agent whose program ends before saying its answer is complete (Claude Code's `result` event, Codex's `turn.completed`, an ACP prompt response, or exit status 0 for `opencode run`) is reported as failed, with the exit status, the end of its error output and the text so far.

See [docs/architecture/multi-harness-bus-bridge.md](architecture/multi-harness-bus-bridge.md) for the full architecture and adversarial review examples.

## Live Account Model Refresh (`/model refresh`)

Run `/model refresh` (or `/model refresh chatgpt`, or `typo update --models`) to query official authenticated model endpoints (`chatgpt`, `openai`, `anthropic`, `openrouter`, `google`) using your active credentials via `curl --config -` stdin. Discovered account models are merged with rich catalog metadata in `models-store.json`, surfacing newly launched models and filtering out unentitled tiers.

A model you add yourself and that no catalog lists gets its price from [models.dev](https://models.dev), when its provider is one Typo knows. Typo reads that list at most once a day and only when a price is missing. A `cost` you set in `models.json` always wins.

## First-Class Decision Models (`classify` Tool & `typo classify` CLI)

Configure `"defaultClassifierModel": "typesafe/jev-latest"` (or `"openrouter/typesafe/jev-1.13"`, `"cloudflare-workers-ai/typesafe/jev"`, or a local `llama-cpp` classifier) in `settings.json` to make System-1 decision models first-class across the harness:
- **Native `classify` tool:** Single-item or bounded parallel batch classification (`bool`, `choice`, `score`) without inflating main chat context.
- **`typo classify` CLI:** Pipe JSONL objects or plain lines from any script (`cat logs.txt | typo classify --questions '{"urgent":{"type":"boolean","instructions":"Actionable?"}}' --concurrency 8`) to run high-throughput System-1 classification from bash, Python, JS, or subagents.

## Tool Permissions & System-1 Auto-Approve (`permissions.json`)

Configure `permissionMode` in `settings.json`, `/settings`, by running `/permissions` and choosing from the list, or with `/permissions [unrestricted|ask|auto|read-only]` (until typo exits, across `/new` and `/resume`; `/permissions save` writes the current mode to `settings.json` for future runs, and says so when this project's files ask for a stricter one; `/permissions forget <tool>` asks again for a tool you allowed until you exit (`edit` and `write` are one choice, taken back together; agents started after you choose "Allow all file changes until you exit" may change files too, ones already running keep asking), and `/permissions status` lists those by name; `/permissions reload` rereads the rules and keeps the mode in use (a stricter rule still applies); a conversation reopened with `/resume` or `/import` keeps its own mode when that asks more; moving to a conversation of another folder also applies the mode that folder's project files ask for when that asks more; `/panel permissions` does all of this on one screen). The four modes are named Run freely (`unrestricted`), Ask when risky (`auto`), Ask me first (`ask`) and Look only (`read-only`). The footer starts with the mode: `run freely` for Run freely, otherwise its name, such as `ask me first`:
- `unrestricted` (default when no mode was chosen, except over ACP): permits tools unless matched by an explicit `deny` rule. `ask` rules do not apply in this mode.
- `ask`: allows read-only tools, and an agent's message to the agent that started it (`send_message` to `coordinator` or `parent`); prompts interactively (or blocks headlessly) for writes/shell/mutating tools unless matched by an `allow` rule. A subagent started from an interactive session asks in the same dialog, which names the agent (`Agent 1 · worker asks. Allow bash to run this command?`); **Allow … for this agent** covers that agent only. It is denied when nobody can answer: a headless parent, a lost parent, or an agent started by another agent. Questions from several agents come one at a time. A background agent can ask while you are typing: your draft is kept, and an approval dialog ignores every key but Esc and Ctrl+C for its first half second, so an Enter already on its way approves nothing. If the agent stops while its question is on screen, the question closes. Time spent waiting for your answer does not count toward the agent's timeout. When two dialogs are open, only the one on top takes keys, and none opens while an external editor (Ctrl+G) has the terminal.
- `auto`: runs deterministic rules + a built-in hard safety floor (blocking destructive root/home `rm` including quoted/subshell forms, pipe-to-shell / process-substitution remote execution, raw disk overwrites, fork bombs, and direct/traversal access to `auth.json` or SSH private keys) first, then evaluates gray-area calls with a System-1 classifier (`typesafe/jev` or `llama-cpp`). Auto-approves only when `p(safe) >= permissionClassifierThreshold` (default `0.85`) and risk is `read_only` or `local_reversible`; fails closed to `ask` on uncertainty, errors, or timeouts. With no classifier connected it asks about every gray-area call, and `/panel permissions` and `/permissions status` say so. The classifier always sees the whole call: one whose arguments exceed 32,000 bytes is asked about without being sent.
  A tool from an extension, the SDK or an MCP server is never read-only by name: one called `read`, `grep` or `ls` is asked about like any other, and `read-only` blocks it.
- `read-only`: blocks all mutating and shell tools (while still honoring any explicit `ask` rules on read-only tools). Since there is no shell, it adds `grep`, `find` and `ls` unless you chose the tools yourself (`--tools`, `--no-tools`, `--no-builtin-tools`, or plain names in `defaultTools`), and takes them away when the mode changes.

**A new install** asks once, in the interactive program: `Ask me first` (`ask`) or `Run freely` (`unrestricted`). The answer is saved as `permissionMode` in `settings.json`. Esc asks before changes for that run and shows the question again next start. It is not shown when the agent folder already holds settings, a sign-in or sessions, when a flag, `settings.json`, `permissions.json` or a project has chosen a mode, or in print, JSON, RPC, ACP and MCP modes.

**ACP sessions** (`typo acp`) start in `ask` unless `permissionMode` in `settings.json` or `mode` in the global `permissions.json` chooses a mode, so the editor is asked before writes and shell commands. A project file can still tighten it, and the client can switch with `session/set_mode`.

Store global rules in `~/.typo/agent/permissions.json` (`deny` > `ask` > `allow`, with glob matchers on `tool`, `path`, and `command`). A `deny` or `ask` rule matches the tool's name in any case (`Bash` is `bash`); an `allow` rule needs the exact name. A `deny` or `ask` rule for `bash` or `powershell` also covers `background_shell` starting a command, and one for `workflow_run`, `workflow_save`, `workflow_list` or `workflow_status` (tools of older versions) covers `workflow` with that action; hook matchers for these names apply the same way. A question that an `ask` rule raises offers only **Allow once** and **Deny**, because the rule asks again for the next call. Trusted `.pi/permissions.json` may only tighten `mode` and add `deny`/`ask` rules—never weaken mode or inject `allow` rules. A project's `.pi/settings.json` is held to the same rule: its `permissionMode` and `permissionClassifierThreshold` apply only when stricter than yours, and its `permissionClassifierModel` and `defaultClassifierModel` are ignored. Its `hotReloadPolicy` applies only when at least as strict as yours (`deny`, then `ask`, then `auto`), its `allowSelfBinaryExec: true` is ignored unless you set it too, and its `hotReloadMaxPerWindow` cannot be higher than yours. In `ask` and `auto` mode, changing `settings.json`, `permissions.json`, `mcp.json` or `trust.json` in the agent folder, or `settings.json`, `permissions.json` or `mcp.json` in the project's `.pi`, with `edit` or `write` is asked about even after "Allow all file changes until you exit", and the classifier does not approve it; an `allow` rule still can.

**Typo answers its agents' routine questions.** In `ask` and `auto` mode, in the interactive program, a question from one of the session's own agents first meets fixed rules in code. These send it to you, and the model is never asked:
- an `ask` rule that matches this call, a hook, a plan you have not approved yet (`/plan`: no edit, write or command), or a tool that an extension, SDK or MCP server provides (only Typo's own `read`, `ls`, `grep`, `find`, `edit`, `write` and `bash` can be answered);
- a tool argument Typo does not know (such as `file_path`, a working folder or environment for `bash`, or `background`), a call longer than 6,000 characters, or a written file longer than 40,000;
- a shell command with several lines or a tab;
- invisible or direction-changing characters (line breaks and tabs are fine inside a written file or an edit's text);
- a path written as `@name`, `file:…`, with `~`, `$`, `..` or an unusual space, a path outside the agent's folder (checked on the file the tool will really open, links resolved; a link that leads nowhere counts as outside), or any path part that starts with a dot (`.git`, `.env`, `.cargo`, `.npmrc`, `.vscode` and so on);
- writing instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `CONTEXT.md`, `SYSTEM.md`, `SKILL.md`, in any case and folder), `build.rs`, `rust-toolchain`, `Cargo.toml`, `Cargo.lock`, a `HEAD`, `commondir` or `config.worktree` anywhere, a `config`, `objects` or `refs` beside the others, any file in the hooks folder git uses (also one named by `core.hooksPath`), and a name that is not ASCII but folds or normalises to one of these (`AGENTſ.md`), also when a link leads to one or one of these in the agent's or the project's top folder is a link to the file;
- credentials, Typo's own settings, deleting or overwriting, and every shell command that is not made only of known simple steps.

A shell command is read the way the shell reads it. Single quotes, and double quotes without `$`, backticks, `\` or `!`, are taken literally, so `git commit -m "fix(tui): x"` and `find . -name "*.rs"` can be answered. Steps may be joined with `&&`, and a step may pipe into `head`, `tail`, `wc`, `sort` or `grep` naming no files; `2>&1` is fine. Every other shell feature (`$`, backticks, `;`, `||`, `>`, `<`, unquoted wildcards, a lone `&`, `~` or `=` at the start of a word) goes to you. Each step must be a program from Typo's list with options from that program's own list, spelled exactly; joined short options (`-la`) count only when every letter is listed and only the last takes a value, and a value right after a short option may only be digits (`-n5`, `head -50`). A separate value that starts with `-` goes to you unless a digit follows (`find -mtime -1`), and `git log` and `git show` take `--pretty` and `--format` only with `=` (`--format=%H`), since git reads the next word as an option or a revision of its own. Paths must stay inside the folder; the first word after `grep`, `rg` or `git grep` is the pattern; `git grep` goes to you when a tracked hidden file (`.env`, `.github/`) is among the files it would search, or when it names a revision such as `HEAD`; `git diff`, `git show` and `git log -p` go to you when what they print could include such a file (with `--check` also beside `--stat` or `--name-only`); `rg` takes no `-g`/`--glob` or `-t`/`--type`, which can name hidden files. The list holds read-only tools (`ls`, `cat`, `head`, `tail`, `wc`, `grep`, `rg`, `sort`, `uniq`, `diff` of two files, `tree`, `file`, `stat`, `du`, `find` without actions), `echo`, and these, which must be the only command of the call apart from a leading `cd` to the agent's own folder, and that go to you when the agent sent them in one batch with other calls that change files: `mkdir` (every part of the path is checked), `touch`, `cp` and `mv` with two names, a source that is not a link and a target that does not exist yet (`mv` does not move folders), and `git switch -c <new branch>`. Git steps (`status`, `diff`, `log`, `show`, `add` of named files, `commit -m` without files, `git branch` listing only, `stash list`/`show` and similar) need a real `.git` in the folder or above it and no folder on the way that looks like a bare repository or has an entry named `HEAD` in any case; Once the repository is accepted, Typo has git list its own settings (`git config --list --show-origin --includes`, no shell, 2 seconds at most, once per question). Every git command goes to you when they define hooks (`hook.*`), are read from or include a file inside the project (other than `.git/config`), name a path Typo does not follow (`~user/`, `%(prefix)/`, `:(optional)`), name a program for `core.fsmonitor`, a filter, a diff converter or signing other than Git LFS, GnuPG, `ssh-keygen`, 1Password's `op-ssh-sign` or `difft` installed outside the project, or cannot be listed; and when the hooks folder (`core.hooksPath` or `.git/hooks`) holds an executable `post-index-change` or `reference-transaction`. `git commit` and `git switch` go to you when it holds anything executable that is not a `.sample`. `cargo build`, `check`, `test`, `clippy`, `doc`, `fmt`, `tree` and `metadata` need every `Cargo.toml` from the folder up to the repository's top to be tracked by git. Pushing, tags, resets, rewriting history, `git add -A`, `commit -a`, pathspec magic (`:/`), git settings, `make`, `npm test`, `pytest`, `go test`, scripts, installs, the network, `sudo` and stopping processes always go to you. **`cargo build`, `test`, `clippy`, `check` and `doc` run the project's own code (build scripts, macros, tests), which the agent may have just written**; the model is told so and allows them only when running that code belongs to the task.

What is left is sent, once, to the session's current model and connection, with your last five messages, the agent's task and its last ten calls; the agent's text and the call are given as JSON and marked as untrusted, and a written file is shown whole (Typo's rules refuse content over 40,000 characters). A `write` over a file that exists goes to you unless the agent read or wrote that file earlier in its run and its size, time and (on Unix) inode are unchanged since; when it reaches the model, the model is told the call replaces an existing file. The model judges only whether the call is safe and belongs to the task, not the order of the agent's steps. The fixed rules are run again right before an "allow" is given, since the folder may have changed meanwhile. It answers allow, deny or "ask the user", as one JSON object, alone or in one fenced block; a long reason is shortened. Anything else, a 20-second wait, an error, a stop or a reached spending limit sends the question to you, and the agent's details note why Typo could not decide (for example "the reply was not in the expected format"), never the reply itself. Its answer covers that one call only; a refusal and its reason go back to the agent. When you are asked, the dialog adds a short line, "Left to you: …", saying why. The agent shows "checking with Typo" while this runs (that time counts toward its time limit) and "waiting for your approval" only when you are asked (that time does not). Its answers are listed under "Typo answered" in the agent's details in `/panel` > Agents and `/tasks`, and are kept when the agent list is saved. The cost counts in the session. After `/model` or a sign-in change the next question goes to the new model. A virtual model (such as FreePi Fusion) does not answer agents: their questions come to you. An agent started by another agent, print, JSON, RPC and ACP runs, and `unrestricted` and `read-only` work as before. Agents that run inside Typo's own process (the in-process transport, used on Windows) are not changed.

A subagent starts in the mode its session is in at that moment, including one set with `/permissions` or `--permission-mode`, in place of the saved mode. The project's `.pi` files and the permission rules can still make it stricter. A running agent keeps its mode when you change yours.

In a trusted project with its own rules, agents and jobs made by the `scheduled_job` tool cannot be given another working folder (`cwd`), since they would not apply the rules there. A project has its own rules when it has `.pi/permissions.json`, or its `.pi/settings.json` has hooks, a `permissionMode` other than `unrestricted`, a `permissionClassifierThreshold`, or cannot be read.

`path` rules are matched against the path the tool will actually open, not just the text the model wrote. The argument is resolved against the session's working folder the same way the tools resolve it (`~/` expanded, `//`, `./` and `..` collapsed), and also with symlinks followed (a dangling symlink is followed to the file `write` would create); for `read` the alternate spelling the tool falls back to (a typographic apostrophe, a narrow space before AM/PM, decomposed accents) is checked as well. The rule pattern is turned into the same two forms: joined to the working folder (whose name is matched literally, even if it contains `[`, `*` or `?`) and normalized, and with symlinks in its literal folder part resolved. So `{"deny":[{"tool":"read","path":"/repo/secret.txt"}]}` also covers `secret.txt`, `./secret.txt`, `d/../secret.txt`, `/repo//secret.txt` and a symlink to the file. `deny` and `ask` rules match when any path form matches any pattern form, and their `tool` and `path` also accept `{a,b}` lists. `allow` rules are stricter: the path must not contain a `..` segment, its normalized form must match the normalized pattern, and its symlink-resolved form must match the symlink-resolved pattern. So `allow src/**` does not cover `src/../../etc/passwd`, a symlink in `src/` that points elsewhere, or (when `src` is itself a symlink) the link target's files named by their direct path. A bare `*` or `**` still allows every path except one containing `..`, which never matches an `allow` rule. A path that misses an `allow` rule falls back to the mode's normal handling (ask or classifier). In a Typo agent started in another folder (`cwd`), your own relative `deny` and `ask` paths also still hold from the folder the session started in; `allow` paths do not widen.

A `deny` or `ask` rule for `read` also covers Typo's other tools that open the file and pass on its content, or something made from it: `share_document`, `look_at_image`, `image_to_svg`, `preview_media`, `preview_3d_model`, `capture_screenshot`, `create_video`, `agent_drive_save` and `mobile_device`. `create_website` is refused or asked about when a file it would publish is covered. A `read` rule with a `path` covers `edit` (its answer shows whether a text is in the file) and `grep` of that path too; a `grep` over a folder leaves out the files that a `deny` rule covers, or that an `ask` rule covers when the search itself raised no question. An `allow` rule for `read` allows `read` only. Shell commands (`cat secret.txt`) and tools from extensions or MCP servers are not covered: write rules for `bash` or for that tool.

The same rules hold for files you name yourself. `typo @file` refuses to start when a `deny` rule for `read` covers the file, and names the rule and the file it is in. `/doc` still shows you such a file, but its text never goes to a model: the model cannot read the open document, and a comment on it is not sent. To allow it, change or remove the rule. An `ask` rule asks you about each read; naming the file with `@file`, or commenting on it, is your answer for that one time, and the model reading the open document by itself is asked about. Credential files are never sent.

A `deny` or `ask` rule for `write` or `edit` with a `path` also covers every other tool of Typo that saves a file there: `agent_drive_get`, `create_artifact` (the page, its extra files and `artifacts/index.html`), `generate_image`, `image_to_svg`, `create_video`, `resume_video`, `capture_screenshot`, `mobile_device` screenshots, `save_capability` and `workflow` with `save`. Pictures, videos and screenshots get a random ending in their name, so name their folder (`images/**`) or use a `*`. A `write` rule without a `path` covers `write`, `agent_drive_get`, `create_artifact`, `save_capability` and `workflow` with `save`. An `allow` rule for `write` allows `write` only. Shell commands and tools from extensions or MCP servers are not covered here either.

An `allow` rule with a `path` never approves a shell command or an agent launch, since those do not open the `path` they are given. If either `permissions.json` is not valid JSON, has an unknown `mode`, has a rule list that is not a list, or has a `deny` or `ask` entry that could never apply (neither a name nor an object, or an invalid glob such as `**.pem`), every tool call is refused with the file name and the problem until you fix it and run `/permissions reload`. An unrecognised `permissionMode` in `settings.json` does the same. Typo says so at start (on stderr in print, JSON and RPC modes), the footer reads `tools blocked`, and `/permissions status` starts with the problem. If `settings.json` (yours, or a trusted project's) cannot be read, or its `permissionMode` is not text, the session runs in `ask` until it is fixed (`read-only` chosen elsewhere stays), and Typo names the file. `--permission-mode` overrides this for one run, and `/permissions` still changes the mode in the session. The key in `permissions.json` is `mode`. If a file has `permissionMode` instead (the `settings.json` key), a restricting value is obeyed, `unrestricted` is ignored, and Typo says to rename the key. An `allow` entry with a misspelled key, an empty or non-text value, or none of `tool`, `path` and `command` is ignored, so it can never approve more than it says. A key Typo does not know in a `deny` or `ask` rule is left out, so that rule covers more, and an unknown list such as `denied` is ignored. Typo names each of these at start, on `/permissions reload` and in `/permissions status`; they block no tool. The approval prompt wraps long commands and edits, and starts on **Deny** when some lines do not fit. If a file changes, or a new one appears, after you were asked about a `write` to it, nothing is written and the model is told to read it again.

`command` rules are plain globs over the command text and are **not a security boundary**: `deny rm *` does not stop `/bin/rm x`, `command rm x` or `sh -c 'rm x'`. Use them to steer the agent and to save prompts, and rely on the mode (`ask`, `read-only`) for enforcement.

**Credential files** (`auth.json`, `secrets.json`, and the old Pi `oauth.json` and `oauth.json.migrated` in the agent folder, in both default folders `~/.typo/agent` and `~/.pi/agent` whichever is active, the TIMP wallet key, wallet database, reader key and proxy tokens in `~/.typo/timp` and `~/.timp`, their targets when they are symlinks, and on Unix and Windows any hard link to them) are refused in every mode, `unrestricted` included. For `read`, `write`, `edit` and `grep` the check resolves the path, including symlinks, and is exact; a `grep` over a folder that contains a credential folder (or with no `path`) silently leaves the files out of its results, and when `grep` reopens a file to show context lines, or `read` opens the file it was approved for, it checks that the opened file is not one of them (so swapping the path for a link after the check does not help).

The same file tools refuse SSH private keys (`.ssh/id_*`, public halves aside), also through a symlink; the shell check below does not cover them.

For `bash` and `powershell` the check is best effort, because a shell command cannot be fully analysed. Typo splits the command into words (both following the quoting rules, so `"my dir/auth.json"` and `my\ dir` stay one word, and with quotes ignored, so it still sees inside `"$(cat x)"`), follows `cd` (wherever the word stands, so `{ cd x`, `then cd x` and `command cd x` count, as do `-C x`, `--chdir=x` and `--directory=x`), and resolves each word against every folder the command may run in: relative paths, `~`, `$HOME`, `$TYPO_AGENT_DIR`, symlinks (with `..` after a symlink taken the way the kernel does), globs (`*` does not cross `/` or match a leading dot, as in the shell) and `{a,b}` lists. It refuses the command when a word reaches a credential file, names the agent folder together with a glob, names it or a folder above it (`..`, `~`, `/`) in a command that also runs a recursive tool, wherever that tool appears in the command so wrappers like `nice -n 5`, `timeout 10`, `env A=1` or `sudo -u me` do not hide it (`grep -r` or `-d recurse`, `rg`, `cp -r`/`-a`, `rm -r`, `chmod -R`, `chown -R`, `scp -r`, `tar`, `zip`, `rsync`; `ls -r` is not recursive; when `rm`, `chmod` and `chown` are the only such tools, only their own targets count, so `rm -rf dist && ls /` runs, unless a target cannot be worked out, as in `rm -rf "$1"`, `rm -rf $(cat list)` or `xargs rm -r`), names one of those folders to a tool that shows or packs what a folder holds (`diff`, `git diff`, `git grep --no-index`, `ag`, `ack`, `ugrep`, `ditto`, `pax`, `7z`, `bsdtar`, `gzip -r`, or `find` with `-exec` or a pipe into `xargs`; only the tool's own words count, so `git diff && ls ..` runs, and `find` runs when `-type d` or a `-name` such as `'*.md'` rules the credential files out, or when it only lists: `-exec ls -l`; `fd` with `-x` or `-X` and with a pipe into `xargs` counts like `find`, where `-t d` or `-e md` rules the files out), gives the agent folder itself another name (`mv`, `ln`) or sends the names in it to a program through `xargs`, puts an `xargs` or `fd` mark where a file name in it would stand (`xargs -I{} cat agent/{}`), copies or reads it with a recursive PowerShell command (`Copy-Item -Recurse`, `Get-ChildItem -Recurse` with a command that reads, `Compress-Archive`, `robocopy`, `xcopy`), builds a credential-looking name from a variable next to the agent folder (`cat agent/${f}.json`, `d=../agent; cat $d/auth.json`), or, after a `cd` to a folder only known at run time, names a file that could be `auth.json` or `secrets.json` (`cd $X && cat auth.json`, `cd $X && cat ${f}.json`; `manifest-${p}.json` is allowed because it cannot be either name). Other projects also use names such as `wallet.db` and `reader.key`, so those are refused only in the folders of Typo and `timp`, or when a folder known only at run time could be one of them: `sqlite3 data/wallet.db` is allowed.

Code for an interpreter (`python -c`, `node -e`, `perl -e`, `ruby -e`, `php -r`, `osascript`, `pwsh`, a here-document, or `echo` piped into one, also inside `sh -c`) is refused when its text names the agent folder itself, `.typo`, a credential file, or a pattern there. The path may be absolute, relative to the folder the command runs in, start with `~` or a variable, use `$TYPO_AGENT_DIR` (code that only sets the variable, or reads another file such as `$TYPO_AGENT_DIR/settings.json`, is fine), or be put together from quoted pieces (`join(home, '.typo', 'agent')`, `'.ty' + 'po'`). Code that copies or walks a folder above it (`copytree`, `cpSync`, `os.walk`, `rglob` on the home folder or `/`) is refused too. Another file there, such as `~/.typo/agent/settings.json`, can be read.

A script file that a command runs (`python3 x.py`, `sh x.sh`, `./x`, `source x`, `uv run x.py`) is read too, up to 1 MiB. Typo asks you, in every mode, when its text names a credential file or a pattern in the agent folder, or names the folder and also names such a file or lists, copies or walks the folder (`listdir`, `glob`, `copytree`, `cp -r`, `tar`). A script that only sets `$TYPO_AGENT_DIR`, or reads `settings.json` or sessions there, runs without this question. The question offers only `Allow once` and `Deny`. An `allow` rule with a `command` that matches answers it for good. Where nobody can answer, the command does not run.

Known limits of the shell check:
- Paths computed at run time get past it: base64- or `printf`-decoded names, code that builds the path from numbers or variables, variables set by an earlier command (`cat $X`), names assembled entirely from variables (`${stem}.${ext}`), names that `xargs` reads from a file or from a program other than `find`, `fd`, `ls`, `echo` and `printf`, and `find` or `fd` with a condition that seems to rule the files out.
- In a script file only lines that name the folder, or a name given to it on such a line, are seen, not a recursive command on a folder above it (`tar c ~`). A script that sets `$TYPO_AGENT_DIR` is taken to mean its own folder by it. Files that a script loads or starts, `make` targets, `npm run` scripts and compiled programs are not read.
- Typo has no operating-system sandbox for shell commands, so a program that gets past the check can read the files.
- Copying the agent folder with a tool that is not named above, and reading the copy.
- A recursive tool with no folder argument run from a folder above the agent folder (`rg token` or `grep -r token` in `~`): only folders named in the command are checked.
- Every `cd` target is applied to every word, ignoring order and subshell scope (this errs towards blocking). Nested brace lists are expanded loosely.
- To keep the check fast it stops after 64 distinct `cd` targets, a brace list of more than 256 words, or 20,000 file-system lookups for one command (a glob reads its folder as a stream, at one lookup per 256 entries plus one per matching entry, so a huge folder stops the check instead of filling memory, and a match found before the limit is never lost). When it stops early it refuses the command if the text mentions `auth`, `secr`, `..`, `~`, `.typo`, `.pi/` or the agent folder's name, and otherwise lets it through.

Use `read-only` or `ask` mode when these matter.

## File tools (`read`, `edit`, `write`, `grep`)

- `edit` refuses a file that is not valid UTF-8 and leaves it untouched. Pi decodes such a file with replacement characters and writes them back, which corrupts it.
- `edit` and `write` overwrite a regular file in place, so hard links and permissions are kept. On Linux, macOS and FreeBSD the space is reserved first, so a full disk, quota or file-size limit fails before the file changes. If a write still fails part way, the old content is put back where it can be read (`write` can do this on Linux only). This is best effort: it does not protect against the process being killed or power loss.
- The diff that `edit` reports is computed up to 4,000 changed lines (removed plus added). Past that it shows the lines between the unchanged start and end as removed and then added, instead of spending time and memory that grow with the square of the change. Pi has no such cap.
- `edit` ignores trailing whitespace when the exact `oldText` is not found. When that drops whitespace from the end of `oldText`, the match must end a line, so `foo ` does not replace the start of `foobar`. Pi accepts it mid-line. A final line holding only whitespace, with no newline, is kept (Pi fails such an edit). Spaces or tabs after the last line break of `oldText` are indentation, not trailing whitespace: the next line of the file must start with them unless it is blank, so `newText` is not indented twice (Pi drops them). An `oldText` of only whitespace must be in the file as written.
- `edit` replaces only the text each `oldText` names, also when it matched after normalizing quotes, dashes, Unicode forms or trailing whitespace: every other byte stays as it was. Pi rewrites the whole of each touched line from the normalized text. An `oldText` that covers only part of a character such as a ligature is not found.
- `edit` leaves each unchanged line with the ending it had, so a file with mixed endings stays mixed. New and changed lines get the file's ending (that of its first line feed). Pi rewrites every line with one ending. In a mixed file, an edit past the 4,000-line diff cap treats everything between the first and last changed lines as changed.
- `read`, `edit` and `grep` refuse a named pipe, socket or device, which could block or never end. `/dev/null` reads as empty. `write` still writes to pipes and devices, and fails at once for a named pipe that nothing is reading. `edit` and `write` lock the file while they change it; if another program holds the lock they wait up to 30 seconds, or until you cancel.
- `edit` and `read` refuse a file larger than 100 MiB; use a shell command for it.
- `edit` and `write` check the opened file, so a path swapped for a link to a credential file after the permission check is refused.
- `grep` shows at most 1000 context lines around a match, stops formatting once the 50 KB output is full, and shows only the matched line of a file larger than 100 MiB.
- `grep` context lines are counted by line feeds, like its line numbers, and carriage returns are removed from them. Pi also breaks context at a lone carriage return, which shows the wrong lines around a match.
- `grep` returns the matches it found when some path cannot be read, with a note naming it, and decodes UTF-16 files (with a byte order mark) for context lines too.
- `grep` shows matches from files whose names are not UTF-8, with `U+FFFD` for the unreadable bytes. The credential-file and `deny` rule filters are applied to the real name first.

## Todos, `/goal`, and `/loop` (`cron_*`)

- **`todo` tool & `/todo`:** Session-persisted task checklist (`list`, `set`, `add`, `update`, `toggle`, `remove`, `clear`) stored in Pi v3 custom entries (`typo.todos`), restored chronologically on `-c`/`/resume`/`/tree` branch navigation, and displayed above the editor while active. The tool accepts `text` as an alias for `title` and integer IDs. Toggling a completed task reopens it and clears its verification flag.
- **`/goal [--max N] <objective>`:** Activates verified completion mode. Before settling, Typo checks the `todo` list and prompts for continuation/verification until every task is marked `done` + `verified: true` (or stopped by the bounded continuation cap). `/goal clear` ends it, also during a run (`stop`, `off` and `cancel` also work). Clearing a goal also removes the task list it made, and the next request tells the model once that the goal was cancelled. `Esc`, an error, or choosing Deny at an approval prompt stops only the current turn: no more automatic follow-ups are sent, the goal stays active, Typo says "Goal still active · your next message continues it · /goal clear ends it", and the next prompt continues it.
- **`/loop <5m|*/5 * * * *> <prompt>` & `cron_create`/`cron_list`/`cron_update`/`cron_delete`:** In-session interval and 5-field cron schedules in local time, like `typo cron` (rejecting impossible calendar dates like Feb 31 and jumping leap-year cycles cleanly; a day matches either a restricted day of month or a restricted weekday, as in cron) that automatically run prompts when the interactive editor is idle (never clobbering an active draft). `/loop list` shows them; `/loop pause`, `resume` and `delete` take an id such as `cron-1` or just `1` (`delete all` removes every one).

## Keybindings (`keybindings.json`)

Override any editor or selector shortcut in `~/.typo/agent/keybindings.json` (apply live with `/reload`). As in Pi, key names are not case-sensitive (`Ctrl+L` and `ctrl+l` are the same key):

At start and after `/reload`, Typo names each unknown action, each value that is not a key, and two actions on one key in the same place. Taking one of an action's several default keys is fine: it keeps the others. An entry with no usable key keeps the default. An empty list, `[]`, turns an action off.

```json
{
  "tui.editor.historyPrevious": "alt+p",
  "tui.editor.historyNext": "alt+n",
  "app.models.save": "ctrl+s",
  "app.panel": "ctrl+r"
}
```

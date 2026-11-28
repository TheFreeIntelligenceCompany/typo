# Topic 02 — Provider Setup, Authentication & Model Selection

> **Topic ID:** `02-provider-auth-and-models`
> **Scope:** `/provider` & `/setup` hub, API key onboarding (`auth.json`), Custom Provider 5-step wizard (`models.json`), Add Model wizard (`/model add`), `/model` fuzzy selector & `Ctrl+S` default persistence, `/scoped-models` & `Ctrl+P`/`Shift+Ctrl+P` model cycling, `/thinking` & `Shift+Tab` reasoning-level control, `/login` (OAuth + cloud multi-step auth) & `/logout`, CLI model/auth overrides (`--list-models`, `--provider`, `--model`, `--models`, `--thinking`, `--api-key`), and `typo auth` automation subcommands (`check`, `print-api-key`, `print-bearer-token`).
> **Primary sources:** `src/interactive/provider_setup.rs`, `src/interactive/auth.rs`, `src/interactive/scoped_models.rs`, `src/interactive.rs`, `src/session_picker.rs`, `src/catalog.rs`, `src/auth_command.rs`, `src/lib.rs`.

---

### [TMP-02-1] First-Time API Key Setup via `/provider` & `/setup` Hub

- **Type:** Medium
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Maya, a backend engineer who just installed `typo` on a fresh machine and has an Anthropic API key in her password manager.
- **Goal:** Save an API key for a built-in provider through the guided setup hub so Typo automatically selects a working default model and persists it for future sessions.
- **Entry:** Launch `typo` in a TTY with no credentials configured, then submit `/provider` (or alias `/setup`) in the interactive editor.
- **Keyboard path:** `/provider` `Enter` → `Enter` (option 1: Add API key) → type `anth` → `Enter` → paste or type key → `Enter`
- **Preconditions:**
  - Interactive TTY (`stdin` and `stdout` are terminals).
  - `~/.typo/agent/auth.json` has no saved providers and no `ANTHROPIC_API_KEY` (or other provider key) is set in the environment.
  - Welcome Card renders `Model` as `not set — run /provider or /login`, and the right side of the 2-line footer displays `no-model` in warning color.
- **Steps:**
  1. Maya types `/provider` and presses `Enter`. The **Provider & Model Setup** selector opens with 4 options:
     - `Add API key (Anthropic, OpenAI, OpenRouter, Gemini, xAI, Mistral, ...)`
     - `Sign in with account / OAuth (ChatGPT, Claude, OpenRouter, Copilot, ...)`
     - `Add custom provider (Ollama, LM Studio, vLLM, OpenAI/Anthropic compatible)`
     - `Add a model to an existing provider`
  2. With option 1 highlighted, Maya presses `Enter`. The **Add API key — select provider:** picker opens, sorted popular-first (`anthropic`, `openai`, `openrouter`, `google`, `xai`, `mistral`, `groq`, `deepseek`, `fireworks`, `together`, `openai-codex`, `github-copilot`, followed alphabetically by remaining built-in and custom providers).
  3. Maya types `anth` to filter to `Anthropic (anthropic)` and presses `Enter`.
  4. The masked dialog `Anthropic — Enter API key` opens with subtitle `Saved securely to ~/.typo/agent/auth.json`, placeholder `sk-...`, prompt glyph `›`, and footer hint `Enter save   Esc cancel`.
  5. Maya pastes her key via bracketed paste (or types it). Every character renders as `•` (clipped to terminal width minus 4) with control characters stripped.
  6. Maya presses `Enter`. Typo atomically writes `{"type": "api_key", "key": "<secret>"}` under `"anthropic"` in `~/.typo/agent/auth.json`, triggers a background catalog refresh (unless `--offline`), refreshes the active connection if it was on that provider, activates Anthropic's default model, and writes `defaultProvider` and `defaultModel` into `~/.typo/agent/settings.json`.
  7. Typo returns to the interactive transcript/editor, prints `✓ Saved API key for Anthropic and selected anthropic/<default-model>.`, and updates the footer to `(anthropic) <default-model>`.
- **Ideal path:** Maya goes from `no-model` to an active, persisted Anthropic default model in ~10 seconds without hand-editing JSON or exporting shell variables, and the next `typo` launch starts directly on that model.
- **Alternate paths:**
  - **Direct subcommand shortcuts:** Running `/provider key`, `/provider api`, `/provider apikey`, `/provider api-key`, or `/setup key` skips the 4-option hub and opens `Add API key — select provider:` directly.
  - **Direct provider shortcut:** Running `/provider anthropic` bypasses the hub and delegates straight to `/login anthropic`.
  - **Updating an existing key:** Providers that already have an entry in `auth.json` display ` · ✓ saved key` in the picker; entering a new key overwrites the stored entry and hot-reloads the current connection while preserving the active thinking level.
  - **Clearing a mistyped key:** Pressing `Ctrl+U` clears the masked field; `Backspace` deletes one character.
- **Edge cases:**
  - **Blank submission:** Pressing `Enter` on an empty or whitespace-only key does not exit; the dialog displays `Please enter a value, or press Esc to cancel.` in error color until the user types a character or cancels.
  - **Cancellation:** Pressing `Esc`, `Ctrl+C`, `Ctrl+D`, or `Delete` at the hub, provider picker, or key prompt cancels cleanly without modifying `auth.json` or `settings.json`.
  - **Provider with no catalog model:** If `activate_model` cannot resolve a model for the chosen provider, Typo still saves the key and prints `✓ Saved API key for <Name>. Run /model or /provider model to select a model.`
  - **Offline launch (`--offline`):** Background catalog refresh is skipped; local built-in/cached models still activate immediately.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR` with a synthetic key verifies full UI, masking, `auth.json`, and `settings.json` writes without network calls).

---

### [TMP-02-2] Adding a Local/Self-Hosted Custom Provider with the 5-Step Wizard

- **Type:** Long
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Devon, a systems developer running `ollama` locally on a workstation (and occasionally pointing at an internal vLLM / Anthropic-compatible corporate proxy).
- **Goal:** Register a custom OpenAI-compatible local endpoint and model via the guided 5-step wizard so Typo persists it in `models.json` and immediately activates the model.
- **Entry:** Submit `/provider custom` (or choose option 3 `Add custom provider (...)` from `/provider` / `/setup`).
- **Keyboard path:** `/provider custom` `Enter` → `ollama` `Enter` → `Enter` (accept smart placeholder) → `Enter` (`openai-completions`) → `Enter` (skip optional API key) → `qwen3:32b` `Enter`
- **Preconditions:**
  - Interactive TTY running Typo (`TYPO_AGENT_DIR` may be empty or already have other providers).
  - User knows the endpoint URL, API protocol, and model ID served by their local server or proxy.
- **Steps:**
  1. Devon runs `/provider custom`. Step 1 opens: `Custom provider — Step 1/5: Provider ID` with subtitle `Short identifier used in --provider and /model (e.g. ollama, lmstudio, deepseek, my-proxy)` and placeholder `ollama`.
  2. Devon types `ollama` and presses `Enter`. Typo trims, lowercases, and sanitizes characters outside `[a-z0-9-_]` to `-`.
  3. Step 2 opens: `Custom provider (ollama) — Step 2/5: Base URL` with subtitle `API base URL (leave blank to use placeholder)`, smart placeholder `http://localhost:11434/v1` (since ID contains `ollama`), and hint `Enter save (or skip if blank)   Esc cancel`. Devon presses `Enter` on the blank input to accept `http://localhost:11434/v1`.
  4. Step 3 opens: `Custom provider (ollama) — Step 3/5: API Protocol` selector listing:
     - `openai-completions  — OpenAI Chat Completions (Ollama, vLLM, LM Studio, DeepSeek, Groq)`
     - `openai-responses    — OpenAI Responses API`
     - `anthropic-messages  — Anthropic Messages API`
     Devon presses `Enter` on `openai-completions`.
  5. Step 4 opens: `Custom provider (ollama) — Step 4/5: API key (optional)` with masked input and placeholder `(optional — press Enter for local server)`. Because local Ollama needs no auth, Devon presses `Enter` to leave it blank.
  6. Step 5 opens: `Custom provider (ollama) — Step 5/5: Model ID` with placeholder `qwen3:32b`. Devon types `qwen3:32b` and presses `Enter`.
  7. Typo updates `~/.typo/agent/models.json` under `providers.ollama` with `baseUrl: "http://localhost:11434/v1"`, `api: "openai-completions"`, `apiKey: "local"` (because the key was left blank), and pushes `{ "id": "qwen3:32b", "name": "qwen3:32b", "contextWindow": 128000, "maxTokens": 16384 }` into `models`.
  8. Typo immediately validates `~/.typo/agent/models.json` via `model_config::load`, activates `ollama/qwen3:32b`, writes `defaultProvider`/`defaultModel` to `settings.json`, and prints `✓ Added custom provider "ollama" (http://localhost:11434/v1) and switched to ollama/qwen3:32b.`.
- **Ideal path:** Devon configures a local Ollama provider and switches into `ollama/qwen3:32b` in 5 guided prompts with zero manual JSON authoring, validated on save and immediately visible in `/model` and the footer.
- **Alternate paths:**
  - **Aliases:** `/provider add`, `/provider new`, or `/setup custom` enter the exact same 5-step wizard.
  - **LM Studio smart default:** Entering a Provider ID containing `lmstudio` auto-fills the Step 2 placeholder with `http://localhost:1234/v1`; any other ID defaults to `https://api.example.com/v1`.
  - **Authenticated corporate proxy:** Entering Provider ID `corp-proxy`, Base URL `https://llm.internal.example/v1`, selecting `openai-responses` or `anthropic-messages`, and pasting an API key in Step 4 saves the secret to `~/.typo/agent/auth.json` (instead of writing `"apiKey": "local"` into `models.json`).
- **Edge cases:**
  - **Invalid Base URL scheme:** Entering `localhost:11434/v1` (missing `http://` or `https://`) in Step 2 aborts immediately with error `Base URL must start with http:// or https://` and leaves `models.json` unchanged.
  - **Mid-wizard cancellation:** Pressing `Esc`, `Ctrl+C`, or `Ctrl+D` at any step (including Step 5/5 after entering an API key in Step 4/5) returns cleanly without writing `auth.json` or `models.json`.
  - **Re-running on an existing custom provider:** Updates `baseUrl` and `api` on the existing provider object in `models.json` and appends the new model only if its `id` is not already present (no duplicate model entries, preserves existing `apiKey`).
  - **Sanitized Provider ID:** Spaces or punctuation in Step 1 (e.g., `My Proxy!`) normalize to `my-proxy-`; an empty input triggers `Please enter a value, or press Esc to cancel.`.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR`; verifies every step prompt, placeholder, `models.json` + `auth.json` output, and immediate schema validation offline).

---

### [TMP-02-3] Adding a Newly Released Model via the Add Model Wizard

- **Type:** Short
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Priya, an ML engineer whose team just received early access to a newly announced Anthropic model ID not yet in Typo's bundled catalog.
- **Goal:** Register the new model ID with a readable display name and custom context window under her active provider and start using it right away.
- **Entry:** Submit `/model add` (or `/provider model`, `/provider add-model`, or option 4 from `/provider`).
- **Keyboard path:** `/model add` `Enter` → `Enter` (active provider pre-ranked first) → `claude-sonnet-5-preview` `Enter` → `Claude Sonnet 5 Preview` `Enter` → `1,000,000` `Enter`
- **Preconditions:**
  - Typo is open in interactive mode with an active Anthropic connection (stored API key or `ANTHROPIC_API_KEY`).
- **Steps:**
  1. Priya runs `/model add`. The **Add model — select provider:** picker opens with her currently active provider pinned at the top labeled `Anthropic (anthropic) · active`, followed by popular and custom providers.
  2. Priya presses `Enter` on `Anthropic (anthropic) · active`.
  3. Prompt 1 opens: `Add model to Anthropic (anthropic) — Model ID` (required, placeholder `model-id`). Priya enters `claude-sonnet-5-preview` and presses `Enter`.
  4. Prompt 2 opens: `Add model (claude-sonnet-5-preview) — Display name (optional)` with subtitle `Press Enter to reuse the Model ID` and placeholder `claude-sonnet-5-preview`. Priya types `Claude Sonnet 5 Preview` and presses `Enter`.
  5. Prompt 3 opens: `Add model (claude-sonnet-5-preview) — Context window tokens (optional)` with subtitle `Press Enter for default 200000` and placeholder `200000`. Priya types `1,000,000` (commas and underscores are stripped before parsing) and presses `Enter`.
  6. Typo writes the model entry (`id`, `name`, `contextWindow: 1000000`, `maxTokens: 16384`) under `providers.anthropic.models` in `~/.typo/agent/models.json`, validates `models.json`, switches the active session to `anthropic/claude-sonnet-5-preview`, updates `defaultProvider`/`defaultModel` in `settings.json`, and prints `✓ Added model "claude-sonnet-5-preview" to Anthropic and selected anthropic/claude-sonnet-5-preview.`.
- **Ideal path:** The newly added model is validated, saved in `models.json`, active in the current session, and searchable in `/model` with its custom display name and 1M context window.
- **Alternate paths:**
  - **Minimal fast entry:** Pressing `Enter` on both Display name and Context window reuses the Model ID as the display name and sets `contextWindow` to `200000`.
  - **Custom provider target:** Selecting a custom provider previously added to `models.json` appends the second model to that provider's `models` array without disturbing `baseUrl` or `api`.
- **Edge cases:**
  - **Invalid context window:** Typing `1M` or `-500` fails validation with `Context window must be a positive integer` and does not write `models.json`.
  - **Provider has no credentials yet:** Typo saves the model to `models.json`, cannot activate it, and prints a warning: `✓ Added model "<model_id>" to <Provider>. Add an API key with /provider key to use it.`
  - **Duplicate model ID:** Re-adding an already-present `model_id` skips pushing a duplicate entry and still activates the model if credentials exist.
  - **Cancellation (`Esc` / `Ctrl+C` / `Ctrl+D`):** Exits cleanly at any prompt with no changes to `models.json`.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR` with a seeded key to verify active-provider ranking, comma-formatted integer parsing, and `models.json` persistence).

---

### [TMP-02-4] Fuzzy Model Search, Scoped/All Toggle, Default Saving & Empty-Models Fallback in `/model`

- **Type:** Medium
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Leo, a full-stack developer with API keys configured for Anthropic, OpenAI, and OpenRouter plus a small curated `enabledModels` scope.
- **Goal:** Quickly switch models for the current session using fuzzy search, temporarily inspect out-of-scope models with `Tab`, and promote a newly chosen model to his persistent global default with `Ctrl+S`.
- **Entry:** Submit `/model` (or press `Ctrl+L` in the editor).
- **Keyboard path:** `Ctrl+L` → `Tab` (switch `Scope: scoped` → `all`) → type `openrouter/qwen` → `Ctrl+S`
- **Preconditions:**
  - Multiple providers have credentials; `enabledModels` is configured in `settings.json` (or `--models` was passed on startup), so `agent.scope` is non-empty.
- **Steps:**
  1. Leo presses `Ctrl+L` (or submits `/model`). The **Select model** picker opens with the global default sorted first (` · default` badge), the active model pre-highlighted, and the scope bar displaying `Scope: scoped   Tab switch`.
  2. Leo wants a model outside his current scope, so he presses `Tab`. The scope bar switches to `Scope: all`, exposing every available model across all authenticated providers and re-highlighting the current model.
  3. Leo types `openrouter/qwen` (tokenized on whitespace and `/`; also supports `re:<regex>` patterns). The list narrows live as he types.
  4. To switch for the current session only, Leo can press `Enter`, which switches immediately, updates the footer, and prints `Model: <model-id>`.
  5. Instead, Leo presses `Ctrl+S` to make the highlighted model his new global default. Typo switches the active session, writes `defaultProvider` and `defaultModel` to `settings.json`, automatically appends `openrouter/<model-id>` to both `settings.json`'s `enabledModels` array and the live `agent.scope` (because it was outside the active scope), emits `settings_changed` to extensions, and prints `Default model: openrouter/<model-id>`.
- **Ideal path:** Leo finds and switches to any model across providers in a few keystrokes, cleanly distinguishing one-off session switches (`Enter`) from persisted defaults (`Ctrl+S`), with `enabledModels` kept consistent automatically.
- **Alternate paths:**
  - **Exact direct switch:** Submitting `/model anthropic/claude-sonnet-4-5` (exact `provider/id` or unambiguous `id` match in scope) skips the picker entirely, switches immediately, and prints `Model: claude-sonnet-4-5`.
  - **Pre-seeded query:** Submitting `/model sonnet` opens `Select model` with `Search: sonnet` already populated and filtered.
  - **Empty-models fallback:** On a fresh installation with zero available models in a TTY, running `/model` (or pressing `Ctrl+L`) automatically launches the **Provider & Model Setup** (`/provider`) hub so the user can add an API key or custom provider without hitting a dead end.
- **Edge cases:**
  - **Empty-models fallback cancelled:** If the user presses `Esc` inside the auto-launched `/provider` hub, `/model` returns the error `No models available. Run /setup or /provider to add an API key or custom provider.` (In a non-TTY context, it returns `No models available` directly.)
  - **No search matches:** Typing an unmatched query displays `No matching models` in muted text; pressing `Enter` or `Ctrl+S` is a no-op until characters are erased with `Backspace`.
  - **Cancel (`Esc` / `Ctrl+C` / `Ctrl+D`):** Closes the picker and restores the fullscreen transcript without changing the active model or settings.
  - **Anthropic extra-usage notice:** Switching to an Anthropic model when eligible invokes `warn_anthropic_extra_usage` if the warning is enabled.
- **Walk mode:** `Live PTY` (tests both multi-provider seeded state for `Tab`/`Enter`/`Ctrl+S` and clean empty-auth state for `/model` → `/provider` fallback).

---

### [TMP-02-5] Curating a Cycling Scope with `/scoped-models`, Fast Model Cycling & Thinking-Level Control

- **Type:** Long
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Hannah, a staff engineer who alternates rapidly between a fast model for quick edits, a deep-reasoning model for architecture reviews, and a local model for offline drafts.
- **Goal:** Configure an ordered shortlist of models in `/scoped-models`, persist it to `settings.json`, cycle through those models in order with `Ctrl+P` / `Shift+Ctrl+P`, and tune reasoning depth via `/thinking` and `Shift+Tab`.
- **Entry:** Submit `/scoped-models` in the interactive editor; afterward use `Ctrl+P`, `Shift+Ctrl+P`, `/thinking`, and `Shift+Tab` in the main editor.
- **Keyboard path:** `/scoped-models` `Enter` → `Ctrl+X` → type `sonnet` → `Enter` → `Ctrl+U` → type `gpt-5` → `Enter` → `Ctrl+U` → `Alt+↑` → `Ctrl+S` → `Esc` → `Ctrl+P` → `Shift+Tab` → `/thinking` `Enter` → `Ctrl+S`
- **Preconditions:**
  - At least two providers (e.g., Anthropic and OpenAI) have credentials configured, including at least one reasoning-capable model.
- **Steps:**
  1. Hannah submits `/scoped-models`. The **Model Configuration** TUI opens with header `Session-only. Ctrl+S to save to settings.`, a `Search:` line, rows displaying `✓ <id> [<provider>]`, a `Model Name: <name>` detail line, and footer hints:
     `Enter toggle   Ctrl+A enable all   Ctrl+X clear all   Ctrl+P provider`
     `Alt+↑/Alt+↓ reorder   Esc close` (rendered as `Option+↑/Option+↓` on macOS).
  2. Hannah presses `Ctrl+X` to clear all models, sees `Unsaved changes` appear, then filters and presses `Enter` to toggle on two models (`claude-sonnet-4-5 [anthropic]` and `gpt-5 [openai]`). She can also press `Ctrl+P` on any row to toggle an entire provider's models at once, or `Ctrl+A` to enable all (or all currently filtered) models.
  3. Clearing the search query (`Ctrl+U`), Hannah highlights her preferred second model and presses `Alt+↑` (`Alt+↓` to move down) to reorder the enabled cycling sequence. Each edit updates `agent.scope` live for the session.
  4. Hannah presses `Ctrl+S`. Typo saves the ordered `enabledModels` array to `~/.typo/agent/settings.json`, clears `Unsaved changes`, and displays `Model selection saved to settings`. She presses `Esc` to return to the editor.
  5. Back in the editor, Hannah presses `Ctrl+P` (`app.model.cycleForward`) to step forward to the next model in her ordered scope (`Shift+Ctrl+P` cycles backward). Typo switches the active connection, prints `Switched to <Name> (thinking: <level>)` (omitting the thinking suffix if `off` or non-reasoning), and refreshes the footer.
  6. Hannah presses `Shift+Tab` (`app.thinking.cycle`) to step the active reasoning model to its next supported thinking level (`off` → `minimal` → `low` → `medium` → `high` → `xhigh` → `max`, constrained to what the current model supports), printing `Thinking level: <level>` and updating `• <level>` in the footer.
  7. To inspect descriptions and save a persistent default thinking level, Hannah submits `/thinking`. The **Thinking Level** picker opens with `✓` on the active level and ` · default` on `defaultThinkingLevel`. She selects `high` and presses `Ctrl+S`, saving `defaultThinkingLevel: "high"` to `settings.json` and printing `Default thinking level: high`.
- **Ideal path:** Hannah maintains a tightly ordered 2–3 model rotation across sessions with instant `Ctrl+P` / `Shift+Ctrl+P` switching and one-keystroke `Shift+Tab` reasoning adjustments.
- **Alternate paths:**
  - **Direct `/thinking <level>`:** Running `/thinking off` or `/thinking medium` sets the session thinking level immediately without opening the picker (`Thinking level: medium`).
  - **CLI scope seeding:** Launching `typo --models "anthropic/claude-sonnet-*,openai/gpt-5"` initializes `agent.scope` for that run without mutating `settings.json`; opening `/scoped-models` edits that session scope and lets the user save it with `Ctrl+S`.
  - **Resetting scope to all models:** Pressing `Ctrl+A` when unfiltered followed by `Ctrl+S` removes `enabledModels` from `settings.json` (restoring unrestricted model cycling).
- **Edge cases:**
  - **Unavailable scoped models:** If `enabledModels` references a model whose provider currently lacks credentials, `/scoped-models` still lists it as `<provider>/<id> [unavailable]` with detail `Model unavailable`, allowing the user to uncheck or remove it cleanly.
  - **First `Ctrl+C` clears search:** When `Search:` is non-empty inside `/scoped-models`, pressing `Ctrl+C` clears the query instead of closing the screen; pressing `Ctrl+C` again when empty closes it.
  - **Single-model cycling:** Pressing `Ctrl+P` / `Shift+Ctrl+P` when only one model is enabled prints `Only one model in scope` (or `Only one model available` when unscoped) without erroring.
  - **Non-reasoning model + `Shift+Tab`:** Pressing `Shift+Tab` when the active model does not support thinking prints `Current model does not support thinking`.
  - **Invalid `/thinking` argument:** Running `/thinking turbo` returns `Unknown thinking level "turbo". Available levels: ...`.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR` with two seeded providers; verifies `/scoped-models` keybindings, `settings.json` `enabledModels` order, `Ctrl+P`/`Shift+Ctrl+P`, `Shift+Tab`, and `/thinking` `Ctrl+S`).

---

### [TMP-02-6] Account OAuth Sign-In, Cloud Auth Multi-Step Flows & Credential Removal via `/login` and `/logout`

- **Type:** Long
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Sam, a developer switching between a personal ChatGPT/Claude subscription account, a work Google Vertex AI project, and rotating stored credentials off a shared laptop.
- **Goal:** Authenticate using either an OAuth account flow or a provider-specific multi-step cloud credential flow via `/login`, and later revoke stored credentials cleanly via `/logout`.
- **Entry:** Submit `/login` (or `/login <provider>`) to authenticate; submit `/logout` to remove stored credentials.
- **Keyboard path:** `/login openai` `Enter` → `Enter` (`Sign in with ChatGPT`) → complete browser/device OAuth; later `/logout` `Enter` → select provider → `Enter`
- **Preconditions:**
  - Interactive TTY running Typo.
  - For OAuth browser/device flows, network access to the provider's OAuth endpoint (or an extension-registered OAuth provider).
- **Steps:**
  1. Sam submits bare `/login`. Because providers support both OAuth and API keys, Typo opens **Select authentication method:** with two choices: `Sign in with an account` and `Sign in with an API key`.
  2. Choosing `Sign in with an account` opens **Select provider to log in:** filtered to OAuth-capable providers (e.g., Anthropic, OpenAI, OpenAI Codex, OpenRouter, GitHub Copilot, xAI, `Meta (Muse subscription)`, Kimi Coding, Radius, plus extension OAuth providers). Any provider already saved in `auth.json` displays ` · stored credential`.
  3. Alternatively, when Sam runs `/login openai` directly, Typo skips the provider picker and shows a provider-specific method label (`Sign in with ChatGPT` for `openai`, `Sign in with SuperGrok or X Premium` for `xai`, `Sign in with Meta` for `meta`) alongside `Sign in with an API key`.
  4. Sam selects `Sign in with ChatGPT` and completes the OAuth flow. Typo saves the OAuth token object (`type: "oauth"`, `access`, `refresh`, `expires`) to `~/.typo/agent/auth.json`, triggers background catalog refresh, and—if no model was active (`agent.connection.is_none()`)—automatically selects the provider's default model and persists `defaultProvider`/`defaultModel` to `settings.json`.
  5. Typo prints `Logged in to OpenAI. Selected <default-model>. Credentials saved to ~/.typo/agent/auth.json` (or `Saved API key for <Name>...` for API-key logins).
  6. Later, Sam configures work credentials with `/login google-vertex` → `Sign in with an API key` (automatic since Vertex is API/ADC-only) → **Select Google Vertex AI authentication method:** (`Google Cloud API key` / `Application Default Credentials` / `Service account credentials file`) → enters `Enter Google Cloud project ID`, `Enter Google Cloud location`, and (for service account) `Enter service account credentials file path`, storing `{ "type": "api_key", "env": { "GOOGLE_CLOUD_PROJECT": ..., "GOOGLE_CLOUD_LOCATION": ..., "GOOGLE_APPLICATION_CREDENTIALS": ... } }` in `auth.json`.
  7. Before returning the loaner laptop, Sam runs `/logout`. Typo opens **Select provider to log out:** listing only entries stored in `auth.json` (`<Name> (<id>) · stored credential`).
  8. Sam selects OpenAI and presses `Enter`. Typo deletes `"openai"` from `auth.json`, refreshes the active connection if needed, and prints `Logged out of OpenAI`. Removing an API-key entry instead prints `Removed stored API key for <Name>. Environment variables and models.json config are unchanged.`.
- **Ideal path:** Sam seamlessly authenticates with OAuth or multi-field cloud credentials, gets an active model automatically on first sign-in, and revokes stored credentials cleanly via `/logout` without disturbing shell environment variables or `models.json`.
- **Alternate paths:**
  - **Other specialized `/login` flows:**
    - `amazon-bedrock`: `Select Amazon Bedrock authentication method:` (`Bearer token` → masked key; `AWS profile` → `Enter AWS profile name` storing `AWS_PROFILE`; `Existing AWS credential chain` → confirmation dialog).
    - `cloudflare-ai-gateway` / `cloudflare-workers-ai`: masked API key → `Enter Cloudflare account ID` (→ `Enter Cloudflare AI Gateway ID` for gateway).
    - `github-copilot` (OAuth): prompts `GitHub Enterprise URL/domain (blank for github.com)` before starting device flow.
    - `llama.cpp`: prompts `llama.cpp server URL [<default>]` → `API key (optional)` → live reachability check against the server → saves `LLAMA_BASE_URL` (and optional key) and refreshes discovered models.
  - **Via `/provider` hub:** Selecting option 2 (`Sign in with account / OAuth (...)`) or running `/provider oauth` / `/provider login` invokes `/login`.
- **Edge cases:**
  - **Empty `auth.json` on `/logout`:** Prints `No stored credentials to remove. /logout only removes credentials saved by /login; environment variables and models.json config are unchanged.` and returns immediately without opening a picker.
  - **Back-navigation on cancel:** Cancelling a credential prompt when `/login` was opened without a provider argument loops back to `Select provider to log in:`; cancelling a direct `/login <provider>` exits immediately to the editor.
  - **Provider has no default model on initial sign-in:** Saves credentials and prints `Logged in to <Name>, but no default model is configured for provider "<id>". Use /model to select a model.` (or `its default model "<default>" is not available`).
  - **Corrupt `auth.json` on `/logout`:** Non-object `auth.json` returns `Expected auth.json to contain an object`.
- **Walk mode:** `Mock / Offline PTY` for OAuth browser flows (verify method/provider pickers, direct `/login <provider>` labels, Bedrock/Vertex/Cloudflare API-key persistence, and `/logout` flows in live PTY; mock or manual-check external browser OAuth callback).

---

### [TMP-02-7] Headless Model Discovery, CLI Run Overrides & `typo auth` Automation Subcommands

- **Type:** Medium
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Alex, a DevOps engineer integrating `typo` into CI pipelines, shell wrappers, and health-check scripts.
- **Goal:** Inspect available models from the CLI, override provider/model/thinking/API key for a single headless run without mutating user config, and check or extract credentials programmatically with deterministic exit codes via `typo auth`.
- **Entry:** Non-interactive shell invocations of `typo --list-models`, `typo -p --provider ... --model ... --thinking ... --api-key ...`, and `typo auth {check|print-api-key|print-bearer-token}`.
- **Keyboard path:** Shell CLI commands (non-interactive; no TUI keystrokes).
- **Preconditions:**
  - `typo` binary on `PATH`; `TYPO_AGENT_DIR` points to a config directory with zero, one, or multiple providers configured in `auth.json` / environment variables.
- **Steps:**
  1. Alex lists all available models with `typo --list-models` (or filters with `typo --list-models sonnet`). Typo prints a column-aligned table (`provider`, `model`, `context`, `max-out`, `thinking`, `images`) sorted by provider and model ID, then exits `0`.
  2. Before launching an automated code review job, Alex runs a readiness probe:
     `typo auth check --provider anthropic --json`
     - When credentials are valid, stdout emits `{"status":"ready","provider":"anthropic","authType":"api_key"}` and exits **`0`**.
     - When credentials are missing, stdout emits `{"status":"not_ready","provider":"anthropic","reason":"credentials_not_configured"}` (or `"provider_not_found"` for an unknown provider) and exits **`1`**.
     - When `auth.json` or `models.json` is malformed/invalid, stdout emits `{"status":"invalid","provider":"anthropic","reason":"invalid_state"}` and exits **`2`**.
  3. For strict read-only auditing (without refreshing expired OAuth tokens or executing `!command` shell-backed keys in `auth.json`), Alex adds `--no-refresh`:
     `typo auth check --provider anthropic --json --credentials --no-refresh`
     Typo validates `auth.json` strictly and returns any `!command` key reference verbatim as written without executing it.
  4. To pass a stored key to an external curl/helper script, Alex runs:
     `typo auth print-api-key --provider anthropic` (or `--model claude-sonnet-4-5` to infer the configured provider). Typo prints only the raw API key to stdout and exits `0`.
  5. For an OAuth-backed provider, Alex runs:
     `typo auth print-bearer-token --provider openai-codex --min-expiry 45m`
     Typo ensures the token has at least 45 minutes of validity (default `30m`, units `ms`/`s`/`m`/`h`), refreshing it if needed, prints the bearer token to stdout, and exits `0`.
  6. Finally, Alex executes a one-shot print turn overriding provider, model, reasoning effort, and credential strictly for that process:
     `typo -p --provider anthropic --model claude-sonnet-4-5 --thinking high --api-key "$CI_ANTHROPIC_KEY" "Summarize the failing test output."`
     Typo runs the prompt without writing `$CI_ANTHROPIC_KEY` to `auth.json` and prints the final assistant response to stdout.
- **Ideal path:** CI scripts reliably gate on `typo auth check` exit codes (`0`/`1`/`2`), inspect/extract credentials cleanly without scraping TUI screens, and override model/thinking/key per invocation with zero side effects on `~/.typo/agent/`.
- **Alternate paths:**
  - **Plain-text `typo auth check`:** Omitting `--json` prints the status (`ready`, `not_ready`, or `invalid`), or the raw credential string when `--credentials` is passed and status is `ready`.
  - **Resolving by `--model`:** `typo auth check --model claude-sonnet-4-5 --json` resolves the provider automatically from the model catalog.
  - **Scoped CLI launch:** Passing `--models "anthropic/claude-sonnet-*,openai/gpt-5"` restricts model selection and `Ctrl+P` cycling for interactive sessions.
- **Edge cases:**
  - **Missing selector on `typo auth`:** Calling `typo auth check` without `--provider` or `--model` prints `Error: Auth checks require --provider <provider> or --model <model>` and exits **`2`** (`print-api-key` / `print-bearer-token` print `Error: Credential printing requires --provider <provider> or --model <model>` and exit **`1`**).
  - **Mismatched credential type:** Running `typo auth print-api-key --provider <oauth-provider>` prints `Error: Provider "<p>" is configured with OAuth, not an API key` and exits `1`; running `print-bearer-token` on an API-key provider prints `Error: Provider "<p>" is not configured with an OAuth bearer token` and exits `1`.
  - **Ambiguous `--model` across multiple configured providers:** `typo auth print-api-key --model <shared-id>` fails with `Error: Multiple configured providers matched (<p1>, <p2>). Specify --provider.` and exits `1`.
  - **Invalid `--min-expiry` or flag mismatch:** `--min-expiry 30x` fails with `Error: --min-expiry must use a duration such as 30m or 1h`; passing `--json` to `print-api-key` fails with `Error: --json is only supported by auth check`.
  - **Invalid `--thinking` on top-level CLI:** Passing `--thinking bogus` prints a `Warning:` and continues using the default thinking level instead of aborting.
  - **Empty/unmatched `--list-models`:** With zero authenticated models prints `No models available. ...`; with an unmatched filter prints `No models matching "<query>"`.
- **Walk mode:** `CLI / Headless` (fully automatable against temporary `TYPO_AGENT_DIR` fixtures verifying stdout, JSON schema, `--no-refresh`, and exact exit codes `0`/`1`/`2`; `--api-key` live turn requires a mock HTTP server or live key).

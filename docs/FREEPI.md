# FreePi in Typo

Typo includes FreePi and personal providers in one harness. The [startup preference](CONFIGURATION.md#free-mode-at-startup) is on by default. Choosing a personal model switches off FreePi behavior for that session, regardless of the preference.

- **Switching modes live:**
  - FreePi models (`🔥 free-pi/... · Free (ads)`) are pinned to the top of `/model`.
  - Run `/free` (`[on|off|<model>]`) inside any session to pick a FreePi model or toggle back to your own provider.
  - Keyboard model cycling stays in the current mode. A bare `/model refresh` on a personal account skips FreePi.
  - Whenever you switch from a private provider to FreePi, Typo shows an ad/training disclosure and (if the session has existing messages) asks whether to **Continue this session**, **Start a fresh session**, or **Cancel**.
- **FreePi Mode** (`free-pi` / `free-pi-defense`):
  - Keeps Typo's standard welcome card at the top (with an optional `Update Available` banner underneath), while visually distinguishing Free Mode with a lavender prompt frame (`#a798e2`), above-editor meter notice & 5-row hoverable clickable ad card, and footer credits meter.
  - Injects FreePi `AGENT_RULES` into the system prompt and enables all FreePi server-backed tools (`web_search`, `docs_lookup`, `generate_image`, `look_at_image`, `free_pi_usage`, `free_pi_buy_credits`, `free_pi_docs`, `freepi_stack`, `create_website`, `manage_websites`, `create_video`, `resume_video`).
  - Sends `x-session-id`, `x-turn-id`, `x-client-version`, `x-freepi-*`, and redacted `x-ad-context` strictly to the FreePi API origin (`https://api.freepi.ai` or `FREEPI_BASE_URL`).
- **Normal Mode** (any user-owned provider via `/model` or `--provider` — Anthropic, OpenAI, OpenRouter, etc.):
  - Immediately reverts to standard Typo theme colors, welcome card, and footer.
  - Zero ads, zero `/me` or `/ads/next` requests, zero FreePi system prompt rules, zero FreePi tools, and zero FreePi headers or ad-context capture — inference is completely private to your own provider.

In the [Typo Chromatic Mac app](../examples/chromatic/README.md), accept the current terms if you agree, scan the one-time Web Connect QR code and match the code on your phone. Approval renews outdated consent on your account. Sign-out ends the local session and leaves other devices signed in. The standalone cartridge's public QR signs in the phone only.

Chromatic checks for `free_unlimited` access before each turn. FreePi can still spend bonus or purchased credits if its free route fails. Read the credit notice and press **Start** on **Send once** to confirm each prompt.

## Architecture Overview

All FreePi harness logic lives under `src/freepi/`:

| Module | Responsibility |
| --- | --- |
| `src/freepi/mod.rs` | Provider IDs (`free-pi`, `free-pi-defense`), origin normalization, env helpers, shared `RuntimeState` (`session_id`, `turn_id`, credits, active ad token, telemetry buffers) |
| `src/freepi/http.rs` | Blocking HTTP JSON client via `curl --config -` stdin transport (tokens never appear in `argv`) |
| `src/freepi/credentials.rs` | Symlink-safe, origin-bound `0600` storage for `credentials.json`, `consent.json`, `attribution.json`, `pending-login.json` (also reads legacy `~/.free-pi/agent/credentials.json`) |
| `src/freepi/api.rs` | Typed FreePi API client for `/client-version`, `/auth/*`, `/me*`, `/session/reset`, `/bug-reports`, `/tools/*`, and `/sites/*` |
| `src/freepi/auth.rs` | Interactive consent (`CONSENT_VERSION = "4"`), version gate (`min`/`latest`), guest trial, browser connect login, GitHub device-code login, and `logout` (`/auth/logout-all`) |
| `src/freepi/catalog.rs` | Dynamic catalog sync via `GET /client-version` cached in `models-store.json`, `free-pi-defense` splitting, per-model context windows, optional `prompt_cache` lifetimes, and `compat.supportsDeveloperRole = false` |
| `src/freepi/credits.rs` | Display-only credits math (`CREDITS_PER_USD = 40000 / 3`), footer credits meter, low-credit warnings, and `/usage` formatting |
| `src/freepi/errors.rs` | Full FreePi `ERROR_CODES` taxonomy, user-friendly error rewriting, and non-retryable classification (`hourly_ceiling`, `concurrent_session`, `daily_cap`, etc.) |
| `src/freepi/ads.rs` | `/ads/next` & `/ads/impression` (sends `x-ad-layout: 2` and `x-ad-placement: freepi-cli-typo`), 5-row framed above-editor ad card (`┌ AD ███ ──┐`) with lavender normal / amber hover highlight, full-banner OSC 8 + SGR click handling, and secret-redacted `x-ad-context` (`x-ad-context: none` when opted out) |
| `src/freepi/header.rs` | FreePi compact startup header (`›π free-pi v… · 🔥 … · Free Unlimited: limited time`, `cwd (branch)`) and amber-bordered `Update Available` banner when `/client-version` advertises a newer release |
| `src/freepi/guard.rs` | Tool credential guard (blocks reading/exfiltrating `credentials.json`, `auth.json`, `byo-credentials.json`) and FreePi-scoped completion headers (`x-session-id`, `x-turn-id`, `x-client-version`, `x-freepi-*`) |
| `src/freepi/tools.rs` | Native implementations of `web_search`, `docs_lookup`, `generate_image`, `look_at_image`, `free_pi_usage`, `free_pi_buy_credits`, `free_pi_docs`, `freepi_stack`, `create_website`, `manage_websites`, `create_video`, `resume_video` |
| `src/freepi/commands.rs` | Interactive slash commands (`/usage`, `/buy-credits`, `/dashboard`, `/tos`, `/privacy-policy`, `/close-other-session`, `/invite`, `/referrals`, `/redeem`, `/feedback`, `/gift`, `/whats-new`, `/update`, `/copy-code`, `/rename`, `/tools`, `/todos`) |

## CLI Subcommands & Flags

- `typo logout` — Revoke server-side FreePi sessions (`POST /auth/logout-all`) and clear local credentials.
- `--device-login` — Force GitHub device-code login (`POST /auth/github/device`).
- `--redeem <code>` — Redeem a FreePi credit or promo code on startup.
- `--ref <code>` / `--src <channel>` — Persist first-touch referral and signup attribution.

## Update Channel (Coexisting with `free-pi-cli`)

- Typo sends `x-client-name: typo` and `x-typo-version: <Cargo.toml version>` alongside `x-client-version` (`0.6.28`) on FreePi API requests so `api.freepi.ai` can manage Typo releases separately from npm `free-pi-cli`.
- `GET /client-version` may return an optional `typo: { min, latest, notice }` object; the `Update Available` banner only appears when `typo.latest` / `typo.min` is newer than the running Typo binary.
- `GET /client-version` models may carry an optional `prompt_cache: { supported, short, long, supports_long_retention }` (seconds), mapped to `promptCache.short` / `promptCache.long` and `compat.supportsLongCacheRetention` for both `free-pi` and `free-pi-defense`. A completion may carry `freepi_cache: { ttl_seconds, expires_at }`, which wins for that turn. Missing or malformed values mean the lifetime is unknown. See [Idle compaction](CONFIGURATION.md#idle-compaction).
- Running `/update` inside Typo invokes `typo update --self` (SHA-256–verified GitHub Release managed update) and prompts `/reload-app` to hot-reload in place.

## Environment Variables

- `FREEPI_BASE_URL` — Override API base URL (default `https://api.freepi.ai`).
- `FREEPI_API_KEY` — Direct bearer token override.
- `FREEPI_DEVICE_LOGIN=1` — Force GitHub device-code sign-in.
- `FREEPI_NO_GRAVITY_PIXEL=1` — Opt out of ad context (sends `x-ad-context: none`).
- `FREEPI_REF` / `FREEPI_SRC` — Default referral code / signup channel.

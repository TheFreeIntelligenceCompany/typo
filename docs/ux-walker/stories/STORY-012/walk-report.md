# Walk Report — STORY-012: Account OAuth Sign-In, Cloud Auth Multi-Step Flows & Credential Removal via `/login` and `/logout`

- **Story ID:** `STORY-012` (`TMP-02-6`)
- **Topic:** `02-provider-auth-and-models`
- **Status:** `fail` (high-severity UX defects: all `/login` & `/logout` status/empty-state messages instantaneously wiped by Welcome Card redraw; `/logout` does not clear/refresh the active model & footer when revoking the only active provider)
- **Mode:** Live PTY (`PtySession(protocol="kitty")`, isolated `TYPO_AGENT_DIR`, `--offline`)
- **External-Service Caveat:** Live external OAuth browser redirect & callback exchange (ChatGPT, Claude, Copilot, etc.) were intentionally skipped as external-service flows; all local method/provider pickers, provider-specific OAuth labels, API-key/Vertex/Bedrock multi-step persistence, and OAuth/API-key `/logout` credential removals were verified live in PTY.
- **Screen Captures:** `docs/ux-walker/stories/STORY-012/screens/step-*.txt`

## Step-by-Step Verification

| Step | Action | Screen | Geometry Audit | Result |
|------|--------|--------|----------------|--------|
| 1 | Submit `/logout` with empty `auth.json` | [step-1-logout-empty.txt](screens/step-1-logout-empty.txt) | `issues=[]` | **Fail (`F-STORY-012-01`)** — Raw PTY stream confirms `No stored credentials to remove...` is emitted and **immediately erased** within the same burst by `\x1b[H\x1b[2J` Welcome Card redraw! User sees nothing happen. |
| 2 | Submit bare `/login` | [step-2-login-method-picker.txt](screens/step-2-login-method-picker.txt) | `issues=[]` | Pass — Opens **Select authentication method:** (`Sign in with an account`, `Sign in with an API key`). |
| 3 | Choose `Sign in with an account` | [step-3-login-oauth-providers.txt](screens/step-3-login-oauth-providers.txt) | `issues=[]` | Pass — Lists OAuth-capable providers (`Anthropic`, `GitHub Copilot`, `Kimi For Coding`, `Meta (Muse subscription)`, `OpenAI`, `OpenAI Codex`, `OpenRouter`, `Radius`, `xAI`). *(Skipped live browser redirect.)* |
| 4 | Submit direct `/login openai` | [step-4-login-openai-methods.txt](screens/step-4-login-openai-methods.txt) | `issues=[]` | Pass — Displays provider-specific `Sign in with ChatGPT` alongside `Sign in with an API key`. |
| 5 | Select `Sign in with an API key` and save key | [step-5-login-openai-apikey-saved.txt](screens/step-5-login-openai-apikey-saved.txt) | `issues=[]` | **Fail (`F-STORY-012-01`, `F-STORY-012-03`)** — Saves OpenAI key to `auth.json` and selects `openai/gpt-5.5` in `settings.json`, **but** confirmation banner is wiped by Welcome Card redraw and thinking initializes to `thinking off` (vs `medium` on relaunch). |
| 6 | Submit direct `/login xai` | [step-6-login-xai-methods.txt](screens/step-6-login-xai-methods.txt) | `issues=[]` | Pass — Displays `Sign in with SuperGrok or X Premium` alongside `Sign in with an API key`; `Esc` exits directly to editor. |
| 7–9 | Submit `/login google-vertex` → Service account flow (`my-gcp-proj`, `us-central1`, `/tmp/fake-vertex-sa.json`) | [step-7-login-vertex-methods.txt](screens/step-7-login-vertex-methods.txt), [step-8-vertex-project.txt](screens/step-8-vertex-project.txt), [step-9-vertex-saved.txt](screens/step-9-vertex-saved.txt) | `issues=[]` | Warn (`F-STORY-012-01`) — All 3 Vertex prompts work cleanly and persist `env: {GOOGLE_CLOUD_PROJECT, GOOGLE_CLOUD_LOCATION, GOOGLE_APPLICATION_CREDENTIALS}` in `auth.json`, **but** confirmation message is wiped by Welcome Card redraw. |
| 10 | Submit `/login amazon-bedrock` → AWS profile (`dev-bedrock`) | [step-10-bedrock-methods.txt](screens/step-10-bedrock-methods.txt) | `issues=[]` | Pass — Persists `env: {AWS_PROFILE: "dev-bedrock"}` in `auth.json`. |
| 11–12 | Bare `/login` → API key → verify ` · stored credential` badges → select provider → `Esc` back-nav | [step-11-login-stored-badge.txt](screens/step-11-login-stored-badge.txt), [step-12-back-nav-check.txt](screens/step-12-back-nav-check.txt) | `issues=[]` | Pass — Stored entries display ` · stored credential`, and `Esc` from the credential prompt cleanly loops back to `Select provider to log in:`. |
| 13–14 | Submit `/logout` → remove stored API-key entry (`amazon-bedrock`) | [step-13-logout-picker.txt](screens/step-13-logout-picker.txt), [step-14-logout-apikey-removed.txt](screens/step-14-logout-apikey-removed.txt) | `issues=[]` | **Fail (`F-STORY-012-01`)** — Picker lists only stored entries and deletes `amazon-bedrock` from `auth.json`, **but** `Removed stored API key for Amazon Bedrock...` is wiped by Welcome Card redraw. |
| 15 | Seed OAuth `openai` entry, relaunch, run `/logout` → select OpenAI | [step-15-logout-oauth-removed.txt](screens/step-15-logout-oauth-removed.txt) | `issues=[]` | **Fail (`F-STORY-012-01`, `F-STORY-012-02`)** — Deletes `openai` from `auth.json` (`{}`), **but** `Logged out of OpenAI` is wiped AND both the Welcome Card (`Model: ● openai/gpt-5.5`) and footer (`gpt-5.5 • medium`) still show the logged-out model as active! |
| 16 | Write corrupt `[]` to `auth.json` and run `/logout` | [step-16-logout-corrupt-auth.txt](screens/step-16-logout-corrupt-auth.txt) | `issues=['Unmatched box borders: top=[], bot=[4]']` | Warn (`F-STORY-012-04`) — Prints `Expected auth.json to contain an object`, scrolling off the top of the Welcome Card box. |

## Flow Log
- **Multi-step auth flows & back-navigation:** Cloud auth flows (Vertex, Bedrock) and bare `/login` back-navigation are clean and structured.
- **Critical UX Gaps:** Because Welcome Card redraw wipes every info/confirmation message on an empty transcript, `/logout` on empty `auth.json` appears to do literally nothing, and logging out of the sole active provider leaves stale `● openai/gpt-5.5` active in the UI with zero visual feedback.

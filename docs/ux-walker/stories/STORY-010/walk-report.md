# Walk Report — STORY-010: Fuzzy Model Search, Scoped/All Toggle, Default Saving & Empty-Models Fallback in `/model`

- **Story ID:** `STORY-010` (`TMP-02-4`)
- **Topic:** `02-provider-auth-and-models`
- **Status:** `fail` (high-severity `/model <query>` autocomplete hijack; medium visual corruption on `[Skills]` line and missing `Ctrl+U` in picker)
- **Mode:** Live PTY (`PtySession(protocol="kitty")`, multi-provider seeded `TYPO_AGENT_DIR` + clean empty `TYPO_AGENT_DIR`, `--offline`, `120x36` + `80x24`)
- **Screen Captures:** `docs/ux-walker/stories/STORY-010/screens/step-*.txt`

## Step-by-Step Verification

| Step | Action | Screen | Geometry Audit | Result |
|------|--------|--------|----------------|--------|
| 1 | Press `Ctrl+L` with `enabledModels` configured | [step-1-ctrl-l-scoped.txt](screens/step-1-ctrl-l-scoped.txt) | `issues=[]` | Pass — Opens `Select model` in `Scope: scoped   Tab switch` with `anthropic/claude-sonnet-4-5` highlighted and ` · default` badge. |
| 2 | Press `Tab` to toggle scope | [step-2-tab-all.txt](screens/step-2-tab-all.txt) | `issues=[]` | Pass — Switches to `Scope: all`, exposing all models across Anthropic, OpenAI, and OpenRouter with footer hints intact on row 36. |
| 3 | Type unmatched query `zzznotamodel` + `Enter`, then `Ctrl+U` | [step-3-no-match.txt](screens/step-3-no-match.txt) | `issues=[]` | Warn (`F-STORY-010-03`) — Displays `No matching models` and `Enter` is safely a no-op, **but** `Ctrl+U` did NOT clear `Search: zzznotamodel` (required Backspace). |
| 4 | Search `openrouter/qwen` in `Scope: all` | [step-4-search-openrouter-qwen.txt](screens/step-4-search-openrouter-qwen.txt) | `issues=[]` | Pass — Live multi-token fuzzy search across `provider/model` narrows cleanly. |
| 5 | Press `Ctrl+S` to persist global default | [step-5-ctrl-s-default.txt](screens/step-5-ctrl-s-default.txt) | `issues=[]` | Warn (`F-STORY-010-02`) — Prints `Default model: openrouter/qwen/qwen-2.5-72b-instruct`, updates footer, writes `defaultProvider`/`defaultModel` AND auto-appends `openrouter/qwen/qwen-2.5-72b-instruct` to `enabledModels` in `settings.json`, **but** leaves corrupted `[Skills] ... instabox-snapshots, lilx` remnant at top of screen. |
| 6 | Re-open `Ctrl+L` in `Scope: scoped` | [step-6-scoped-includes-new.txt](screens/step-6-scoped-includes-new.txt) | `issues=[]` | Pass — Newly defaulted OpenRouter model is sorted first with ` · default` inside `Scope: scoped`. |
| 7 | Search `gpt-5` and press `Enter` (session-only switch) | [step-7-enter-session-switch.txt](screens/step-7-enter-session-switch.txt) | `issues=[]` | Warn (`F-STORY-010-02`) — Prints `Model: gpt-5` and switches footer to `(openai) gpt-5 • minimal` without mutating `settings.json` default; same `[Skills] ... lilx` corruption. |
| 8 | Submit exact `/model anthropic/claude-sonnet-4-5` | [step-8-direct-exact-switch.txt](screens/step-8-direct-exact-switch.txt) | `issues=[]` | Pass — Skips picker and switches immediately to `anthropic/claude-sonnet-4-5`. |
| 9 | Submit pre-seeded query `/model sonnet` | [step-9-preseeded-query.txt](screens/step-9-preseeded-query.txt) | `issues=[]` | **Fail (`F-STORY-010-01`)** — Inline autocomplete hijacks `Enter` on `/model sonnet` (auto-completing `→ claude-sonnet-4-5 anthropic`) instead of opening `Select model` pre-populated with `Search: sonnet`. |
| 10 | Resize to `80x24` | [step-10-narrow-80x24.txt](screens/step-10-narrow-80x24.txt) | `issues=[]` | Pass — Welcome Card truncates long path cleanly with `…` and keeps box borders aligned. |
| 11 | Empty `TYPO_AGENT_DIR`: submit `/model` (and `Ctrl+L`) | [step-11-empty-fallback-hub.txt](screens/step-11-empty-fallback-hub.txt) | `issues=[]` | Pass — Both `/model` and `Ctrl+L` automatically launch **Provider & Model Setup** hub instead of hitting a dead end. |
| 12 | Press `Esc` from auto-launched hub | [step-12-empty-fallback-cancelled.txt](screens/step-12-empty-fallback-cancelled.txt) | `issues=[]` | Warn (`F-STORY-010-02`) — Displays `No models available. Run /setup or /provider to add an API key or custom provider.`, with same `[Skills] ... lilx` visual artifact. |

## Flow Log
- **Core `Ctrl+L` → `Tab` → search → `Ctrl+S` / `Enter` flow:** Fast, smooth, and accurately keeps `enabledModels` synchronized.
- **Friction:** `/model sonnet` pre-seeded search is unreachable without first dismissing autocomplete via `Esc`; `Ctrl+U` unexpectedly fails to clear `Search:` inside `Select model`; returning from the picker to an empty transcript corrupts the wrapped `[Skills]` line.

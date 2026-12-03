# Walk Report — STORY-009: Adding a Newly Released Model via the Add Model Wizard

- **Story ID:** `STORY-009` (`TMP-02-3`)
- **Topic:** `02-provider-auth-and-models`
- **Status:** `fail` (critical/high-severity primary entry bug: `/model add` + `Enter` is hijacked by inline fuzzy model autocomplete!)
- **Mode:** Live PTY (`PtySession(protocol="kitty")`, isolated `TYPO_AGENT_DIR` seeded with Anthropic API key + `my-ollama` custom provider, `--offline`)
- **Screen Captures:** `docs/ux-walker/stories/STORY-009/screens/step-*.txt`

## Step-by-Step Verification

| Step | Action | Screen | Geometry Audit | Result |
|------|--------|--------|----------------|--------|
| 0 | Submit primary documented command `/model add` + `Enter` | *(observed in live PTY before/after Enter)* | n/a | **Fail (`F-STORY-009-01`)** — Typing `/model add` opens inline fuzzy model autocomplete (`→ claude-opus-5 anthropic`); pressing `Enter` accepts the autocomplete suggestion and silently switches to `anthropic/claude-opus-5` instead of opening the Add Model wizard! Reached the wizard via fallback alias `/provider model`. |
| 1 | Open Add Model wizard via `/provider model` | [step-1-select-provider.txt](screens/step-1-select-provider.txt) | `issues=[]` | Pass — Active provider pinned first as `Anthropic (anthropic) · active`, followed by popular and custom (`my-ollama`) providers. |
| 2–4 | Select Anthropic → `claude-sonnet-5-preview` → `Claude Sonnet 5 Preview` → Context window prompt | [step-2-model-id.txt](screens/step-2-model-id.txt), [step-3-display-name.txt](screens/step-3-display-name.txt), [step-4-context-window.txt](screens/step-4-context-window.txt) | `issues=[]` | Pass — Clear titles, subtitles, and default placeholders (`model-id`, reuse ID, `200000`). |
| 5 | Enter invalid context window `1M` | [step-5-invalid-context.txt](screens/step-5-invalid-context.txt) | `issues=[]` | **Fail (`F-STORY-009-02`)** — Leaves `models.json` unchanged and prints `Context window must be a positive integer`, **but** aborts the entire 3-step wizard back to a cleared main screen, forcing the user to re-select provider and re-enter Model ID and Display Name. |
| 6 | Re-run wizard with `1,000,000` | [step-6-added-success.txt](screens/step-6-added-success.txt) | `issues=[]` | **Fail (`F-STORY-009-03`)** — Correctly writes `contextWindow: 1000000`, `maxTokens: 16384`, `name: "Claude Sonnet 5 Preview"` to `models.json`, updates `settings.json`, and activates `anthropic/claude-sonnet-5-preview` (`0.0%/1.0M (auto)`), **but** the `✓ Added model...` confirmation is instantaneously wiped by Welcome Card redraw. |
| 7 | Verify newly added model in `/model` (`Ctrl+L`) | [step-7-verify-in-model-picker.txt](screens/step-7-verify-in-model-picker.txt) | `issues=[]` | Pass — `anthropic/claude-sonnet-5-preview  Claude Sonnet 5 Preview · default` immediately searchable. |
| 8 | Fast-entry add `llama3.3:70b` (blank name & ctx) to custom provider `my-ollama` | [step-8-custom-provider-fast-add.txt](screens/step-8-custom-provider-fast-add.txt) | `issues=[]` | Pass — Appends `{id:"llama3.3:70b", name:"llama3.3:70b", contextWindow:200000, maxTokens:16384}` to `my-ollama.models` without disturbing `baseUrl` or `api`, switches footer to `0.0%/200k (auto) (my-ollama) llama3.3:70b`. |
| 9 | Add `gpt-99-preview` to unauthenticated `openai` | [step-9-no-creds-warning.txt](screens/step-9-no-creds-warning.txt) | `issues=[]` | **Fail (`F-STORY-009-03`)** — Saves `gpt-99-preview` to `models.json` and keeps `my-ollama/llama3.3:70b` active, **but** the critical warning `Add an API key with /provider key to use it.` is instantaneously erased by Welcome Card redraw! |
| 10 | Re-add duplicate `llama3.3:70b` to `my-ollama` | [step-10-duplicate-model.txt](screens/step-10-duplicate-model.txt) | `issues=[]` | Pass — `models.json` contains no duplicate entry (`my-ollama.models` length remains 2). |

## Flow Log
- **Catalog Ideal Path:** `/model add` `Enter` → `Enter` → Model ID → Display Name → Context Window.
- **Actual Friction:** Primary entry `/model add` `Enter` **completely failed** due to inline autocomplete hijacking `Enter` to select `claude-opus-5`! Required detour to `/provider model`, plus full wizard restart after `1M` validation error.

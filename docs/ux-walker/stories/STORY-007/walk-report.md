# Walk Report — STORY-007: First-Time API Key Setup via `/provider` & `/setup` Hub

- **Story ID:** `STORY-007` (`TMP-02-1`)
- **Topic:** `02-provider-auth-and-models`
- **Status:** `fail` (high-severity UX feedback defect: confirmation toast erased on Welcome Card redraw)
- **Mode:** Live PTY (`PtySession(protocol="kitty")`, isolated `TYPO_AGENT_DIR`, `--offline`, `120x36` + `80x24` responsive check)
- **Screen Captures:** `docs/ux-walker/stories/STORY-007/screens/step-*.txt`

## Step-by-Step Verification

| Step | Action | Screen | Geometry Audit | Result |
|------|--------|--------|----------------|--------|
| 1 | Launch fresh `typo --offline` with empty `TYPO_AGENT_DIR` | [step-1-welcome.txt](screens/step-1-welcome.txt) | `issues=[]` | Pass — Welcome Card renders `Model: not set — run /provider or /login`; right footer renders `no-model`. |
| 2 | Submit `/provider` | [step-2-provider-hub.txt](screens/step-2-provider-hub.txt) | `issues=[]` | Pass — Opens **Provider & Model Setup** with all 4 documented options. |
| 3 | Press `Esc` to cancel | [step-3-esc-cancel.txt](screens/step-3-esc-cancel.txt) | `issues=[]` | Pass — Returns cleanly to Welcome Card; `auth.json` remains `{}` (unmodified). |
| 4 | Submit alias `/setup` | [step-4-setup-alias.txt](screens/step-4-setup-alias.txt) | `issues=[]` | Pass — Opens identical 4-option hub. |
| 5 | Select option 1 (`Add API key`) | [step-5-provider-picker.txt](screens/step-5-provider-picker.txt) | `issues=[]` | Pass — Popular-first ordering (`Anthropic`, `OpenAI`, `OpenRouter`, `Google`, `xAI`, `Mistral`, `Groq`, `DeepSeek`, `Fireworks`, `Together`, `GitHub Copilot`, then alphabetical). |
| 6 | Type `anth` to filter | [step-6-filter-anth.txt](screens/step-6-filter-anth.txt) | `issues=[]` | Pass — Narrows live to `Anthropic (anthropic)`. |
| 7 | Press `Enter` to open masked dialog | [step-7-key-dialog.txt](screens/step-7-key-dialog.txt) | `issues=[]` | Warn (`F-STORY-007-03`) — Shows `Saved securely to <TYPO_AGENT_DIR>/auth.json`, placeholder `sk-...`, `›`, `Enter save   Esc cancel`; title duplicates provider name (`Anthropic — Enter Anthropic API key`). |
| 8 | Press `Enter` on blank input | [step-8-blank-error.txt](screens/step-8-blank-error.txt) | `issues=[]` | Pass — Stays open and displays inline error `Please enter a value, or press Esc to cancel.`. |
| 9–11 | Type key, clear with `Ctrl+U`, bracketed-paste synthetic key | [step-9-masked-typed.txt](screens/step-9-masked-typed.txt), [step-10-after-ctrl-u.txt](screens/step-10-after-ctrl-u.txt), [step-11-masked-pasted.txt](screens/step-11-masked-pasted.txt) | `issues=[]` | Pass — All characters masked as `•` with zero plaintext leakage (`plaintext_leaked_on_type=false`, `plaintext_leaked_on_paste=false`); `Ctrl+U` resets to placeholder. |
| 12 | Press `Enter` to save | [step-12-saved-active.txt](screens/step-12-saved-active.txt) | `issues=[]` | **Fail (`F-STORY-007-01`, `F-STORY-007-02`)** — `auth.json` (`{"anthropic":{"type":"api_key","key":"..."}}`) and `settings.json` (`defaultProvider: "anthropic"`, `defaultModel: "claude-opus-4-8"`) are written and Welcome Card updates to `● anthropic/claude-opus-4-8`, **but** the `✓ Saved API key...` confirmation message is immediately erased by a full-screen Welcome Card redraw (`\x1b[H\x1b[2J`), and footer shows `claude-opus-4-8 • thinking off` instead of `medium`. |
| 13 | Submit `/provider key` shortcut | [step-13-saved-key-badge.txt](screens/step-13-saved-key-badge.txt) | `issues=[]` | Pass — Skips hub and displays `Anthropic (anthropic) · ✓ saved key`. |
| 14 | Submit `/provider anthropic` shortcut | [step-14-provider-anthropic.txt](screens/step-14-provider-anthropic.txt) | `issues=[]` | Pass — Delegates directly to `Select authentication method:`. |
| 15 | Resize to `80x24` and open `/provider` | [step-15-narrow-80x24.txt](screens/step-15-narrow-80x24.txt) | `issues=[]` | Pass — All 4 hub items and footer hints fit cleanly without wrapping or clipping. |
| 16 | Relaunch `typo --offline` in same `TYPO_AGENT_DIR` | [step-16-relaunch-persisted.txt](screens/step-16-relaunch-persisted.txt) | `issues=[]` | Warn (`F-STORY-007-02`) — Starts directly on `anthropic/claude-opus-4-8`, now with footer `claude-opus-4-8 • medium` (inconsistent with `thinking off` immediately after setup). |

## UX Audit Summary
- **Simplicity:** Pass (minor `Search:` prompt over 4 fixed hub items).
- **Progressive Disclosure:** Pass.
- **Layout & Visual Correctness:** Pass at `120x36` and `80x24`.
- **Happy Path Clarity:** **Fail** — success banner is emitted and instantaneously wiped by Welcome Card redraw on an empty transcript.
- **Consistency:** **Warn** — post-setup model activation defaults to `thinking off`, whereas relaunch with identical settings activates `medium`.

## Flow Log
- **Catalog Ideal Path:** `/provider` `Enter` → `Enter` → `anth` `Enter` → paste key `Enter` (4 interactions).
- **Actual Steps Needed:** Exact 4 interactions succeeded cleanly; zero detours. Friction was purely post-submit feedback disappearance and thinking-level mismatch.

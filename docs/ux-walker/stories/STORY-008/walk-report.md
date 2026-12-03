# Walk Report — STORY-008: Adding a Local/Self-Hosted Custom Provider with the 5-Step Wizard

- **Story ID:** `STORY-008` (`TMP-02-2`)
- **Topic:** `02-provider-auth-and-models`
- **Status:** `fail` (high-severity validation & feedback defects: invalid URL aborts entire wizard; completion toast wiped by Welcome Card redraw)
- **Mode:** Live PTY (`PtySession(protocol="kitty")`, isolated `TYPO_AGENT_DIR`, `--offline`, plus live `MockOpenAIServer` end-to-end turn)
- **Screen Captures:** `docs/ux-walker/stories/STORY-008/screens/step-*.txt`

## Step-by-Step Verification

| Step | Action | Screen | Geometry Audit | Result |
|------|--------|--------|----------------|--------|
| 1 | Submit `/provider custom` | [step-1-wizard-step1.txt](screens/step-1-wizard-step1.txt) | `issues=[]` | Pass — Opens `Custom provider — Step 1/5: Provider ID` with placeholder `ollama`. |
| 2 | Press `Enter` on blank Step 1 | [step-2-step1-blank-error.txt](screens/step-2-step1-blank-error.txt) | `issues=[]` | Pass — Inline error `Please enter a value, or press Esc to cancel.` stays in Step 1/5. |
| 3 | Enter `My Proxy!` → Step 2/5 | [step-3-sanitized-step2.txt](screens/step-3-sanitized-step2.txt) | `issues=[]` | Warn (`F-STORY-008-03`) — Sanitized to `my-proxy-` (retains trailing hyphen); placeholder defaults to `https://api.example.com/v1`. |
| 4 | Enter invalid URL `localhost:11434/v1` | [step-4-invalid-url-error.txt](screens/step-4-invalid-url-error.txt) | `issues=[]` | **Fail (`F-STORY-008-01`)** — Prints `Base URL must start with http:// or https://` and leaves `models.json` unwritten, **but** aborts the entire 5-step wizard back to main screen (and wipes Welcome Card) instead of keeping the user in Step 2/5. |
| 5 | Re-enter with ID `lmstudio` + `Esc` | [step-5-lmstudio-placeholder.txt](screens/step-5-lmstudio-placeholder.txt) | `issues=[]` | Pass — Smart placeholder `http://localhost:1234/v1`; `Esc` cancels cleanly. |
| 6–9 | Walk `ollama` → blank URL → `openai-completions` → blank API key → `qwen3:32b` | [step-6-ollama-step2.txt](screens/step-6-ollama-step2.txt) .. [step-9-step5-modelid.txt](screens/step-9-step5-modelid.txt) | `issues=[]` | Pass — Smart placeholder `http://localhost:11434/v1`, clean 3-protocol selector, optional key prompt, and model ID prompt. |
| 10 | Finish `ollama` wizard | [step-10-ollama-complete.txt](screens/step-10-ollama-complete.txt) | `issues=[]` | **Fail (`F-STORY-008-02`)** — `models.json` (`apiKey: "local"`, `qwen3:32b`, `128000`/`16384`) and `settings.json` written and Welcome Card/footer updated to `ollama/qwen3:32b`, **but** `✓ Added custom provider "ollama"...` confirmation is erased immediately by Welcome Card redraw. |
| 10b | Mid-wizard `Esc` at Step 5/5 after entering key in Step 4/5 | *(verified via filesystem)* | n/a | Pass — Neither `models.json` nor `auth.json` modified. |
| 10c | Re-run `/provider custom` on existing `ollama` with same model ID | *(verified via filesystem)* | n/a | Pass — Updated `baseUrl`, preserved existing `apiKey`, and avoided duplicate model entry. |
| 11–12 | Add `Local Mock!` pointing to `MockOpenAIServer`, `openai-completions`, blank key, `mock-qwen` + send live prompt `"Hello custom provider test"` | [step-11-mock-provider-added.txt](screens/step-11-mock-provider-added.txt), [step-12-live-prompt-reply.txt](screens/step-12-live-prompt-reply.txt) | *Note: `` on row 4 in step-12 is PTY chunk-split UTF-8 in harness decoder, not a Typo layout defect* | Pass — `MockOpenAIServer` received `POST /v1/chat/completions` (`model: "mock-qwen"`, `Authorization: Bearer local`) and Typo streamed and rendered the reply + token usage `↑42 ↓12 0.0%/128k (auto)`. |
| 13 | Add authenticated `corp-proxy` (`openai-responses` + secret key in Step 4/5) | [step-13-corp-proxy.txt](screens/step-13-corp-proxy.txt) | `issues=[]` | Pass — Secret saved to `auth.json` (`corp-proxy`), NOT into `models.json`, and active model switched to `corp-proxy/corp-model-1`. |

## UX Audit Summary
- **Progressive Disclosure:** Pass — 5 crisp single-field steps with smart defaults for `ollama` and `lmstudio`.
- **Error Handling & Edge Cases:** **Fail** — Step 2/5 invalid URL aborts the entire wizard instead of validating inline like Step 1/5.
- **Happy Path Clarity:** **Fail** — completion confirmation vanishes immediately on Welcome Card redraw.
- **Flow Economy:** **Warn** — aborting on URL typo forces re-running `/provider custom` and re-entering Step 1/5.

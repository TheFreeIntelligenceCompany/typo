# Walk Report — STORY-013: Headless Model Discovery, CLI Run Overrides & `typo auth` Automation Subcommands

- **Story ID:** `STORY-013` (`TMP-02-7`)
- **Topic:** `02-provider-auth-and-models`
- **Status:** `warn` (all core CLI flags, `--list-models`, `-p` overrides, `--no-refresh` security, and `typo auth` exit codes `0`/`1`/`2` pass; 1 medium inconsistency on custom `models.json` inline `apiKey` resolution + 1 low first-run settings stamp note)
- **Mode:** Headless CLI + `MockOpenAIServer` + interactive PTY `--models` check (isolated temp `TYPO_AGENT_DIR` fixtures)
- **Screen Captures:** `docs/ux-walker/stories/STORY-013/screens/step-*.txt`

## Step-by-Step Verification

| Step | Command / Scenario | Capture | Result |
|------|--------------------|---------|--------|
| 1 | `typo --list-models` on empty `TYPO_AGENT_DIR` | [step-1-list-models-empty.txt](screens/step-1-list-models-empty.txt) | Pass — Exit `0`; prints actionable `No models available. Use /login or /provider (or /setup) to add a provider, API key, or custom model.`. |
| 2 | `typo --list-models`, `typo --list-models sonnet`, `typo --list-models zzznomatch` | [step-2-list-models-filtered.txt](screens/step-2-list-models-filtered.txt) | Pass — Exit `0`; clean column-aligned table (`provider`, `model`, `context`, `max-out`, `thinking`, `images`) sorted by provider/model; unmatched prints `No models matching "zzznomatch"`. |
| 3 | `typo auth check` matrix (`--json`, plain, `--credentials`, `--model`, missing, unknown, no selector, malformed `auth.json`, `--no-refresh` with `!command` shell key) | [step-3-auth-check.txt](screens/step-3-auth-check.txt) | Pass — Exact JSON schemas & exit codes: `0` (`ready`), `1` (`credentials_not_configured`, `provider_not_found`), `2` (missing selector, `invalid_state` on malformed `auth.json`). `--no-refresh --credentials --json` returned `!touch ... && echo SECRET` verbatim and **did NOT execute the shell command** (`sentinel_exists=false`). |
| 4 | `typo auth print-api-key` & `print-bearer-token` matrix | [step-4-auth-print.txt](screens/step-4-auth-print.txt) | Warn (`F-STORY-013-01`) — `--provider`, `--model`, missing selector (exit `1`), OAuth/API-key type mismatches (exit `1`), `--json` mismatch (exit `1`), `--min-expiry 45m` (exit `0`), invalid `--min-expiry 30x` (exit `1`), and ambiguous `--model` with `auth.json` entries (exit `1`, `Multiple configured providers matched`) all pass. **However**, when two custom providers in `models.json` use inline `apiKey` (without `auth.json` entries), `typo --list-models` lists both yet `typo auth print-api-key --model shared-model` misleadingly reports `Model "shared-model" not found. Use --list-models to see available models.`. |
| 5 | `typo -p --provider mock --model mock-model --thinking high --api-key sk-ci-override-999 "Summarize CI output"` + `--thinking bogus` | [step-5-oneshot-overrides.txt](screens/step-5-oneshot-overrides.txt) | Pass — Exit `0`, streamed reply printed to stdout, `MockOpenAIServer` received `Authorization: Bearer sk-ci-override-999` and `model: "mock-model"`, `auth.json` completely untouched; `--thinking bogus` prints `Warning: Invalid thinking level "bogus"...` to stderr and continues cleanly (exit `0`). |
| 6 | Interactive `typo --offline --models "anthropic/claude-sonnet-4-5,mock/mock-model"` | [step-6-cli-models-scope.txt](screens/step-6-cli-models-scope.txt) | Pass (minor note `F-STORY-013-02`) — `Ctrl+L` shows `Scope: scoped` with exact 2 requested models; `enabledModels` is NOT written to `settings.json` (only `lastChangelogVersion: "1.0.0"` is stamped on first run). |

## Flow Log
- **CI/Automation ergonomics:** Deterministic exit codes (`0`/`1`/`2`), clean stdout/stderr separation, non-mutating `--api-key`, and safe `--no-refresh` make `typo auth` strong for CI pipelines.
- **Friction:** `typo auth print-api-key --model <id>` ignores inline `models.json` `apiKey` credentials while pointing the user to `--list-models` where the model IS listed.

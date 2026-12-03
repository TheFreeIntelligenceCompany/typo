# Walk Report — STORY-037 (`TMP-07-1`): Local Package Lifecycle via CLI

- **Story ID:** `STORY-037` (`TMP-07-1`)
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo` (`0.1.0`)
- **Walk Mode:** Automated CLI (isolated `TYPO_AGENT_DIR`, `TYPO_OFFLINE=1`)
- **Outcome:** **PASS WITH FINDINGS** (1 high, 1 medium, 2 low)

## Flow Log & Step Verification

| Step | Command / Action | Expected | Observed | Result | Evidence |
|---|---|---|---|---|---|
| 1 | `typo list` (empty) | `No packages installed.`, exit `0` | Exact match, exit `0` | Pass | [step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-1.txt) |
| 2 | `typo install ./local-pkg` | `Installing ./local-pkg...` → `Installed ./local-pkg`, recorded in `settings.json` | Exit `0`, recorded under `packages` (as deep `../../../../../../../private/var/...` relative path) | Warn (`F-037-02`) | [step-2.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-2.txt) |
| 3 | `typo list` (after install) | `User packages:` header, source entry, resolved filesystem path underneath | Printed `User packages:`, relative source entry, and resolved absolute path underneath | Pass | [step-3.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-3.txt) |
| 4 | `typo update --all --self` | Non-zero exit with conflict message + `Usage:` | Exit `1`, exact conflict error and `Usage: typo update ...` | Pass | [step-4.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-4.txt) |
| 5–6 | `typo update --models ./local-pkg` & `--extension ./local-pkg --extensions` | Both fail fast with specific conflict diagnostics | Both exited `1` with exact conflict diagnostics | Pass | [step-5.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-5.txt), [step-6.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-6.txt) |
| 7–10 | `typo update --extension ./local-pkg` (offline) + missing/dup/unknown edge cases | Offline single-pkg update prints `Updated ./local-pkg` (exit `0`); edge cases fail fast | All 4 matched spec verbatim | Pass | [step-7.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-7.txt) – [step-10.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-10.txt) |
| 11–14 | `typo remove ./local-pkg`, `typo list`, re-install + `typo uninstall ./local-pkg` | Clean removal from `settings.json`, `No packages installed.`, `uninstall` alias identical | Exact match; `packages` became `[]` | Pass | [step-11.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-11.txt) – [step-14.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-14.txt) |
| 15–16 | Untrusted `typo install ./local-pkg -l` vs `typo remove ./local-pkg -l` | Both blocked in untrusted workspace without `--approve` | **`install ./local-pkg -l` (and `-l ./local-pkg`) SUCCEEDED (exit `0`) and created `.pi/settings.json`**, while `remove -l` right after failed with `Project is not trusted.` (`install -l --no-approve` did block) | **Fail (`F-037-01`)** | [step-15.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-15.txt), [step-16.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-16.txt) |
| 17–18 | `typo install ./local-pkg -l --approve` + `typo list --approve` | Writes `.pi/settings.json` (`../local-pkg`) and displays `Project packages:` | Exact match | Pass | [step-17.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-17.txt), [step-18.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-18.txt) |
| 19–24 | Missing source args, error prefix parity, filtered package `(filtered)`, bare `typo update` notice | Clear diagnostics and `(filtered)` tag | `remove` omits `Error:` prefix while `install`/`update` include it (`F-037-03`); unresolved filtered pkg omits path/warning (`F-037-04`); bare `typo update` prints `Extensions are skipped...` | Warn | [step-19.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-19.txt) – [step-24.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/screens/step-24.txt) |

## Rubric Summary

| Criterion | Score | Notes |
|---|---|---|
| Simplicity / Happy Path Clarity | `pass` | Core install/list/update/remove verbs are crisp and predictable. |
| Error Handling & Edge Cases | `fail` | `F-037-01`: Untrusted `install -l` bypasses trust check when `.pi/` does not yet exist, then `remove -l` immediately blocks undoing it. |
| Visual Consistency & Rhythm | `warn` | `F-037-02` (7-level `../` path stored in global settings), `F-037-03` (mixed `Error:` / `error:` / bare error prefixes). |
| Progressive Disclosure | `warn` | `F-037-04`: Unresolved filtered package in `typo list` silently omits resolved path. |
| Flow Economy | `pass` | Single-command lifecycle with fast offline flag conflict validation. |

## Findings
See [findings.json](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-037/findings.json): `F-037-01` (high), `F-037-02` (medium), `F-037-03` (low), `F-037-04` (low).

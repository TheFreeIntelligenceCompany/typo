# Walk Report — STORY-046: Headless CLI Utility Flags, Argument Parsing & Offline Sandbox Execution

- **Story ID:** `STORY-046` (`TMP-08-4`)
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Overall Result:** `WARN` (All utility flags, `--` sentinel, strict diagnostics, `--thinking` warning, and offline env propagation work accurately; 1 low-severity spec/behavior discrepancy on unrecognized long flags)

## Step-by-Step Verification

| Step | Scenario | Exit Code | Result | Capture |
|------|----------|-----------|--------|---------|
| 1 | `-v` and `--version` | `0` / `0` | Pass — both print `0.1.0\n` to `stdout`, empty `stderr` | [step-1.txt](screens/step-1.txt) |
| 2 | `-h` and `--help` | `0` / `0` | Pass — identical 4,124-byte help reference including `Output`, `Models`, `Sessions`, `Tools and instructions`, `Examples` | [step-2.txt](screens/step-2.txt) |
| 3 | `--` option-parsing sentinel & `--custom-flag=val` with `--no-extensions` | `0` / `1` | Warn — `-- --not-a-flag -x "keep literal"` passes all 3 tokens as literal turns; `--custom-flag=val` fails with `Error: Unknown option: --custom-flag` | [step-3.txt](screens/step-3.txt) |
| 4 | Unknown `-x`, missing/invalid `--name`/`--mode`/`--tui-mode`/`--use-theme`, flag-after-flag (`--mode --offline`), `--thinking turbo -v`, multi-diagnostic ordering (`--thinking bogus -x --mode`) | `1` (or `0` for `--thinking turbo -v`) | Pass — every error message, warning, left-to-right ordering, and exit code matched expected behavior verbatim | [step-4.txt](screens/step-4.txt) |
| 5 | `--offline`, `TYPO_OFFLINE=1`, `PI_OFFLINE=1` child env propagation | `0` / `0` / `0` | Pass — all three propagate `PI_OFFLINE=1` and `PI_SKIP_VERSION_CHECK=1` to child `bash` tools (`ENV_REPORT: OFFLINE=1 SKIP=1`) | [step-5.txt](screens/step-5.txt) |
| 6 | Follow-up: verify `--` sentinel request count (3) and `--custom-flag=val` without `--no-extensions` | `0` / `1` | Warn — `--` sentinel confirmed 3 sequential turns; `--custom-flag=val` without `--no-extensions` still fails with `Error: Unknown option: --custom-flag` (`F-STORY-046-01`) | [step-6.txt](screens/step-6.txt) |

## Rubric Assessment

- **Simplicity & Clarity:** `pass` — `--help` output is cleanly sectioned, concise, and scannable; `-v` is minimal and script-friendly.
- **Error Handling & Edge Cases:** `warn` — All explicit flag errors and left-to-right diagnostic ordering are crisp and accurate; note discrepancy vs UX path doc on unrecognized `--custom-flag=val` passthrough (`F-STORY-046-01`).

## Findings

- **F-STORY-046-01 (Low):** Unrecognized long flags like `--custom-flag=val` are rejected with `Error: Unknown option: --custom-flag` (exit `1`) when no loaded extension registers that flag, contradicting the `TMP-08-4` alternate-path expectation of silent `unknown_flags` passthrough.

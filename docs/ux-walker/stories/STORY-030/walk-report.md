# Walk Report — STORY-030 (`TMP-05-4`)

- **Story:** Environment Variable Isolation & Precedence (`TYPO_AGENT_DIR`, `TYPO_SESSION_DIR`, `TYPO_OFFLINE`)
- **Topic:** `05-settings-trust-and-configuration`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Mode:** Kitty-protocol PTY (`120x36` & `140x36`) with isolated temp directories and `MockOpenAIServer`
- **Overall Result:** **PASS (with 2 findings: 1 medium, 1 low)**

## Step-by-Step Screen & Env Audit

1. **Agent Dir Precedence (`screens/step-01.txt`, `screens/step-02.txt`, `screens/step-03.txt`)**:
   - `TYPO_AGENT_DIR=agent-typo` + `PI_CODING_AGENT_DIR=agent-pi` → `/settings` shows `Editor padding    3` (`step-01.txt`), confirming `TYPO_AGENT_DIR` takes strict precedence.
   - `TYPO_AGENT_DIR=""` + `PI_CODING_AGENT_DIR=agent-pi` (without `TYPO_SKIP_ONBOARDING`) → skips first-run Color Mode Picker (`step-02.txt`) and loads `Editor padding    1` from `agent-pi` (`step-03.txt`).
   - `geometry_audit()`: **clean**.
2. **Session Dir Precedence (`screens/step-04.txt`, `screens/step-05.txt`, `screens/step-06.txt`, `screens/step-07.txt`)**:
   - `TYPO_SESSION_DIR` + `PI_CODING_AGENT_SESSION_DIR` → `/session` `File:` starts with `<sessions-typo>/` (`step-04.txt`).
   - `--session-dir <sessions-cli>` + `TYPO_SESSION_DIR` → `/session` `File:` starts with `<sessions-cli>/` (`step-05.txt`).
   - `PI_CODING_AGENT_SESSION_DIR` alone → `/session` `File:` starts with `<sessions-pi>/` (`step-06.txt`).
   - `settings.json` `"sessionDir"` (with no env/CLI flag) → `/session` `File:` starts with `<sessions-settings>/`.
   - `--no-session` alongside `TYPO_SESSION_DIR` → `/session` reports `File: In-memory` (`step-07.txt`).
   - `geometry_audit()`: **clean**, **but visual inspection of `step-04/05/06.txt` caught a rendering defect**: because autowrap is disabled when printing `/session`, long `File:` paths past column 140 overwrite the final column cell with the trailing character `l` of `.jsonl` (e.g., `...2026-11-28T21-55-26-648Z_01a22427-ef38-l`).
3. **Offline Mode & Child-Process Env Propagation (`screens/step-08.txt`)**:
   - `TYPO_OFFLINE=1`: `!!env | grep -E '^(AI_AGENT|PI_CODING_AGENT|PI_OFFLINE|PI_SKIP_VERSION_CHECK)=' | sort` outputs exact expected values: `AI_AGENT=pi`, `PI_CODING_AGENT=true`, `PI_OFFLINE=1`, `PI_SKIP_VERSION_CHECK=1`.
   - `TYPO_OFFLINE=true` and `PI_OFFLINE=yes`: both propagate identical offline flags (`PI_OFFLINE=1`, `PI_SKIP_VERSION_CHECK=1`).
   - `TYPO_OFFLINE=0`: does NOT set `PI_OFFLINE` or `PI_SKIP_VERSION_CHECK` (only `AI_AGENT=pi`, `PI_CODING_AGENT=true`).
   - `geometry_audit()`: **clean**.
4. **Edge Cases (`screens/step-09.txt`)**:
   - `TYPO_AGENT_DIR="file://<agent-proxy>"` normalized cleanly without creating a literal `file:` directory and loaded `Editor padding    2` (`step-09.txt`).
   - `httpProxy` in `settings.json` injected `HTTP_PROXY` and `HTTPS_PROXY` into child shell commands when unset, and respected an explicit shell `HTTP_PROXY=http://explicit.proxy:9999` without overwriting it. Minor observation: lowercase `http_proxy`/`https_proxy` were not injected into `!!env`.

## Flow Log

- **Steps specified vs. actual:** Every precedence rule, fallback, and child-env propagation check passed on first attempt.
- **Hesitations / Friction:**
  - Trying to read the full session file path from `/session` in `step-04/05/06.txt` failed because the right margin garbled the filename ending (`-ef38-l`) instead of wrapping.

# Walk Report — STORY-029 (`TMP-05-3`)

- **Story:** Project Trust Lifecycle: Startup Prompt, `/trust`, CLI Overrides, and Untrusted `-l` Gating
- **Topic:** `05-settings-trust-and-configuration`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Mode:** Kitty-protocol PTY (`120x36`) + CLI subprocesses (isolated `TYPO_AGENT_DIR`, temp `org/repo`, `org/repo-b`, symlink `repo-link`, and `clean-dir`)
- **Overall Result:** **PASS (with 2 findings: 2 medium)**

## Step-by-Step Screen & CLI Audit

1. **Untrusted `-l` CLI Gating (CLI subprocesses)** — All 4 commands behaved exactly as specified:
   - `typo install ./dummy-pkg -l --no-approve` → exit `1`, stderr: `Project is not trusted. Use --approve to modify local package config.`
   - `typo remove ./dummy-pkg -l --no-approve` → exit `1`, stderr: `Project is not trusted. Use --approve to modify local package config.`
   - `typo config -l --no-approve` → exit `1`, stderr: `Project is not trusted. Use --approve to modify local resource config.`
   - `typo mcp add demo -l -- echo ok` → exit `0`, created `.pi/mcp.json`, stdout warned: `The project is not trusted, so <path>/.pi/mcp.json is ignored until you start typo in the project and trust it.`
2. **Startup Trust Prompt & `Esc` Alternate (`screens/step-01.txt`, `screens/step-02.txt`)** — Displays `Trust project folder?`, canonicalized path, explanatory subtitle, and all 5 options (`Trust`, `Trust parent folder (<parent>)`, `Trust (this session only)`, `Do not trust`, `Do not trust (this session only)`). Pressing `Esc` starts untrusted (`Editor padding = 0`) without creating `trust.json`.
   - `geometry_audit()`: **clean**.
3. **Startup Trust Prompt → `Trust (this session only)` (`screens/step-03.txt`, `screens/step-04.txt`)** — Loads `.pi/settings.json` (`Editor padding = 3`) for the session while leaving `trust.json` absent.
   - `geometry_audit()`: **clean**.
4. **Relaunch → `Do not trust` (`screens/step-05.txt`, `screens/step-06.txt`)** — Re-prompts on relaunch as expected; selecting `Do not trust` persists `{"<canonical>/org/repo": false}` in `trust.json` and ignores `.pi/settings.json` (`Editor padding = 0`). Subsequent `typo config -l` and `typo install ./dummy -l` fail immediately (exit `1`) without prompting. Launching via symlink `repo-link` canonicalizes path, skips prompting, and remains untrusted (`Editor padding = 0`).
   - `geometry_audit()`: **clean**.
5. **CLI Overrides (`--approve` / `--no-approve`) (`screens/step-07.txt`)** — `typo --approve` skips prompt, loads `.pi/settings.json` (`Editor padding = 3`), and leaves `trust.json` unchanged (`false`). `typo config -l --approve` bypasses untrusted error and opens `Project Local Resources`.
   - `geometry_audit()`: **clean**.
6. **In-Session `/trust` & Parent Folder Inheritance (`screens/step-08.txt`, `screens/step-09.txt`)** — `/trust` displays `Project trust`, `Saved decision: untrusted (<canonical>/org/repo)`, `Current session: untrusted`, and only the 3 persistent choices with `✓` beside `Do not trust`. Pressing `Esc` cancels cleanly without saving. Selecting `Trust parent folder (<canonical>/org)` prints `Saved trust decision: trusted. Restart typo for this to take effect.`, removes child `<canonical>/org/repo` from `trust.json`, and writes `<canonical>/org: true`.
   - `geometry_audit()`: **clean**, **but visual inspection of `step-09.txt` shows fullscreen layout collapse**: the Welcome Card vanished and the editor jumped to rows 1–5 with 30 blank rows below.
7. **Sibling Inheritance & `--no-approve` (`screens/step-10.txt`, `screens/step-11.txt`, `screens/step-12.txt`)** — Launching in `org/repo-b` skips startup trust prompt and loads `.pi/settings.json` (`Editor padding = 2`). Opening `/trust` shows `Current session: trusted` and `→ ✓ Trust parent folder (...)`, **but visual inspection caught hard clipping of the `Saved decision:` line at column 120** (`...typo-story-029-ha1ho7bd` with `/org)` cut off completely!). Launching with `--no-approve` overrides inherited trust for that run (`Editor padding = 0`, `Current session: untrusted`) without mutating `trust.json`.
   - `geometry_audit()`: **clean** (clipping caught by screen inspection).
8. **Alternate & Edge Checks** — Clean workspace (no `.pi/`) skips trust prompt; non-interactive `-p hello` in an untrusted project completes (exit `0`) without blocking; `defaultProjectTrust: "always"` skips prompt and loads `.pi/settings.json` (`Editor padding = 3`).

## Flow Log

- **Steps specified vs. actual:** All 12 story steps + 4 edge/alternate checks succeeded on first attempt. Security gating, canonicalization, and ancestor inheritance are rock solid.
- **Hesitations / Friction:**
  - In `step-11.txt`/`step-12.txt`, truncating `Saved decision: trusted (inherited from ...)` at column 120 hid the actual inherited folder name (`/org)`), forcing the user to read the option below to figure out which ancestor granted trust.
  - After saving in `/trust` (`step-09.txt`), the sudden collapse of the fullscreen viewport to rows 0–5 feels jarring.

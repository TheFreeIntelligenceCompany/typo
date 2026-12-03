# Walk Report — STORY-052 (`TMP-09-5`)

**Title:** Zero-Config Recovery, Dead-End Prevention & Offline Mode Constraints
**Topic:** `09-terminal-compatibility-and-edge-cases`
**Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
**Terminal Driver:** Isolated Kitty PTY (`100x30`, clean env with zero API keys, fresh `TYPO_AGENT_DIR`) + `--offline` + `PI_OFFLINE=1` + corrupt `settings.json` + mock-server active-model edge case
**Result:** `fail` (6 findings: 1 high, 4 medium, 1 low)

## Step-by-Step Execution & Screen Audit

1. **Step 1 — Zero-Key Startup (`screens/step-1-zero-config-ready.txt`, `screens/step-1-zero-config-startup.txt`)**
   - Welcome Card rendered `Run /provider or /login to get started.` and `Model: not set — run /provider or /login`; footer displayed `no-model` cleanly at column 100.
   - **Observed startup mutation (`F-052-006`):** Even before any user interaction (and even under `--offline` + `TYPO_SKIP_ONBOARDING=1`), startup created `auth.json` (`{}`) and `settings.json` (`{"lastChangelogVersion": "1.0.0"}`) in the empty `TYPO_AGENT_DIR`.
   - Geometry audit: **clean** (`issues: []`).

2. **Step 2 — Unknown `/foo` vs `hello` vs `//foo` (`screens/step-2a..2c-*.txt`, `screens/step-6c-slash-foo-with-active-model.txt`)**
   - `/foo` printed exact guidance: `Unknown command "/foo". Type /help to see commands, /provider to add a model, or /exit to quit.` (`step-2a-unknown-slash-foo.txt`).
   - `hello` (`step-2b-hello-no-key.txt`) and `//foo` (`step-2c-double-slash-foo.txt`) both fell through to the prompt path, printed `No API key found for the selected model. Use /login or /provider (or /setup)...`, and immediately returned interactive control with no hang.
   - Edge check: with an active mock model, `/foo` bypassed the unknown-command warning and reached the LLM (`Mock reply to: /foo`, `step-6c-slash-foo-with-active-model.txt`).

3. **Step 3 — `/model` Auto-Fallback to `/provider` (`screens/step-3a-model-fallback-provider.txt`, `screens/step-3b-model-fallback-cancelled.txt`)**
   - `/model` with zero models opened the 4-option **Provider & Model Setup** hub automatically (`step-3a-model-fallback-provider.txt`).
   - Pressing `Esc` returned cleanly to the editor and displayed `No models available. Run /setup or /provider to add an API key or custom provider.` (`step-3b-model-fallback-cancelled.txt`).
   - Geometry audit: **clean** (`issues: []`).

4. **Step 4 — Zero-Mutation `Esc` Cancellation & Empty-Session Commands (`screens/step-4a..4j4-*.txt`)**
   - `/theme` → moved down to preview light theme → `Esc` reverted canvas immediately to `obsidian` (`rgb(0,0,0)`) without mutating `settings.json`.
   - `/provider` → `Add custom provider` → typed `my-local` on Step 1/5 → advanced to Step 2/5 → `Esc`: `models.json` was **not** created (`step-4d`, `step-4e`).
   - `/login` (`step-4f`), `/settings` (`step-4h`), `/trust` (`step-4i`) all cancelled cleanly via `Esc` with zero disk mutations (`settings.json` remained unchanged; `models.json` and `trust.json` were never created).
   - **Observed bug (`F-052-003`):** Running `/logout` with zero stored credentials produced **zero user feedback** (silent redraw that also shifted the footer up 1 row leaving row 30 blank; `step-4g-logout-clean.txt`).
   - Empty-session commands on a brand-new session:
     - `/fork` → `No messages to fork from` (`step-4j2-empty-fork.txt`) — pass.
     - `/clone` → `This session has not been saved yet. Send a message before cloning or forking it.` (`step-4j3-empty-clone.txt`) — pass (clear & actionable).
     - `/copy` → `No agent messages to copy yet.` (`step-4j4-empty-copy.txt`) — pass.
     - **Observed bug (`F-052-005`):** `/tree` opened the full `Session Tree   default` modal showing `No matching entries` instead of printing `No entries in session` directly, requiring an extra `Esc` keypress to exit (`step-4j1-empty-tree.txt`).

5. **Step 5 — Offline Mode Constraints (`--offline` & `PI_OFFLINE=1`) (`screens/step-5a..5e-*.txt`)**
   - Launching `typo --offline` without `TYPO_SKIP_ONBOARDING` skipped the Color Mode Picker automatically (`step-5a-offline-startup-no-onboarding.txt`).
   - Child shell (`!printf ...`) confirmed `PI_OFFLINE=1` and `PI_SKIP_VERSION_CHECK=1` (`step-5b-offline-child-env.txt`).
   - `/bug offline repro` → `Upload Report` was refused with exact message `Uploading bug reports requires online mode. Use Export as Zip instead.` (`step-5d-bug-upload-blocked.txt`); identical enforcement verified when only `PI_OFFLINE=1` was set without `--offline`.
   - `/bug offline zip test` → `Export as Zip` succeeded offline (`step-5e-bug-export-zip.txt`).
   - **Observed bugs in `/bug`:**
     - **`F-052-001` (High — broken post-`/bug` fullscreen layout):** After `/bug` finished (both on upload refusal and on zip export), the Welcome Card disappeared and the editor + footer snapped to rows 2–7 at the top of the 30-row terminal, leaving 23 blank rows below the footer (`step-5d-bug-upload-blocked.txt`, `step-5e-bug-export-zip.txt`).
     - **`F-052-002` (Medium — `"unknown"` model copy in `/bug`):** Step 2 of `/bug` asked `"Attach a summary written by unknown instead?"` and `"The transcript is sent to unknown with your credentials and tokens."` even with no model configured and `--offline` active.
     - **`F-052-004` (Medium — truncated zip export path):** `"Bug report exported to: /private/var/folders/.../typo_s52_7s81yblo/p"` hard-clipped at column 100 without wrapping or ellipsis, cutting off the `.zip` filename (`step-5e-bug-export-zip.txt`).

6. **Step 6 — Corrupt `settings.json` Resilience (`screens/step-6a-corrupt-settings.txt`, `screens/step-6b-corrupt-settings-after-theme.txt`)**
   - Malformed `{not valid json!!!` printed `Invalid settings file` warning on startup, launched cleanly with defaults, and refused to overwrite the broken file when `/theme` attempted to save (`refused_overwrite: true`).

## Flow Log
- **Steps specified vs actual:** 5 primary steps + 3 edge checks completed. Zero dead ends encountered; every cancelled wizard left config files untouched.
- **Friction & defects:** Post-`/bug` layout collapse (`F-052-001`), `"unknown"` LLM summary prompt in `/bug` (`F-052-002`), silent `/logout` (`F-052-003`), clipped `.zip` export path (`F-052-004`), `/tree` opening an empty modal instead of printing an inline message (`F-052-005`), and eager startup creation of `auth.json`/`settings.json` (`F-052-006`).

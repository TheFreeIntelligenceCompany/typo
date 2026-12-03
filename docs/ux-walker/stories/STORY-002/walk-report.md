# STORY-002 Walk Report — Onboarding Bypass & Saved Theme Persistence Across Launches

- **Story ID:** `STORY-002` (`TMP-01-2`)
- **Walk Mode:** `tmux` (`100x30`)
- **Verdict:** **PASS** (0 Critical/High, 1 Medium, 2 Low findings)

## Step-by-Step Actual vs Expected

| Step | Action | Expected | Actual | Status | Evidence |
|---|---|---|---|---|---|
| 1 | Run A: `TYPO_AGENT_DIR=/tmp/typo-skip-02 TYPO_SKIP_ONBOARDING=1 typo` | Skips onboarding, renders Welcome Card on `#000000` Obsidian canvas (`Theme: obsidian`), does not create `settings.json`, exits cleanly on `Ctrl+D` | Skipped onboarding, rendered Welcome Card on `rgb(0,0,0)` canvas (`Theme: obsidian`), exited `0` on `Ctrl+D`; **note:** `settings.json` was created containing `{"lastChangelogVersion": "1.0.0"}` (no `"theme"` key) | PASS (minor note F-002-3) | [step-1-skip-onboarding.txt](screens/step-1-skip-onboarding.txt) |
| 2 | Run B: `PI_CODING_AGENT_DIR=/tmp/typo-pi-02 typo` (with `TYPO_SKIP_ONBOARDING` unset) | Skips onboarding, disables `default_obsidian` (inherits native terminal palette), exits cleanly on `Ctrl+D` | Skipped onboarding, inherited native terminal palette (`ansi_bgs: []`, no `48;2;0;0;0`), exited cleanly; **however**, Welcome Card displayed `Theme: obsidian (run /theme to change)` despite rendering native terminal background | PASS with caveat (F-002-1) | [step-2-pi-coding-dir.txt](screens/step-2-pi-coding-dir.txt) |
| 3 | Run C: `TYPO_AGENT_DIR=/tmp/typo-persist-02 typo` with `{"theme": "ember"}` | Skips onboarding, renders Welcome Card on warm espresso `ember` canvas (`#0b0908` / `rgb(11,9,8)`), displays `Theme: ember` | Skipped onboarding, painted `rgb(11,9,8)` canvas, displayed `Theme: ember (run /theme to change)` | PASS | [step-3-persist-ember.txt](screens/step-3-persist-ember.txt) |
| 4 | Exit Run C via `Ctrl+D`, inspect `settings.json` | Clean exit `0`, `"theme": "ember"` preserved | Exited `0`, `settings.json` holds `{"theme": "ember", "lastChangelogVersion": "1.0.0"}` | PASS | — |

## Edge Cases Tested

- **Empty value `TYPO_SKIP_ONBOARDING=""`:** Correctly bypassed onboarding and landed on Welcome Card (`rgb(0,0,0)`). (`PASS` — [step-4-edge-empty-env.txt](screens/step-4-edge-empty-env.txt))
- **Corrupt `settings.json` (`{broken: json!!`):** Typo did not crash, fell back to defaults, and did NOT clobber the corrupt file when running `/theme nord` (displayed `/tmp/typo-corrupt-02/settings.json: Unexpected character: b at (1:2)` in-session). **However**, the initial `Warning: Invalid settings file ...` was printed to stderr immediately before `\x1b[?1049h` (alternate screen), so it was hidden on launch in fullscreen mode. (`PASS` fallback / `WARN` visibility — F-002-2 — [step-5-edge-corrupt-settings.txt](screens/step-5-edge-corrupt-settings.txt), [step-5b-edge-corrupt-after-save.txt](screens/step-5b-edge-corrupt-after-save.txt))
- **Both `TYPO_AGENT_DIR` and `PI_CODING_AGENT_DIR` set:** Onboarding was skipped, `default_obsidian` was disabled (`ansi_bgs: []`), and `/theme nord` wrote to `TYPO_AGENT_DIR/settings.json` (not `PI_CODING_AGENT_DIR`), confirming precedence. Same Welcome Card label mismatch (`Theme: obsidian` on native palette, F-002-1). (`PASS` — [step-6-edge-both-dirs.txt](screens/step-6-edge-both-dirs.txt))
- **CLI flag bypass (`--offline` on fresh dir):** Automatically suppressed onboarding picker and landed on Welcome Card (`rgb(0,0,0)`). (`PASS` — [step-7-alt-cli-flag-bypass.txt](screens/step-7-alt-cli-flag-bypass.txt))

## Geometry Audit Summary

- All static `--offline` runs (`step-2`, `step-5`, `step-6`, `step-7`) passed geometry audit with `issues: []`.
- Non-offline runs (`step-1`, `step-3`, `step-4`) at `100x30` briefly scrolled line 1 (`╭──╮`) off-screen while printing `ripgrep not found. Downloading...` / `fd not found. Downloading...` before the editor initialized.

## Flow Log

- All bypass mechanisms (`TYPO_SKIP_ONBOARDING`, `PI_CODING_AGENT_DIR`, saved `settings.theme`, `--offline`) reach the prompt in 0 extra interactions and exit cleanly with `Ctrl+D`.

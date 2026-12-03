# STORY-005 Walk Report — CLI Theme Overrides (`--use-theme`, Custom `.json` via `--theme`) & Startup Verbosity (`quietStartup`, `--verbose`)

- **Story ID:** `STORY-005` (`TMP-01-5`)
- **Walk Mode:** `tmux` (`120x36`) + CLI subprocess checks
- **Verdict:** **PASS** (0 Critical/High/Medium, 1 Low finding)

## Step-by-Step Actual vs Expected

| Step | Action | Expected | Actual | Status | Evidence |
|---|---|---|---|---|---|
| 1 | Launch `--offline --no-themes --theme /tmp/typo-cli-05/solar-mist.json --use-theme solar-mist` | Skips onboarding, ignores auto-discovered themes, registers `solar-mist`, renders Welcome Card displaying `Theme: solar-mist (run /theme to change)` | Onboarding skipped, Welcome Card displayed `Theme:      solar-mist  (run /theme to change)` alongside `[Context] AGENTS.md` and `[Prompts] /review`, `issues: []` | PASS | [step-1-custom-theme.txt](screens/step-1-custom-theme.txt) |
| 2 | Open `/theme`, then `Esc` and `Ctrl+D`, inspect `settings.json` | `✓ solar-mist` listed alongside built-ins; `settings.json` keeps `"theme": "obsidian"` unchanged | `→ ✓ solar-mist` appeared with custom `#1c3642` (`rgb(28,54,66)`) selection highlight; after exit, `settings.json` still had `"theme": "obsidian"` | PASS | [step-2-theme-picker-solar-mist.txt](screens/step-2-theme-picker-solar-mist.txt) |
| 3 | Set `"quietStartup": true`, launch `--offline` | Both Welcome Card and `[Context]`/`[Prompts]`/`[Skills]` suppressed; opens straight to editor and footer | Completely clean blank viewport above editor and 2-line footer (`has_welcome_card=false`, `has_context=false`, `has_prompts=false`, `issues: []`) | PASS | [step-3-quiet-true.txt](screens/step-3-quiet-true.txt) |
| 4 | Set `"quietStartup": "header"`, launch `--offline` | Welcome Card + quick-command bar render; `[Context]`/`[Skills]`/`[Prompts]` stay hidden | Welcome Card rendered cleanly (`has_welcome_card=true`), all startup detail sections hidden (`has_context=false`, `has_prompts=false`, `issues: []`) | PASS | [step-4-quiet-header.txt](screens/step-4-quiet-header.txt) |
| 4b | Baseline `"quietStartup": false`, launch `--offline` | Welcome Card + compact `[Context]`, `[Skills]`, `[Prompts]` render | Welcome Card + compact sections rendered (`AGENTS.md`, comma-joined skills, `/review`, `issues: []`) | PASS | [step-5a-quiet-false.txt](screens/step-5a-quiet-false.txt) |
| 5 | Keep `"quietStartup": true`, launch `--offline --verbose` | `--verbose` overrides `quietStartup`, showing Welcome Card + expanded multi-line sections grouped by `user`/`project`/`path` | Overrode `quietStartup: true`, rendered Welcome Card (scrolled off top due to 17 expanded skill paths) and expanded `[Context]` full path `/private/tmp/typo-ws-05/AGENTS.md`, `[Skills]` grouped under `user`, and `[Prompts]` grouped under `user` `/review`. Minor wrapping glitch on long skill paths (F-005-1) | PASS (minor note F-005-1) | [step-5-verbose-override.txt](screens/step-5-verbose-override.txt) |
| 6 | Run `typo --use-theme` (missing value) | Exit code `1`, stderr mentions `--use-theme requires a theme name` | Exit code `1`, stderr: `Error: --use-theme requires a theme name` | PASS | — |

## Edge Cases & Alternate Paths Tested

- **Toggle `Quiet startup` live via `/settings`:** Filtered `quiet` → `Quiet startup` cycled `"header"` → `false` → `true` on 3 `Enter` presses and persisted exact JSON string/bool types to `settings.json`. (`PASS` — [step-6-settings-quiet-toggle.txt](screens/step-6-settings-quiet-toggle.txt))
- **Directory `--theme <dir>` containing `broken.json` + `solar-mist.json`:** Skipped malformed `broken.json` without crashing and loaded `solar-mist` cleanly (`Theme: solar-mist`). (`PASS` — [step-7-edge-theme-dir-broken-json.txt](screens/step-7-edge-theme-dir-broken-json.txt))
- **Missing value followed by another flag (`typo --use-theme --offline`):** Exited `1` with `Error: --use-theme requires a theme name`. (`PASS`)
- **Non-interactive piped invocation (`echo hi | typo --offline --use-theme nord --help`):** Exited `0` with zero ANSI background escape sequences (`has_ansi_bg=false`). (`PASS`)

## Geometry Audit Summary

- All static screens (`step-1`, `step-2`, `step-3`, `step-4`, `step-5a`, `step-6`, `step-7`) passed geometry audit with `issues: []`.
- On `step-5-verbose-override.txt`, the tall 28-line expanded `[Skills]` listing pushed lines 1–7 of the Welcome Card into scrollback above row 1, and 4 overly long skill paths wrapped awkwardly after their 4-space indent (F-005-1).

## Flow Log

- Zero-mutation theme testing (`--theme` + `--use-theme`) and 3-way `quietStartup` tuning (including live `/settings` cycling and `--verbose` override) work smoothly and predictably.

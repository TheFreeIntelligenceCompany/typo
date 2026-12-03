# Walk Report — STORY-028 (`TMP-05-2`)

- **Story:** Navigating `/settings` Submenus: Warnings, Per-Model Thinking Batch Editor, and Live Theme Preview
- **Topic:** `05-settings-trust-and-configuration`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Mode:** Kitty-protocol PTY (`120x36` + narrow `38x24` spot-check, isolated `TYPO_AGENT_DIR`, `MockOpenAIServer` with 2 reasoning models + 1 non-reasoning model)
- **Overall Result:** **PASS (with 4 findings: 2 medium, 2 low)**

## Step-by-Step Screen Audit

1. **Main `/settings` (`screens/step-01.txt`, `screens/step-02a.txt`)** — Opens cleanly; filtering `warn` surfaces `Warnings    configure`.
   - `geometry_audit()`: **clean**.
2. **Warnings Submenu (`screens/step-02b.txt`, `screens/step-03.txt`)** — Opens with horizontal divider borders, `→ Anthropic extra usage  true`, description, and `Enter change   Esc cancel`. Pressing `Space` updates the row to `false` and writes `{"warnings": {"anthropicExtraUsage": false}}` to `settings.json`; `Esc` returns cleanly to `/settings`.
   - `geometry_audit()`: **clean**. Visual note: missing title header (unlike every sibling submenu), uses `→` while `/settings` uses `>`, and says `Esc cancel` despite immediate save.
3. **Per-Model Thinking Step 1/2 & Step 2/2 (`screens/step-04a.txt`..`screens/step-09.txt`)**:
   - Step 1/2 renders `Per-Model Thinking Level` / `Step 1/2 · Select a model to configure` with active model `mock-reason-alpha [mock]` at top. Visual note: both the search input and the highlighted row use `>` stacked directly on top of each other (`> ` then `> mock-reason-alpha`), and non-reasoning `mock-fast [mock]` is also listed (selecting it shows only `off — No reasoning`).
   - Step 2/2 renders `Thinking Level for mock-reason-alpha [mock]` with `off`, `minimal`, `low`, `medium`, `high` and no `(clear override)` initially. Pressing `Esc` returns to Step 1/2 without modifying `settings.json`.
   - Selecting `high` saves `modelThinkingLevels["mock/mock-reason-alpha"] = "high"` and loops back to Step 1/2 showing `high`.
   - Fuzzy-filtering `beta`, selecting `low`, and looping back shows both overrides (`alpha: high`, `beta: low`).
   - Re-entering `alpha` displays `✓` beside `high` and `(clear override)  Revert to global default (medium)` at bottom; selecting `(clear override)` removes `alpha` from `modelThinkingLevels`.
   - Exiting Step 1/2 with `Esc` dynamically updates `/settings` row to `Default thinking level per model    1 configured` (`screens/step-10.txt`).
   - Clearing the final override (`beta`) deletes the empty `modelThinkingLevels` key completely from `settings.json` and updates `/settings` back to `none`.
   - `geometry_audit()`: **clean** across all steps.
4. **Theme Submenu Live Preview & `Esc` Rollback (`screens/step-11.txt`, `screens/step-12.txt`, `screens/step-13.txt`)**:
   - Lists `system`, `automatic`, `obsidian` (with `✓`), `ember`, `nord`, `paper`, `dark`, `light` with inline descriptions at 120 cols.
   - Moving cursor live-updates canvas RGB background on every step: `obsidian` `rgb(0,0,0)` → `ember` `rgb(11,9,8)` → `nord` `rgb(20,25,35)` → `paper` `rgb(248,246,241)`.
   - Pressing `Esc` immediately snaps canvas back to `obsidian` (`rgb(0,0,0)`) with no `theme` key written to `settings.json`.
   - `geometry_audit()`: **clean**.
5. **Automatic Theme Pair & `Change mode` (`screens/step-14.txt`..`screens/step-17.txt`)**:
   - Selecting `automatic` opens 4-item **Automatic Theme** submenu (`Light theme`, `Dark theme`, `Apply`, `Change mode`). Visual note: both `Light theme` and `Dark theme` default to `obsidian` (a dark theme) when entering `automatic` from `obsidian`.
   - Tested nested `Esc` rollback inside `Light theme` picker, then picked `paper` (Light) and `nord` (Dark) (`step-15.txt`), clicked `Apply` → `/settings` shows `Theme    paper/nord` (`step-16.txt`), `settings.json` persists `"theme": "paper/nord"`, and main prompt renders `nord` (`rgb(20,25,35)`) matching our dark PTY polarity (`step-17.txt`).
   - Verified `Change mode` returns cleanly to the single-theme list pre-selecting the active polarity theme.
   - `geometry_audit()`: **clean**.
6. **Edge Cases (`screens/step-18.txt`, `screens/step-18b-narrow-single-theme.txt`, `screens/step-19.txt`)**:
   - Narrow terminal (`38x24`): In single-theme **Theme** picker (`step-18b-narrow-single-theme.txt`), inline descriptions hide cleanly, **but** the subtitle is hard-clipped mid-sentence (`Select a theme, or choose automatic to`). In **Automatic Theme** (`step-18.txt`), subtitle, help description, and footer are all hard-clipped mid-word (`light and d`, `requires terminal`, `mode when`, `Esc to cance`).
   - Zero models available (`step-19.txt`): Renders `No models available` / `Log in to a provider or configure an API key first` and exits cleanly to `/settings` on `Esc`.
   - `geometry_audit()`: **clean** (clipping caught by visual inspection).

## Flow Log

- **Steps specified vs. actual:** Completed all 18 steps + 3 alternate/edge paths smoothly; batch editing in Per-Model Thinking looping back to Step 1/2 was notably efficient.
- **Hesitations / Friction:**
  - Stacked `>` prompts in Per-Model Thinking Step 1/2 (`> ` above `> mock-reason-alpha`) required a second glance to distinguish filter box from active list row.
  - Defaulting `Light theme` to `obsidian` inside `Automatic Theme` forces an extra edit if the user expected a sensible light/dark starter pair.

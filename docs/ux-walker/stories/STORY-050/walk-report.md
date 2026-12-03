# Walk Report — STORY-050 (`TMP-09-3`)

**Title:** Narrow Terminal & Live `SIGWINCH` Resize Stress Test (`48x20` → `80x24` → `120x36` → `38x16`)
**Topic:** `09-terminal-compatibility-and-edge-cases`
**Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
**Terminal Driver:** Kitty PTY with live `ioctl(TIOCSWINSZ)` + `SIGWINCH`, 2 providers (`openai`, `anthropic`), active reasoning model `openai/gpt-4o` (`medium`), long cwd + `-n "prod-outage-triage"`
**Result:** `pass` (with 3 UX findings: 1 medium, 2 low)

## Step-by-Step Execution & Screen Audit

1. **Step 1 — Start Narrow `48x20` (`< 52` columns) (`screens/step-1-narrow-48x20-ready.txt`)**
   - Welcome Card collapsed cleanly below 52 columns: no `╭─╮` box and no ASCII `TYPO` logo, rendering compact header `typo 0.1.0   openai/gpt-4o`.
   - Footer Line 1 truncated cwd cleanly to exact 48 columns (`/private/var/folders/9p/36kvv42n3nl4p20d9c2v3...`).
   - Footer Line 2 rendered `0.0%/128k (auto)        (openai) gpt-4o • medium` — exact 48 columns with the final `m` intact at column 48 and zero wrap.
   - Geometry audit: **clean** (`issues: []`).

2. **Step 2 — Resize to Standard `80x24` via `SIGWINCH` (`screens/step-2-standard-80x24.txt`)**
   - Redrew immediately on `SIGWINCH` without requiring a keypress.
   - Welcome Card expanded to full 80-column bordered `╭─╮` box with ASCII `TYPO` logo, `Directory:`, `Model:`, `Theme:`, and quick-command bar.
   - Footer Line 2 expanded cleanly across 80 columns (`0.0%/128k (auto)                                        (openai) gpt-4o • medium`, final `m` intact at col 80).
   - Geometry audit: **clean** (`issues: []`).

3. **Step 3 — Resize to Wide `120x36` + `/theme` (`screens/step-3a-wide-120x36.txt`, `screens/step-3b-theme-120x36.txt`)**
   - Welcome Card stretched cleanly to 120 columns with no stale artifacts from the 80-column frame; footer Line 2 displayed full `(openai) gpt-4o • medium` flush at column 120.
   - `/theme` displayed all 8 themes (`system`, `automatic`, `obsidian`, `ember`, `nord`, `paper`, `dark`, `light`) with full inline descriptions.
   - Geometry audit: **clean** (`issues: []`).

4. **Step 4 — Live Shrink Inside `/theme` to `38x16` (`<= 40` columns) (`screens/step-4a-theme-shrunk-38x16.txt`, `screens/step-4b-theme-38x16-nav.txt`)**
   - `/theme` immediately redrew upon `SIGWINCH` and hid all inline theme descriptions, leaving cleanly aligned theme names and hint bar within 16 rows. `Down`/`Up` navigation painted cleanly within 38 columns.
   - **Observed text-fit issue (`F-050-001`):** The subtitle line hard-clipped without ellipsis (`"Select a theme, or choose automatic to"` at width 38; `"Select a theme, or choose automatic to f"` at width 40).
   - Geometry audit: **clean** (`issues: []`).

5. **Step 5 — Ultra-Narrow Pickers & Editor at `38x16` (`screens/step-5a..5d-*.txt`)**
   - `/settings` (`step-5a-settings-38x16.txt`, `step-5b-settings-filter-38x16.txt`) clamped list height cleanly within 16 rows with zero panics or wraps; bottom setting description hard-clipped without ellipsis (`"Automatically compact context when it"`).
   - `/model` (`step-5c-model-38x16.txt`) clipped long `provider/model-id` rows cleanly within 38 columns (`Down`/`Up`/`Esc` responsive), though truncated display names lacked an ellipsis (`"Claude Fa"`, `"Claude Opu"`, `"Claude O"`) and the footer hint read `"Enter open"` rather than `"Enter select"` (`F-050-003`).
   - Editor + 2-line footer at `38x16` (`step-5d-editor-wrap-38x16.txt`): multi-word input wrapped cleanly at word boundaries inside 38 columns (`this is a long multi-word sentence` / `exceeding thirty-eight columns easily`); Footer Line 1 truncated cleanly with `...` at col 38; Footer Line 2 cleanly dropped `(openai)` prefix and rendered `0.0%/128k (auto)       gpt-4o • medium` with final `m` intact at col 38.
   - Geometry audit: **clean** (`issues: []`).

6. **Steps 6–8 — Boundary Widths, Rapid Burst, Extreme Minimum & CJK/Emoji (`screens/step-6a..6d-*.txt`, `step-7a..7c-*.txt`, `step-8-cjk-emoji-36x16.txt`)**
   - Exact threshold boundaries verified: `51x26` renders compact header without box; `52x26` renders full bordered Welcome Card. At `52x20` (`step-6b-boundary-52x20.txt`), the taller wrapped `[Skills]` block pushed the top 2 rows of the Welcome Card (`╭──╮` and `Welcome to Typo!`) above row 1, and the wrapped quick-command bar had inconsistent left indentation (leading space on line 1, col 0 on line 2) (`F-050-002`).
   - Exact `/theme` description boundary verified: `40x18` hides descriptions (`step-6c-theme-boundary-40x18.txt`); `41x18` shows them (`step-6d-theme-boundary-41x18.txt`), though descriptions at 41 cols clip mid-word without ellipsis (`"Pure black canvas with c"`, `"Deep warm espresso canva"`).
   - Rapid resize burst (10 `SIGWINCH` events in 100ms) redrew cleanly to `80x24`; extreme minimum sizes `20x6` (`step-7b-extreme-20x6.txt`) and `12x4` (`step-7c-extreme-12x4.txt`) stayed alive without underflow panics; CJK/emoji cwd (`日本語-repo-🚀`) and session name (`障害対応-🚀-トリアージ`) shrunk to `36x16` (`step-8-cjk-emoji-36x16.txt`) with zero `\ufffd` corruption and intact footer right-edge `m`.

## Flow Log
- **Steps specified vs actual:** All 5 core resize regimes + boundary checks (`51`/`52`, `40`/`41`) + rapid burst + `20x6`/`12x4` + CJK/emoji shrink walked cleanly. Zero crashes, zero footer right-edge character clipping.
- **Visual/fit polish gaps:** Hard truncation without ellipsis in narrow pickers (`F-050-001`), Welcome Card top clipping & quick-command wrap indent at `52x20` (`F-050-002`), and `"Enter open"` label in `/model` (`F-050-003`).

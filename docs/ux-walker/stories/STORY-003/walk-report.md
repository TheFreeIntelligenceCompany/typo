# STORY-003 Walk Report — Welcome Card Responsive Layout Across Wide, Standard, and Narrow Terminals

- **Story ID:** `STORY-003` (`TMP-01-3`)
- **Walk Mode:** `tmux` (`120x36`, `80x24`, `52x24`, `51x24`, `48x20`, `40x20`, live `SIGWINCH` resizes)
- **Verdict:** **PASS** (0 Critical/High/Medium, 2 Low findings)

## Step-by-Step Actual vs Expected

| Step | Action | Expected | Actual | Status | Evidence |
|---|---|---|---|---|---|
| 1 | Launch at `120x36` | Full rounded box spans 120 cols cleanly; ASCII logo, metadata rows, quick-command bar, 2-line footer with cwd/branch and `no-model` | Exact 120-col rounded box, crisp logo, all 3 metadata rows, single-line quick-command bar, 2-line footer (`~/develop/pi-port (main)` + `0.0%/0 (auto) ... no-model`), `issues: []` | PASS | [step-1-wide-120x36.txt](screens/step-1-wide-120x36.txt) |
| 2 | Launch at `80x24` | Full 80-col rounded box, logo, metadata, quick-command bar, editor frame, 2-line footer fit with zero overflow | Clean 80x24 layout with exact 80-col box borders, single-line quick-command bar, intact editor and 2-line footer, `issues: []` | PASS | [step-2-std-80x24.txt](screens/step-2-std-80x24.txt) |
| 3 | Launch at `48x20` (`cols < 52`) | Drops bordered card, ASCII art, quick-command bar; shows compact single-line header `typo 0.1.0   No model selected`; 2-line footer fits 48 cols | Compact header `typo 0.1.0   No model selected` on line 1, no card/quick-command bar, editor + 2-line footer fit cleanly within 48 cols, `issues: []` | PASS | [step-3-narrow-48x20.txt](screens/step-3-narrow-48x20.txt) |
| 4a | Live `SIGWINCH` resize `48x20` → `90x28` | Handles `Key::Resize` without freezing or artifacts; reflows card, editor, and footer to 90 cols | Cleanly reflowed to full 90-col rounded Welcome Card, quick-command bar, editor frame, and 2-line footer with zero stale artifacts (`issues: []`) | PASS | [step-4-resize-90x28.txt](screens/step-4-resize-90x28.txt) |
| 4b | Live `SIGWINCH` resize `90x28` → `48x20` | Reflows cleanly back to compact 48x20 layout | Cleanly reflowed back to compact `typo 0.1.0   No model selected` and 48-col footer (`issues: []`) | PASS | [step-5-resize-back-48x20.txt](screens/step-5-resize-back-48x20.txt) |

## Edge Cases & Alternate Paths Tested

- **Exact `52x24` threshold:** Rendered full 52-col rounded box card with clean `…` truncation on subtitle (`Run /provider or /login to g…`), `issues: []`. **Minor polish:** quick-command bar wrapped onto 2 lines with line 9 indented 1 space and line 10 flush left (`@ files  ! shell`) (F-003-1). (`PASS` — [step-6-edge-52x24.txt](screens/step-6-edge-52x24.txt))
- **Exact `51x24` threshold:** Switched cleanly to compact single-line header `typo 0.1.0   No model selected` (`has_box: false`, `issues: []`). (`PASS` — [step-7-edge-51x24.txt](screens/step-7-edge-51x24.txt))
- **Very narrow `40x20` + `/theme`:** Main screen rendered cleanly in 40x20 with intact 2-line footer (`issues: []`); `/theme` hid descriptions as expected, **but** subtitle hard-clipped mid-word (`Select a theme, or choose automatic to f`) (F-003-2). (`PASS` — [step-8a-edge-40x20.txt](screens/step-8a-edge-40x20.txt), [step-8b-edge-40x20-theme.txt](screens/step-8b-edge-40x20-theme.txt))
- **Configured model state (`120x36` & `48x20`):** Wide card displayed `Fast, lightweight Rust coding-agent harness.`, `Model: ● mock/mock-model`, and footer `mock-model • medium`; narrow `48x20` displayed `typo 0.1.0   mock/mock-model` and fit cleanly (`issues: []`). (`PASS` — [step-9-configured-120x36.txt](screens/step-9-configured-120x36.txt), [step-10-configured-48x20.txt](screens/step-10-configured-48x20.txt))
- **Long working directory path (`80x24`):** `Directory:` clipped cleanly inside card with `…` keeping right border `│` perfectly aligned, and footer truncated path with `...` at column 80 (`issues: []`). (`PASS` — [step-11-edge-long-cwd-80x24.txt](screens/step-11-edge-long-cwd-80x24.txt))

## Geometry Audit Summary

- **12/12 captured screens** passed geometry audit with `issues: []` (zero line overflows, zero border mismatches, zero `no-mode` footer clipping).

## Flow Log

- All responsive breakpoints (`120x36`, `80x24`, `52x24`, `51x24`, `48x20`, `40x20`) and live `SIGWINCH` transitions work seamlessly without restarting or losing state.

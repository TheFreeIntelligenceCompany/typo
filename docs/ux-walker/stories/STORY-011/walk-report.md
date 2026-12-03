# Walk Report — STORY-011: Curating a Cycling Scope with `/scoped-models`, Fast Model Cycling & Thinking-Level Control

- **Story ID:** `STORY-011` (`TMP-02-5`)
- **Topic:** `02-provider-auth-and-models`
- **Status:** `warn` (core `/scoped-models`, `Ctrl+P`/`Shift+Ctrl+P`, `/thinking`, and `Shift+Tab` flows work cleanly; 3 medium & 1 low findings)
- **Mode:** Live PTY (`PtySession(protocol="kitty")`, isolated `TYPO_AGENT_DIR` seeded with Anthropic, OpenAI, custom `mock/mock-fast` non-reasoning model, and unauthenticated `deepseek/deepseek-chat` in `enabledModels`, `--offline`)
- **Screen Captures:** `docs/ux-walker/stories/STORY-011/screens/step-*.txt`

## Step-by-Step Verification

| Step | Action | Screen | Geometry Audit | Result |
|------|--------|--------|----------------|--------|
| 1 | Submit `/scoped-models` | [step-1-scoped-models-open.txt](screens/step-1-scoped-models-open.txt) | `issues=[]` | Warn (`F-STORY-011-01`, `F-STORY-011-04`) — Opens **Model Configuration** cleanly, **but** unavailable `deepseek/deepseek-chat` from `settings.json` is NOT shown (searching `deepseek` returned `No matching models`), and macOS hint renders `Alt+↑/Alt+↓` instead of `Option+↑/Option+↓`. |
| 2 | Press `Ctrl+X` (clear all), then test first `Ctrl+C` on non-empty search | [step-2-ctrl-x-clear-all.txt](screens/step-2-ctrl-x-clear-all.txt) | `issues=[]` | Pass — `Ctrl+X` clears all and shows `Unsaved changes`; first `Ctrl+C` clears `Search:` without closing the screen. |
| 3 | Filter & `Enter` toggle ON `claude-sonnet-4-5` and `gpt-5` | [step-3-search-gpt5.txt](screens/step-3-search-gpt5.txt) | `issues=[]` | Pass — Both toggled cleanly; `Ctrl+U` clears `Search:`. |
| 4 | Press `Ctrl+P` on `mock-fast` row | [step-4-ctrl-p-provider-toggle.txt](screens/step-4-ctrl-p-provider-toggle.txt) | `issues=[]` | Pass — Toggles entire `mock` provider (`→ ✓ mock-fast [mock]`). |
| 5–6 | Highlight `gpt-5` (row 2) and press `Alt+↑` | [step-5-before-reorder.txt](screens/step-5-before-reorder.txt), [step-6-after-alt-up.txt](screens/step-6-after-alt-up.txt) | `issues=[]` | Pass — Reorders `gpt-5` above `claude-sonnet-4-5` immediately. |
| 7 | Press `Ctrl+S` to save to `settings.json` | [step-7-ctrl-s-saved.txt](screens/step-7-ctrl-s-saved.txt) | `issues=[]` | Pass — Clears `Unsaved changes`, shows `Model selection saved to settings`, and writes exact ordered `enabledModels: ["openai/gpt-5", "anthropic/claude-sonnet-4-5", "mock/mock-fast"]`. |
| 8 | Press `Esc`, then `Ctrl+P` in editor | [step-8-ctrl-p-cycle-forward.txt](screens/step-8-ctrl-p-cycle-forward.txt) | `issues=[]` | Pass — Cycles forward to `mock/mock-fast`, prints `Switched to Mock Fast`, updates footer to `(mock) mock-fast`. |
| 9 | Press `Shift+Ctrl+P` in editor | [step-9-shift-ctrl-p-cycle-back.txt](screens/step-9-shift-ctrl-p-cycle-back.txt) | `issues=[]` | Warn (`F-STORY-011-03`) — Cycles backward to `anthropic/claude-sonnet-4-5` (`Switched to Claude Sonnet 4.5 (latest)`), **but** thinking level stayed at `thinking off` after visiting non-reasoning `mock-fast`. |
| 10 | Press `Shift+Tab` | [step-10-shift-tab-thinking.txt](screens/step-10-shift-tab-thinking.txt) | `issues=[]` | Pass — Prints `Thinking level: minimal` and updates footer to `(anthropic) claude-sonnet-4-5 • minimal`. |
| 11–13 | Submit `/thinking`, highlight `high`, press `Ctrl+S` | [step-11-thinking-picker.txt](screens/step-11-thinking-picker.txt), [step-12-thinking-high-selected.txt](screens/step-12-thinking-high-selected.txt), [step-13-thinking-ctrl-s.txt](screens/step-13-thinking-ctrl-s.txt) | `issues=[]` | Warn (`F-STORY-011-02`) — Picker shows `✓` on active (`minimal`) and ` · default` on `medium`; `Ctrl+S` writes `defaultThinkingLevel: "high"` to `settings.json`, prints `Default thinking level: high`, updates footer to `• high`, **but** `[Skills] ... lilx` artifact appears above status line. |
| 14 | Submit `/thinking off` and invalid `/thinking turbo` | [step-14-thinking-direct-and-invalid.txt](screens/step-14-thinking-direct-and-invalid.txt) | `issues=[]` | Pass — Direct switch prints `Thinking level: off`; invalid argument prints `Unknown thinking level "turbo". Available levels: off, minimal, low, medium, high.`. |
| 15 | Switch to non-reasoning `mock/mock-fast` and press `Shift+Tab` | [step-15-non-reasoning-shift-tab.txt](screens/step-15-non-reasoning-shift-tab.txt) | `issues=['Unmatched box borders: top=[], bot=[6]']` | Warn (`F-STORY-011-02`) — Prints `Current model does not support thinking`, **but** Welcome Card top border scrolled off leaving orphaned `│`/`╰───╯` box fragment. |
| 16 | Reduce scope to 1 model + `Ctrl+P`, then `Ctrl+A` + `Ctrl+S` | [step-16-single-model-cycle.txt](screens/step-16-single-model-cycle.txt) | `issues=[]` | Pass — Single-model cycling prints `Only one model in scope`; unfiltered `Ctrl+A` + `Ctrl+S` cleanly deletes `enabledModels` from `settings.json`. |

## Flow Log
- **Keyboard ergonomics:** `/scoped-models` keybindings (`Ctrl+X`, `Enter`, `Ctrl+P`, `Alt+↑`, `Ctrl+S`, `Ctrl+A`, `Ctrl+C` search-clear) and editor cycling (`Ctrl+P`, `Shift+Ctrl+P`, `Shift+Tab`) are fast and responsive.
- **Friction:** Missing `[unavailable]` row for unauthenticated `enabledModels` entries; thinking level resets to `off` when cycling across a non-reasoning model; minor transcript redraw artifacts on status output.

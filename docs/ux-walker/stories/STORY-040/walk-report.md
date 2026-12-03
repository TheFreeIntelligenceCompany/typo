# Walk Report — STORY-040 (`TMP-07-4`): Context Files & System Prompt Overrides

- **Story ID:** `STORY-040` (`TMP-07-4`)
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo` (`0.1.0`)
- **Walk Mode:** Interactive Kitty-protocol PTY (`120×36`) + CLI + `MockOpenAIServer` (inspecting `"role": "developer"` system prompts sent to reasoning model)
- **Outcome:** **PASS** (2 low polish items)

## Flow Log & Step Verification

| Step | Action | Expected | Observed | Result | Evidence |
|---|---|---|---|---|---|
| 1 | Launch `typo --verbose` in `repo/services/billing/` with global, repo, and subdir `AGENTS.md` | `[Context]` lists all 3 files in ancestor order; `MockOpenAIServer` receives all 3 rules | Exact 3 paths listed under `[Context]` and verified in `developer` prompt (`global=True, repo=True, v1=True`) | Pass | [step-1-context-discovery.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-040/screens/step-1-context-discovery.txt) |
| 2 | Edit `billing/AGENTS.md` on disk (`V1` → `V2_RELOADED`) and run `/reload` | Reloads context live without restarting; next turn receives `V2_RELOADED` and drops `V1` | Printed `Reloaded keybindings, extensions, skills, prompts, themes, and context files`; next mock request verified `v1=False, v2=True` | Pass | [step-2-after-reload.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-040/screens/step-2-after-reload.txt), [step-5-system-prompts-received.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-040/screens/step-5-system-prompts-received.txt) |
| 3 | Relaunch with `typo --verbose -nc` | `[Context]` absent from startup; `<project_context>` omitted from prompt | Exact match (`global=False, repo=False, v2=False, has_project_context=False`) | Pass | [step-4-no-context-files.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-040/screens/step-4-no-context-files.txt) |
| 4–5 | `typo -nc --system-prompt base-system.md --append-system-prompt security-rules.md --append-system-prompt "Always cite line numbers." -p ...` | Replaces base preamble with `base-system.md` and concatenates both addenda in CLI order inside `<addendum>` | Exact content & ordering verified (`order_ok=True`); minor triple-newline whitespace from un-trimmed file endings (`F-040-01`) | Pass / Warn (`F-040-01`) | [step-5-system-prompts-received.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-040/screens/step-5-system-prompts-received.txt) |
| 6 | Alternates & edge cases: `AGENTS.override.md` vs `AGENTS.md` vs `CLAUDE.md`; `AGENTS.md` as directory; `--system-prompt ""`; nonexistent file as literal; `SYSTEM.md` & `APPEND_SYSTEM.md` | Exact precedence, safe directory skip, fallback to default preamble, literal fallback, file auto-override | **All 5 verified 100% accurate** (`override=True, agents=False, claude=False`; `dir+empty` rc=0 with default preamble; `literal=True`; `sys_md=True, app_md=True`) | Pass | [step-5-system-prompts-received.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-040/screens/step-5-system-prompts-received.txt) |

## Rubric Summary

| Criterion | Score | Notes |
|---|---|---|
| Happy Path Clarity / Flow Economy | `pass` | Context discovery, `/reload`, `-nc`, and system prompt overrides work cleanly and predictably. |
| Error Handling & Edge Cases | `pass` | Every edge case (`AGENTS.md` directory, empty `--system-prompt`, nonexistent file path, filename precedence) handled safely. |
| Visual Consistency & Layout | `warn` | `F-040-01` (triple newlines in `<addendum>`), `F-040-02` (verbose `[Skills]` overflow/blank-line wrap shared with `F-039-01`). |

## Findings
See [findings.json](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-040/findings.json): `F-040-01` (low), `F-040-02` (low).

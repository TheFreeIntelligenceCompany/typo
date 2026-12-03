# Walk Report — STORY-039 (`TMP-07-3`): Skills, Prompt Templates & Conflict Diagnostics

- **Story ID:** `STORY-039` (`TMP-07-3`)
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo` (`0.1.0`)
- **Walk Mode:** Interactive Kitty-protocol PTY (`120×42` & `120×36`) + CLI + `MockOpenAIServer`
- **Outcome:** **PASS WITH FINDINGS** (1 medium, 3 low)

## Flow Log & Step Verification

| Step | Action | Expected | Observed | Result | Evidence |
|---|---|---|---|---|---|
| 1–2 | Launch `typo --verbose --skill ./extra-skills --prompt-template ./extra-prompts` | `[Skills]`, `[Prompts]`, `[Skill conflicts]` (`sec-audit` collision + `bad-skill` errors), `[Prompt conflicts]` (`broken.md` YAML error) | All diagnostics surfaced cleanly without crashing! However long paths wrapped onto col 0 leaving stray blank lines & orphaned `✗`/`(skipped)` (`F-039-01`), and `bad-skill` printed its path header twice (`F-039-03`) | Fail/Warn (`F-039-01`, `F-039-03`) | [step-1-startup-verbose.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-1-startup-verbose.txt) |
| 3–4 | Type `/skill:sec` → `Tab` → `check auth middleware` → `Enter` | Autocomplete shows `/skill:sec-audit`; submits expanded `<skill name="sec-audit" ...>` XML + args | Expanded accurately and submitted to `MockOpenAIServer`; long description of `solidity-security-audit` clipped mid-word without ellipsis (`F-039-02`) | Warn (`F-039-02`) | [step-2-skill-autocomplete.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-2-skill-autocomplete.txt), [step-4-skill-submitted.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-4-skill-submitted.txt) |
| 5–6 | Type `/rev` → `Tab` → `src/lib.rs "error handling" strict` → `Enter` | Autocomplete shows `/review <file> <focus> — [t] ...`; expands `$1`, `${2:-default}`, `${@:3}` | `MockOpenAIServer` received exact `'Review src/lib.rs focusing on error handling. Extra context: strict'` | Pass | [step-5-prompt-autocomplete.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-5-prompt-autocomplete.txt), [step-6-prompt-submitted.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-6-prompt-submitted.txt) |
| 7 | Alternate: `/review src/lib.rs` (default fallback) & `/unterminated alpha beta` | `${2:-general quality}` defaults cleanly; unterminated brace preserved safely while `$2` expands | Exact match: `'Review src/lib.rs focusing on general quality. Extra context: '` and `'First: ${1:-unterminated Second: beta'` | Pass | [step-7-default-param.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-7-default-param.txt) |
| 8 | Relaunch with `-ns -np --skill ./extra-skills/only-one/SKILL.md --prompt-template ./extra-prompts/review.md --verbose` | Auto-discovered skills/prompts suppressed; only explicit paths appear; collision gone | Clean Welcome Card (`issues: []`), only `only-one` and `/review` listed | Pass | [step-8-suppressed-ns-np.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-8-suppressed-ns-np.txt) |
| 9 | Edge cases: `--skill ./missing.md`, `--skill ./notes.txt`, `-nt`, `enableSkillCommands: false` | Exact conflict messages; `-nt` omits `<available_skills>` from `developer` prompt (verified `True` with default tools vs `False` with `-nt`); `/skill:` autocomplete hidden when disabled | All 4 verified 100% accurate | Pass | [step-9-missing-nonmd-skill.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-9-missing-nonmd-skill.txt), [step-10-disable-skill-cmds.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/screens/step-10-disable-skill-cmds.txt) |

## Rubric Summary

| Criterion | Score | Notes |
|---|---|---|
| Happy Path Clarity / Flow Economy | `pass` | Autocomplete tags (`[u]`, `[t]`), argument hints, and expansion work seamlessly. |
| Error Handling & Edge Cases | `pass` | Collisions, invalid frontmatter, missing/non-md files, and unterminated braces all degrade gracefully. |
| Layout Quality & Text Fit | `fail` | `F-039-01`: Long paths in verbose `[Skills]` & `[Skill conflicts]` wrap to col 0 leaving stray blank lines and orphaned `✗`/`(skipped)`. |
| Visual Correctness / Hierarchy | `warn` | `F-039-02` (mid-word clip in autocomplete), `F-039-03` (duplicate path header per error), `F-039-04` (compact wrap loses indent). |

## Findings
See [findings.json](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-039/findings.json): `F-039-01` (medium), `F-039-02` (low), `F-039-03` (low), `F-039-04` (low).

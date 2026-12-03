# Walk Report: STORY-018 (`TMP-03-5`) — Inline Shell Execution (`!` vs `!!`) & `Esc` Draft Clearing

- **Status:** `fail`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Environment:** `100x30` Kitty-protocol PTY in a temp git repo with untracked `scratch.txt`, isolated `TYPO_AGENT_DIR` + `TYPO_SKIP_ONBOARDING=1`, `MockOpenAIServer` inspecting outgoing `messages`.

## Step-by-Step Audit

1. **Step 1 — Context-Included `!echo hello_bang && git status -s` ([step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-018/screens/step-1.txt))**
   - **Visual inspection:** Command runs immediately in the workspace and renders `hello_bang` and `?? scratch.txt` above the editor, and records a `bashExecution` entry in session JSONL with `exitCode: 0`, `excludeFromContext: false`. However, the command output renders inside a transient bottom frame padded with 10 blank rows above it, pushing rows 1–6 of the Welcome Card off-screen (`Unmatched box borders: top=[], bot=[1]`).
   - **Geometry audit:** `Unmatched box borders: top=[], bot=[1]`.

2. **Step 2 — Private Context-Excluded `!!echo secret_bang` ([step-2.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-018/screens/step-2.txt))**
   - **Visual inspection:** Executes locally, displays `secret_bang`, and records `bashExecution` in session JSONL with `excludeFromContext: true`. **However**, running `!!echo secret_bang` **erased the previous `!echo hello_bang && git status -s` output from the screen completely** (**F-STORY-018-001**).
   - **Geometry audit:** `Unmatched box borders: top=[], bot=[2]`.

3. **Step 3 — `Esc` Draft Clearing on `!dangerous_typo_cmd` ([step-3.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-018/screens/step-3.txt))**
   - **Visual inspection:** Pressing `Esc` clears `!dangerous_typo_cmd` immediately without executing anything and without opening the double-`Esc` tree/fork overlay. Also verified identically on `!!secret_draft_cancel`.
   - **Geometry audit:** Clean (`issues: []`).

4. **Step 4 — Bare `!` + `Enter` & Non-Zero Exit (`!ls nonexistent_xyz_999`) ([step-4.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-018/screens/step-4.txt))**
   - **Visual inspection:** Non-zero exit `!ls nonexistent_xyz_999` cleanly renders stderr (`ls: nonexistent_xyz_999: No such file or directory`), `(exit 1)`, and records `exitCode: 1` in JSONL. **However**, submitting bare `!` + `Enter` fell through to the LLM and submitted literal `"!"` as a user prompt (`Mock reply to: [{"type": "text", "text": "!"}]`) instead of doing nothing (**F-STORY-018-003**).
   - **Geometry audit:** `Unmatched box borders: top=[], bot=[1]`.

5. **Step 5 — Subsequent LLM Turn Context Projection ([step-5.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-018/screens/step-5.txt))**
   - **Data verification:** Outgoing mock server `messages` payload **contains** `hello_bang` and `?? scratch.txt` (`!` included) and **omits** `secret_bang` (`!!` excluded). Session JSONL confirms all 3 `bashExecution` entries with exact `excludeFromContext` flags (`false`, `true`, `false`) and `exitCode` (`0`, `0`, `1`).
   - **Visual inspection:** **Critical visual discrepancy** — on transcript redraw after the LLM turn (`step-5.txt`), **all three previous `!` / `!!` shell executions have completely vanished from the fullscreen transcript** (row 1 is the Welcome Card top, followed directly by `[Skills]`, `!`, and `What shell output did you see?`) (**F-STORY-018-001**).

6. **Step 6 — Aborting Running `!sleep 10` via `Esc` ([step-6-bang-abort.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-018/screens/step-6-bang-abort.txt))**
   - **Visual inspection:** `Esc` cancels the child process promptly (`0.6s`), renders `(cancelled)`, and keeps Typo alive and responsive. **However**, inspecting the session JSONL shows `"cancelled": true` was **not** persisted (**F-STORY-018-002**).

## Flow Log

- **Actual vs. Ideal steps:** Core `!`/`!!` context inclusion/exclusion works accurately at the data/API layer, and `Esc` draft clearing works cleanly.
- **Friction / Hesitations:**
  1. Seeing inline shell command output disappear from the transcript the moment you run a second `!` command or ask the LLM a follow-up question makes it impossible to reference earlier shell output while conversing.
  2. Accidentally pressing `Enter` on bare `!` sends `"!"` to the LLM and wastes an API call.

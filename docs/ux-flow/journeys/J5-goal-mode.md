# J5: Handing typo a long task and letting it work unattended

Scope: `/goal <objective>`, watching progress, `/tasks`, stopping or adjusting, and finding the session in `/resume`.
Evidence labels: **measured** = seen in a capture or in code I read this session; **suspected** = inferred, not observed.
Captures live in `/private/tmp/claude-501/s/838772252675/scratchpad/vis/va/` (`goal-*`) and `.../vis/vb/` (`tasks-*`). I did not run typo.

Caveat on the captures (**measured**): `va/goal-100x30.png` shows the full injected prompt (`[Goal Mode Active] Objective: ...`) and the start notice `Goal mode started (max 8 verification continuations): ...`. The current code prints `Goal mode started · up to N follow-up turns · /goal stop ends it` (`src/interactive.rs:1733`) and renders a one-line `◆ Goal:` (`src/interactive/markdown.rs:300`). So the capture binary predates the current worktree for goal. I judge the current code and use the capture only for what is stable (todo lines, final state, `/tasks` screen). The `◆ Goal:` line and the panel header were not captured at all (**unverified visually**; the catalog marks STORY-101 "code-read, unwalked", `docs/ux-paths/catalog.md:329`).

## Friction Scorecard

| Measure | Actual | Ideal | Evidence |
|---|---|---|---|
| Steps to start | 1 (`/goal <objective>`) | 1 | STORY-071 step 2; `src/interactive.rs:1711-1735` |
| Steps to check progress | 0 if the panel shows; 1 (`/goal status`) otherwise | 0 | `src/tasks_loop.rs:296-345`; `src/interactive.rs:1670-1688` |
| Steps to stop | 1 (`/goal stop`), but see below | 1 | `src/interactive.rs:1703-1707` |
| Steps to find the session later | 1 (`/resume`, row reads `◆ Goal: ...`) | 1 | STORY-101 step 3; `src/session_picker.rs:2212` |

Verdict on the step count: start and resume are already at ideal. The friction is in the middle and the end.

Can the user tell at a glance...
- **That a goal is running: yes, by design (suspected, not captured).** The panel above the editor shows ` ◆ Goal (done/total done · step k/n): <objective>` (`src/tasks_loop.rs:313-323`). The panel renders only while todos are unfinished or a goal is set (`:298-303`).
- **How far it has got: weakly.** "step k/n" counts continuation nudges, not work: `continuations_used + 1` of `max + 1` (`:315-316`). With the default max of 8 (`:15`) it reads `step 1/9` on the first turn. The user did not ask for "9 steps". `done/total` is the model's own todo list, which the model may rewrite at any time. The `n` is a safety cap, shown as if it were a plan size.
- **How to stop it: partly.** The start notice says `/goal stop ends it` (`interactive.rs:1733`), but this appears once and scrolls away. The panel header does not say how to stop. `Esc` also ends a goal: an aborted or errored turn clears it (`src/agent.rs:9390-9391`). Neither the notice nor `/help` says so (**measured**: `src/help.txt` has no `/goal` line; the only mention is the slash-command list `src/editor_completion.rs:43`).

Decisions, dead ends, hesitations:
1. **`--max N`** is a decision the user is asked to make before they know what a "follow-up turn" is. 90% of users will take the default of 8 (heuristic 2). It is optional and hidden, so this is fine. Keep it.
2. **Goal ends silently (measured, code).** When the verification check returns `Complete` (all todos done+verified, or the cap is exhausted), the goal is cleared with no notice (`src/agent.rs:9394-9401`). The only "stopped" text in the code is the manual one (`interactive.rs:1707`). The capture shows `Goal mode stopped.` at the end of a finished run (`va/goal-100x30.png`), so older code may have printed it on completion; the current code, as read, does not. A user who walks away cannot tell "finished and verified" from "hit the cap with work still undone". This is a dead end (heuristic 5) and the largest finding.
3. **Hidden continuations (measured, code).** The nudge messages are `display: false` (`agent.rs:9407-9411`). The transcript shows the work but no marker that a follow-up turn began, so the user cannot tell why the model keeps going after saying it is done.
4. **`/goal stop` timing (known deferred issue).** Stop clears the goal state under a lock (`interactive.rs:1706`). The loop reads it at settle time (`agent.rs:9394`), so the effect is: the current turn runs to its end, then no more continuations. The message `Goal mode stopped.` is printed immediately, which overstates it: work is still running. **Suspected:** whether the command is even accepted while a turn is streaming; I did not trace the busy-input path. `Esc` is the immediate stop.
5. **`/goal stop` with no goal** prints `Goal mode stopped.` anyway (`:1706-1707`, no check). Minor, and untrue.
6. **`/goal` replaces a running goal silently** (`:1729`, no check for an existing one). Adjusting a goal is not supported: the only way is stop and start over, and the new goal gets a fresh todo-less state while old todos stay. **Suspected** confusion; not walked.
7. **Alias spread for `/tasks`**: `/tasks` and `/subagents` are the same command (`interactive.rs:2609`); `/peers` is a third command in the same area (`:2616`). See Clarity.

## Take-away Pass

**Start notice** (`interactive.rs:1733`): `Goal mode started · up to N follow-up turns · /goal stop ends it`
- Keep: the stop hint. It is the only place a user learns the command.
- Change: "follow-up turns" is a new term (see Clarity). The next-line transcript entry `◆ Goal: <objective>` repeats the objective already typed; the notice does not repeat it (good).

**Transcript `◆ Goal:` line** (`markdown.rs:300-334`)
- Keep. One readable line instead of a six-line injected prompt is a clear win; the `va/goal-100x30.png` capture shows what it replaces (a six-line instruction block). Max 3 rows with a hanging indent is reasonable.

**Panel header** (`tasks_loop.rs:313-323`): ` ◆ Goal (3/5 done · step 2/9): <objective>`
- The objective is shown a third time (typed, transcript line, panel). The panel is the right place; the other two are one-shot and acceptable.
- `step 2/9` should go (see Simpler Version). `done/total` should stay.
- No stop hint. Add `· /goal stop`.

**`/goal status`** (`interactive.rs:1693`): `Active goal: ...`, `Continuations used: n/max`, then the todo summary. Redundant with the panel (heuristic 12) except for the todo list, which the panel also shows. It is a safe fallback when the panel is hidden. Low priority; keep but it is the one command that repeats the panel.

**`/tasks` screen** (`vb/tasks-100x30.png`, measured): header `TASK BROWSER filter=ALL 0 total · 0 running · 0 msgs`, three bordered panes (`Tasks [all]`, `Detail`, `Preview Output`), key hint row. Empty state reads `No tasks in this session.` and `Select a task from the list.` and `No task selected.`
- Three panes to say "nothing". The empty state should be one line. Heuristic 8: two of the three empty-pane messages carry no information.
- **Goal does not appear in `/tasks` (suspected from code reading, not walked).** `/tasks` is the subagent and peer browser (`README.md:123,140`; usage string `Usage: /tasks [all|running|done|peers]`, `interactive.rs:2610`). A user who runs a goal and then types `/tasks` to "check on it" lands on an empty browser. This is the main wrong-turn in the journey. The journey in the brief assumes `/tasks` shows goal progress; the code does not support that.

**`/resume` row** (`session_picker.rs:2212`): `◆ Goal: <objective>`. Keep; recognition over recall is met. Does not say whether the goal finished (suspected; no state is stored in the label).

## The Simpler Version

Ideal steps:
1. `/goal <objective>`. One line confirms it started and how to stop it.
2. The panel shows the objective and todos done/total. No other chrome.
3. When it ends, one line says why: `Goal done: 5/5 tasks verified.` or `Goal stopped at the follow-up limit with 2 of 5 tasks not done. /goal <objective> to continue.` or `Goal stopped (Esc).`
4. `/resume` finds the session by the `◆ Goal:` label.

Concrete changes, in priority order:
1. **Print an end-of-goal notice on every exit** (completion, cap reached, abort, error). Today completion and cap are silent (`agent.rs:9394-9401`). Highest value for the "walk away" use case.
2. **Drop `step k/n` from the panel header** (`tasks_loop.rs:313-323`). Keep `done/total`. Show the cap only in the end-of-goal notice when it was hit. Fewer numbers, none of them misleading.
3. **Add `/goal stop` (and `Esc`) to the panel header or the footer while a goal runs**, so the stop route is visible when needed, not 100 lines up.
4. **Make `Goal mode stopped.` true**: say `Goal will stop after this turn.` while a turn is running, or abort the turn the way `Esc` does. This resolves the known deferred issue in the clearest way (see Clarity point on "stop").
5. **`/goal stop` with no goal**: print `No active goal.` (`interactive.rs:1706`).
6. **`/tasks` empty state**: one line (`No subagents or peers yet. Goals show above the prompt.`) instead of three empty panes. Alternatively, list the active goal as a row in `/tasks`; that would make the "check `/tasks`" step in the brief true. I recommend the one-line empty state only, since a goal is not a subagent.
7. **Add `/goal`, `/loop` and `/todo` to `src/help.txt`**. They are absent today (**measured**: the grep of `help.txt` matches only subagent flags and RPC lines).

Not recommended: a confirm on replacing a goal, or a goal-adjust command. A rare case; stop and restart is acceptable.

Pi 1.0.0 parity (measured, from the docs): `/goal`, `/loop`, `/todo`, `/tasks`, `/subagents` and `/peers` are typo features (`README.md:47,123-142`; `docs/ARCHITECTURE.md:22`); I found no claim that Pi 1.0.0 has them. None of the changes above touch CLI flags, RPC JSONL, Pi v3 session format or extensions. The `◆ Goal:` label is derived from the stored user message at display time (`tasks_loop.rs:381-399`), so session files stay Pi-compatible. Suspected only: an end-of-goal notice must not be written into the session as a message that Pi would render; use the existing notice path (`emit_notice`) which is display-only.

## Clarity Issues

1. **"Follow-up turns" vs the panel's "step k/n" vs the code's "continuations" vs the capture's "verification continuations".** Four names for one counter (`interactive.rs:1733`; `tasks_loop.rs:315`; `interactive.rs:1693` "Continuations used"; `va/goal-100x30.png` older text). Pick one user-facing word. Since the user never sees the follow-ups (hidden messages), the better fix is to not show the counter except at the limit.
2. **"Goal" vs "task".** A goal has "tasks" (the model's todo items), and `/tasks` is a different thing again: the subagent browser. So "tasks" means todo items in the capture (`✓ 3 lines · Todos (0/2 done)`, `va/goal-100x30.png`) and subagents in `/tasks`. **Measured** collision. `/tasks` shows nothing about a goal, yet the name invites it. Renaming is a Pi-parity risk only for `/tasks`, which is already typo-only; `/subagents` is a clearer name and already exists as an alias. Suggest the help text and slash-menu entry for `/tasks` read "Subagent browser" (`src/editor_completion.rs:40` already says `Alias for /tasks (inspect live/completed subagents)`, which makes the primary name the vaguer one).
3. **"Subagent" vs "peer".** A subagent is a child process typo started; a peer is another typo session in the same folder (`README.md:131,138`). `/tasks peers` mixes the two in one filter (`interactive.rs:2610`) while `/peers` is also a separate command. Two routes to peers (heuristic 13). Out of scope for this journey but surfaced by it.
4. **"Stop".** `/goal stop` (also `off`, `cancel`) clears the goal and prints "stopped" while the current turn continues; `Esc` aborts the turn and also clears the goal; `/loop stop <id>` deletes a loop (`interactive.rs:1745`). Three meanings of stop. State what happens: "after this turn" or "now".
5. **`/loop` next to `/goal`.** `/loop` re-runs a prompt on a timer and has no relation to goal's follow-up turns, but both involve "run again". The catalog already flags them as separate (`STORY-101` alternate paths). No change beyond the help text in change 7.
6. **Docs.** `docs/CONFIGURATION.md:333` says goal mode stops by "the bounded continuation cap, non-retryable API error, or `Esc` abort", which is the only place the `Esc` behaviour is written. The user-facing surfaces never say it.

Verdict: **acceptable.** Start and resume are at the ideal step count and the one-line `◆ Goal:` label is good. The problems are a silent end, a stop that says "stopped" while work continues, a misleading `step k/n` counter, and `/tasks` not showing goals. All are small fixes; none is structural.

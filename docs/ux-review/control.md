# UX review: control (approvals, permissions, plans, goals, agents, background commands, /panel, /undo, stopping)

Branch `claude/ux-control-walk`, from `ux/clear-everywhere`. Walked with the real program against a real
local model (Ollama, `qwen3:1.7b`, thinking off, CPU only). Five first-time users: two in the first round
(100x30 and 60x18), then three fresh ones in turn. The last walk found **no blocker and no major**.

## What was walked
Asking before changes; approving, denying, allowing all and taking it back; resizing and typing with a
question open; `/undo`; `/plan`; `/goal`; two agents, watching and stopping one; background commands;
`/panel`; `Esc`, `Ctrl+C`, `/quit`.

## Problems fixed (before → after)
| Before | After |
|---|---|
| Resizing with a question open blanked the conversation (known open point) | The latest messages are wrapped for the new size and stay below the question |
| The question dropped the indentation of a diff | Indentation is shown |
| A question opened in a small window stayed cut after enlarging; the rest was unreadable | Wrapped at every draw; `PageUp`/`PageDown` read the rest; starts on Deny while lines are hidden |
| A background command was asked about like any other | The question says it runs in the background and that `Esc` leaves it running |
| `PageDown` or a shortcut on a question said "You were typing" | Only writing counts as typing |
| "Take back "Allow all"" before anything was allowed | "Allow all" can be taken back in `/panel` > 7 Permissions |
| `/undo` only counted files, so a hand-written line was replaced without being named | Files are named, own edits are warned about, `/undo back` returns them, one file can be restored alone |
| A command typed during a reply vanished until the reply ended | `Queued: <command>. It runs when this reply ends.` |
| `Ctrl+C` during a reply showed nothing; a second press quit | Says what `Esc` and a second press do |
| The `Ctrl+C` hint said "again" after the double-press window had passed | "press Ctrl+C twice quickly" |
| `Esc` did not say a background command was still running | It says so and names `/shells` |
| `/quit` and exit stopped background commands silently | `/quit` asks first, the hint counts them, the goodbye names them |
| The footer's background-command age froze; `/shells` was cut off | No age; `/shells` comes first |
| At 60 columns "runs without asking" left the footer | Kept below 72 columns, instead of token counts |
| `/plan` turned into its internal instructions after a resize | Shows what was typed |
| `/plan` showed no sign it was planning; bare `/plan` went to the model | Says it is planning and what to type next; a bare one asks what to plan |
| "Goal complete" when no task had been tracked or checked | Says nothing was checked |
| "Goal still active" did not say a next message restarts it | Says so |
| An agent asking for an unknown tool failed with "Permission denied" after approval | Says the session does not have that tool |
| The agents panel dropped `X stop` at 60 columns | Kept |

## Still open (all minor)
- Planning is not marked in the footer, and the planning notice scrolls away. Plan mode is an instruction to
  the model, not an enforced state.
- The goal step line can appear under "Goal still active", and turns are counted three ways.
- "Start N agents?" shows `harness`, `cwd` and tool lists before the task.
- `/undo` rows show only a time.
- At 60 columns command descriptions in the `/` menu are lost after long argument syntax, and `/panel`
  section names are bare numbers.
- One thing has several names: agent (`scout-1`, `1`, `sa-1`), background command/shell, `/tasks` and `/panel`.
- `Esc Esc` with only a background command running opens the session tree (Pi behaviour).
- A question that moves to Deny on a resize does not say why beyond the "more lines" row.
- `/provider` search finds nothing for an unconnected provider name (providers area), and with Ollama
  `thinking off` did not turn thinking off until `thinkingLevelMap` was set by hand (providers area).

## What could not be seen
- No hosted provider or large model. The 1.7B model never submitted a finished plan to approval or drove a
  goal to a passing test, so those two endings were not walked.
- Workflows were only looked at: `/workflow` with none saved explains little.
- macOS and Windows.

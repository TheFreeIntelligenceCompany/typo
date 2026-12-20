# UX Flow Critique, 2026-12-06

For the subsequent live provider and model checks, see [Provider setup and sign-in, December 20](provider-setup-2026-12-20.md).

Scope: the core coding loop and its controls in the typo TUI, critiqued from code, the story
catalog (`docs/ux-paths/catalog.md`, 106 stories) and today's `/ux-visual` captures. typo was not
run for this pass. Pi 1.0.0 parity is a hard constraint: no Pi command is proposed for removal.

## Run summary

| Metric | Value |
|---|---|
| Journeys critiqued | 5 (J1 first run, J2 model switching, J3 sessions, J4 approvals, J5 goal mode) |
| Evidence | code, catalog, `/ux-visual` captures (some captures predate today's changes; critics judged the current code) |
| Verdicts | 0 minimal · 5 acceptable · 0 convoluted |
| Redundancy findings | 7 duplicate paths · 4 duplicate information · 4 overlapping features · 6 hierarchy/IA |

Per-journey detail: `journeys/J1-first-run.md` … `journeys/J5-goal-mode.md`. Cross-screen
detail: `redundancy.md`.

## Friction summary

| Journey | Core path | Main friction (lead-verified items marked ✓) |
|---|---|---|
| J1 first run | at ideal; the key step activates a default model | Esc on the first-run colour picker saves nothing, and the picker shows again while no `settings.json` exists (✓ condition at `interactive.rs:3172`; repeat on relaunch not yet observed live). Welcome card names `/provider` three times plus `/login`. Custom wizard asks 5 questions where Ollama/LM Studio need 2. |
| J2 model switching | at ideal for switch, default, cycle | Building a favourite set in `/scoped-models` is 3–4 steps too long (all models start checked, no `Ctrl+S save` in its hint). "Scope: scoped" vs "all"; no current-model marker. |
| J3 sessions | at ideal for resume, fork, clone, rename, delete | `Ctrl+D delete` is offered on the active session, then refused. `/tree` shows `[todo]`/`[system]` rows by default. Fork / clone / tree branch / new are hard to tell apart by name (Pi-bound). |
| J4 approvals | close to minimal | The preview stopped at 8 rows at any height, so every edit of 9+ diff rows opened on Deny with no way to read the rest (✓ `permissions.rs:1628`; **fixed in this pass**). The ask-mode reason line repeats the title. "Allow bash for this session" understates that it covers every later command. |
| J5 goal mode | start and find in `/resume` are one step | A goal ends with no message on completion, abort or error (✓ `agent.rs:9390-9401`). `/goal stop` says "stopped" while the current turn continues. The `step k/n` counter is the safety cap, not a plan. (The critic's "`/goal` missing from help" was wrong: `src/help.txt` is the CLI `--help` and lists no slash commands; in-app `/help` includes `/goal` from `BUILTINS`.) |

## Redundancy and naming (from `redundancy.md`)

- **`/tools` does nothing** (✓): it writes `~/.typo/agent/tools-mode`, which no code reads
  (`src/freepi/commands.rs:167-186`). FreePi area; the owner asked to skip FreePi for now, so this
  is recorded, not changed.
- Aliases take autocomplete space: `/setup` (an alias of `/provider`) is third in the empty `/`
  popup while `/new`, `/compact` and `/resume` sit near position 40. Alias descriptions are
  inconsistent.
- Four variants of the setup hint mix `/provider`, `/login` and `/setup`.
- "Task" means two things: `/tasks` is the subagent browser, while `/todo` and goal mode call todo
  items tasks.
- `/mode` opens the persona picker while the footer's "ask mode" is the permission mode.

## Simplification proposals (ranked)

1. **Approval preview grows with the terminal.** Done in this pass (`approval_preview`, CHANGELOG).
2. **Say when a goal ends** (done 2026-12-06: `goal_end_notice`), and make `/goal stop` say "stops after this turn" until it can interrupt.
   Typo-only, display-only. S.
3. ~~Add `/goal` to `src/help.txt`~~: rejected on lead check (see J5 row).
4. ~~Hide `Ctrl+D delete` on the active session~~: rejected on lead check: Pi's session-selector shows the same hint and refuses with the same error (Pi parity). in `/resume` instead of offering and refusing. Check
   Pi's selector first. S.
5. **Save the colour choice on Esc in first-run onboarding** (done 2026-12-06; checked live: Esc wrote `theme: obsidian` and the second launch skipped the picker) (keep the default), so it does not
   return every launch. Confirm live first. S.
6. **Order the empty `/` popup by use** (`/new`, `/resume`, `/model` before aliases) and give
   aliases one description format. M; touches completion ordering tests.
7. **One setup hint** naming `/provider` (typo's hub) and `/login` (Pi's direct route). S.
8. **Ollama / LM Studio presets in the custom-provider wizard** (URL and protocol known). M.
9. **`/scoped-models` hint shows its save key.** Check Pi parity first. S.

## Already minimal

- Resuming, forking, cloning, renaming and deleting sessions (J3).
- Switching the model, saving a default and cycling (J2).
- Starting a goal and finding it again in `/resume` (J5).

## Not verified

- No step counts were measured against a running model; the OpenRouter key expired during the run.
- Several captures predate today's approval and goal-line changes.
- Pi-parity questions on items 4 and 9 are open.

# Redundancy and Information-Architecture Critique — core coding loop

Date: 2026-12-06. Repo revision: `4531493`. Critic: redundancy / IA (ux-flow heuristics 12–16).

Scope: approvals and permission modes; sessions (`/resume`, `/fork`, `/clone`, `/tree`, `/new`); goal mode and `/tasks`; model and provider switching (`/model`, `/scoped-models`, `/provider`, `/login`, `/setup`); settings surfaces (`/settings`, `/theme`, `/hotkeys`, `/help`).

Evidence sources: `docs/ux-paths/catalog.md` (stories and §5 Redundancy Candidates), `src/editor_completion.rs` `BUILTINS` (lines 11–96), `src/help.txt`, `slash_help_text()` in `src/interactive.rs:2641-2711`, and the PNG captures under `/private/tmp/claude-501/s/838772252675/scratchpad/vis/`. Typo was not run.

**Pi parity reference.** Pi's built-in slash list is `core/slash-commands.js:2-27` in the installed `@earendil-works/pi-coding-agent` package (that install reports version 1.2.0, not 1.0.0). Pi commands: `settings, model, tree, thinking, scoped-models, export, import, share, bug, copy, name, session, changelog, hotkeys, fork, clone, trust, login, logout, new, compact, resume, reload, quit` (plus hidden `/debug`). Pi has **no** `/help`, `/provider`, `/setup`, `/theme`, `/clear`, `/exit`, `/status`, `/rename`, `/tasks`, `/permissions`, `/goal`, `/mode`. Each item below is tagged:

- **[Pi]** — involves a Pi command or key. It must keep working; only demote, alias or clarify.
- **[typo]** — typo-only; can be merged or removed.

---

## 1. Duplicate Paths

### DP-1. Five routes to "connect a provider", with three different hints naming the canonical one — **[Pi: `/login`] + [typo: `/provider`, `/setup`, `+ Add provider`]**

- `/provider` and `/setup` are one handler (`src/interactive.rs:1636`). `/provider <id>`, `/provider oauth|login|account` call `auth::login` directly (`src/interactive/provider_setup.rs:813-824`). Hub option 2 is also `auth::login` (`provider_setup.rs:836-840`). `/model` with no models opens the hub (`src/interactive.rs:1101`), and the `/model` modal has a `+ Add provider` tab (`vis/vb/model-100x30.png`).
- API-key entry exists on both `/provider` → "Add API key" and `/login` → "Sign in with an API key" (`src/interactive/auth.rs:287`; `vis/vb/login-100x30.png`).
- Hints do not agree on the canonical command:
  - welcome card: "Run /provider or /login" (`src/interactive.rs:2756`, `2763`);
  - empty model list: "Run /setup or /provider" (`src/interactive.rs:1110`);
  - auth failure: "/provider or /login" (`src/interactive.rs:4054`);
  - package docs: "/login or /provider (or /setup)" (`src/package_docs.rs:114`).
- Verdict: the routes share one implementation, so they are accelerators, not parallel code. The drift is in the **naming**.
- **Recommendation:**
  1. Make `/provider` the canonical setup hub in every typo-authored hint, using one string: "Run /provider to connect a provider."
  2. Keep `/login` as the Pi-compatible direct sign-in route. Describe it as "Sign in to one provider (OAuth or API key)".
  3. Keep `/setup` working but hide it from autocomplete (see IA-1).

### DP-2. Three routes to "add a model to a provider" — **[typo]**

`/model add` (`src/interactive.rs:1029-1030`), `/provider model` (`provider_setup.rs:809`), and hub option 4 all call `provider_setup::add_model`. They share one implementation, so this is deliberate and harmless. **Keep.** It is a pass.

### DP-3. `/new` and `/clear` — **[Pi: `/new`] + [typo: `/clear`]**

These are one handler (`src/interactive.rs:1951-1990`). The only difference is that an extension may override `/clear` (catalog §5 row 3, `STORY-062`). Both appear in autocomplete with different descriptions: "Start a new session" and "Clear conversation and start a new session" (`src/editor_completion.rs:66-67`). The different wording suggests they behave differently, which is false.

**Recommendation:** keep both. Change the `/clear` description to "Alias for /new" to match the other alias rows, and hide it from the empty-query popup.

### DP-4. Exit: `/quit`, `/exit`, `/q`, `Ctrl+D`, double `Ctrl+C` — **[Pi: `/quit`] + [typo: `/exit`, `/q`]**

`/exit` ("Exit typo") and `/quit` ("Quit typo") take two autocomplete rows (`src/editor_completion.rs:79-80`). `/help` already folds them into one row (`src/interactive.rs:2704`).

**Recommendation:** keep all of them. Mark `/exit` as "Alias for /quit" and hide it from the empty-query popup. Low priority.

### DP-5. Permission mode: five routes and three lifetimes — **[typo]**

The five routes are:

- `--permission-mode` (one run, `src/help.txt:93-94`);
- `/permissions <mode>` (until exit);
- `/permissions save` (persists);
- the `/settings` → "Permission mode" row (persists, `src/interactive/settings.rs:385`);
- `/permissions reload` (returns to the configured mode).

Catalog §5 "Added with Topic 11" (a) and `STORY-057`, `STORY-085` record this. The `/permissions` screen explains the lifetimes clearly (`vis/vb/perms-100x30.png`).

Verdict: deliberate, because the lifetimes differ. The `/settings` row duplicates `/permissions save` and sits last of 40 rows (see IA-3).

**Recommendation:** make `/permissions` canonical. Keep the settings row, with the description "Same as /permissions save".

### DP-6. `/peers ui` is exactly `/tasks peers` — **[typo]**

`peers_command` with `ui` or `open` calls `run(agent, TaskFilter::Peers)` (`src/interactive/tasks.rs:488-490`). The `/tasks peers` filter reaches the same browser (`src/interactive.rs:1464-1466`). Peer-bus on/off is also exposed as `/peers on|off`, the `/settings` row "Workspace peer bus" (`settings.rs:345`), and `--peer-bus`.

**Recommendation:** remove `ui` from the `/peers` usage text and the `/help` row (`src/interactive.rs:2692`, `tasks.rs:495`). Keep `/peers ui` working as an undocumented alias, so `/tasks peers` becomes the one documented route to the peer view.

### DP-7. Branching: `/tree`, double-`Esc`, `/fork`, `/clone`, `--fork` — **[Pi]**

All five are Pi features. They do different jobs:

- `/tree` moves within one file;
- `/fork` creates a new file from an earlier user message and pre-fills the editor (`src/interactive.rs:1903-1930`);
- `/clone` creates a new file at the current position (`1932-1949`).

The paths are not drift. The problem is that `/help` describes all three as "Browse branches (Shift+L label), fork, or clone" (`src/interactive.rs:2688`), which does not say how they differ (catalog §5 row 8).

**Recommendation:** clarify only. Use three separate help rows:

- `/tree` — "Move to another point in this session"
- `/fork` — "New session from an earlier message"
- `/clone` — "New session copied from here"

### DP-8. Theme and colour-blind mode: four and three routes — **[typo]**

Theme can be set from the first-run picker, `/theme`, `/settings` → "Theme" (`settings.rs:321`), and `--use-theme`. Colour-blind mode can be set from the first-run picker (`c`), `/theme`, and `/settings` → "Color-blind friendly colors" (`settings.rs:65`). Catalog §5 row 5 and "Added with Topic 11" (d) record both.

The routes share one picker, so this is deliberate. The remaining defect is the key inconsistency between pickers that catalog row 5 records (`j`/`k`/`1-5` work only in onboarding). That claim comes from the catalog; I did not re-check it in code.

**Recommendation:** keep all routes. Give the pickers the same keys.

---

## 2. Duplicate Information

### DI-1. Welcome card advertises `/theme` twice and shows the model twice on one screen — **[typo]**

In `vis/va/main-100x30.png`:

- The card shows "Theme: system (run /theme to change)" (`src/interactive.rs:2768`), and the hint bar directly below shows "/theme colors" (`2786`).
- The card shows "Model: openrouter/openai/gpt-4o-mini", and the footer on the same screen shows "openai/gpt-4o-mini".

**Recommendation:** drop "(run /theme to change)" from the Theme row, because the hint bar already says it. The model repeat is acceptable, because the card scrolls away and the footer stays. See IA-6 for the naming mismatch.

### DI-2. Goal objective is printed twice when goal mode starts — **[typo]**

In `vis/va/goal-100x30.png`, the notice "Goal mode started …: Reply with the word hi and finish" is followed immediately by the injected "[Goal Mode Active] Objective: Reply with the word hi and finish" block. That block also prints four lines of model instructions to the user (`src/tasks_loop.rs:421`).

The capture predates the current notice text ("Goal mode started · up to N follow-up turns · /goal stop ends it", `src/interactive.rs:1733`). The new notice no longer contains the objective, so the double objective may already be fixed. That needs a fresh capture to confirm. The four-line instruction block is still shown to the user as a prompt.

**Recommendation:** collapse the injected block in the transcript to one line, "◆ Goal: <objective>". That line already exists elsewhere (`STORY-101`).

### DI-3. Model rows repeat the provider and model in two columns — **[typo]**

Each `/model` row shows "anthropic/claude-sonnet-4.5" and then "Anthropic: Claude Sonnet 4.5" (`vis/vb/model-100x30.png`). The second column restates the first. This is borderline: the display name helps search. **Low priority.** Consider dimming the second column or showing it only when it adds words the ID lacks.

### DI-4. `/help` folds shortcuts and other commands into descriptions — **[typo]**

Rows bury other commands in parentheses:

- "Show shortcuts or release changelog (/bug, /help, /?)" (`src/interactive.rs:2698`) — `/help` lists itself, and `/bug` gets no row of its own;
- "(/export, /import)" (`2689`);
- "(/usage)" (`2687`).

Shortcuts appear on `/help` rows, in `/hotkeys`, and in the footer (catalog "Added with Topic 11" (e)). The `/hotkeys` duplication is acceptable because `/hotkeys` is the complete reference (`vis/vb/hotkeys-100x30.png`).

**Recommendation:** give `/bug` and `/export`/`/import` their own rows, and drop the self-reference to `/help` and `/?`.

### DI-5. `/session` output — pass

`/session`, `/status` and `/usage` share one handler (`src/interactive.rs:2009`). `/usage` adds FreePi credits first. The session-info screen (`vis/vb/slash-100x30.png`, top half) states each fact once. The footer's token figures overlap, but `/session` is an on-demand detail view, so this is acceptable. **Pass.**

---

## 3. Overlapping Features

### OF-1. `/tools` is a no-op that overlaps `Ctrl+O` — **[typo]**

`/tools [compact|full|hidden]` writes `~/.typo/agent/tools-mode` (`src/freepi/commands.rs:167-186`). No code in `src/` reads that file (`grep -rn tools-mode src` returns only the writer). The command reports "Tool output display mode set to: full" but nothing changes on screen.

Tool-output expansion is actually controlled by `Ctrl+O` (`vis/vb/hotkeys-100x30.png`, `STORY-032`, `STORY-064`). `/tools` is also listed under the FreePi section of `/help` (`src/interactive.rs:2709`), where it does not belong.

This is a defect as well as an overlap.

**Recommendation:** either wire `/tools` to the same state `Ctrl+O` toggles, or remove `/tools`. It is typo-only, so removal is allowed.

### OF-2. "Task" names three different things: `/tasks`, `/todo`, and goal mode — **[typo]**

- `/tasks` (alias `/subagents`) is the subagent and peer browser, titled "TASK BROWSER" (`vis/vb/tasks-100x30.png`).
- `/todo` is described as "the session task checklist" (`src/editor_completion.rs:42`), and `/help` calls it "task checklist" (`src/interactive.rs:2699`).
- Goal mode tells the model to "Break the objective into concrete tasks using the todo tool" (`src/tasks_loop.rs:421`).

A user who runs `/goal` and then wants to see "the tasks" will open `/tasks` and find "No tasks in this session" while the todo panel shows items (`vis/va/goal-100x30.png`).

**Recommendation:** differentiate the names. Make `/subagents` the name shown in `/help` and autocomplete, and keep `/tasks` working as the alias. Call `/todo` items "todos" everywhere ("session todo list").

### OF-3. `/mode` is a persona alias, but "mode" names nine other things — **[typo]**

`/mode` is an alias for `/agent`, the persona picker (`src/interactive.rs:1512`). The footer shows "ask mode", "auto mode" or "read-only mode" for the permission mode (`src/footer.rs:536`, `vis/va/goal-100x30.png`). The interface also has:

- "FreePi Mode" and "Normal Mode";
- "Goal mode";
- "fast mode";
- "TUI mode";
- "Steering mode" and "Follow-up mode" (`vis/vb/settings-100x30.png`);
- `--mode json|rpc`.

A user who reads "ask mode" in the footer and types `/mode` gets a persona picker.

**Recommendation:** hide `/mode` from autocomplete and `/help` (`src/interactive.rs:2701`) but keep it working. When `/mode` receives `ask`, `auto`, `read-only` or `unrestricted`, it could reply "Did you mean /permissions <mode>?".

### OF-4. `/fast` overlaps `/model` and has three names — **[typo]**

`/fast spark` switches the model to `gpt-5.3-codex-spark` (`src/interactive.rs` `fast_command`, around line 2345). That is a model switch inside a speed command, and `spark` is missing from the `/help` row (`2693`) and from `--service-tier` help (`src/help.txt:43`).

The feature is also named three ways:

- "fast mode" (`BUILTINS:48-49`);
- "speed tier" (`/help`);
- "Service tier / Fast mode" (`settings.rs:329`).

**Recommendation:** use one name, "speed tier". List `spark` everywhere or move it to `/model`.

### OF-5. `/shells` against `/tasks` — pass, differentiated

Background shells (`/shells`) and subagents (`/tasks`) are different objects with different actions (`STORY-068`, `vis/vb/shells-100x30.png`, `vis/vb/tasks-100x30.png`). **Pass.** A one-line cross-reference in each empty state would help but is optional.

### OF-6. Name against label — **[Pi]**

A session can be named with `/name`, `/rename`, or `Ctrl+R` in `/resume`. A tree point can be labelled with `Shift+L` in `/tree` (catalog "Added with Topic 11" (f)). Pi has both, so these are two concepts, not an overlap. **Pass.** The `/help` row "/tree … (Shift+L label)" together with "/name … Rename session" is enough to tell them apart.

---

## 4. Hierarchy & IA

### IA-1. The empty `/` popup spends one of its five slots on an alias, and the core loop commands rank last — **[typo ordering; Pi commands unaffected]**

Autocomplete shows 5 items by default ("Autocomplete max items 5", `vis/vb/settings-100x30.png`). Typing `/` shows `settings, provider, setup, theme, help` (`vis/vb/slash-100x30.png`), so `setup`, a pure alias of `provider`, takes slot 3. `BUILTINS` order also decides ties (comment at `src/editor_completion.rs:81`).

The core session commands rank near the bottom:

| Command | Position in `BUILTINS` |
|---|---|
| `/new` | 40 |
| `/compact` | 42 |
| `/resume` | 43 |
| `/permissions` | 28 |

`/todos` (alias) also sits before `/todo` (canonical) (`src/editor_completion.rs:38`, `42`).

**Recommendation:** move all aliases to the end of `BUILTINS`, or hide them from the empty-query popup:

- `setup`
- `status`
- `rename`
- `todos`
- `subagents` or `tasks`
- `mode`
- `clear`
- `exit`

Then order the list `model, resume, new, settings, provider, …`. Pi's own order starts `settings, model, tree, thinking, scoped-models` (`core/slash-commands.js:3-7`). This changes ranking only, not command names.

### IA-2. Alias descriptions are inconsistent — **[typo]**

These say they are aliases:

- `/status` — "Alias for /session"
- `/todos` — "Alias for /todo"
- `/subagents` — "Alias for /tasks"
- `/mode` — "Alias for /agent"
- `/rename` — "(alias for /name)"

These do not:

- `/setup` — "Guided setup for provider, API key, and model"
- `/clear` — "Clear conversation and start a new session"
- `/exit` — "Exit typo"

(`src/editor_completion.rs:14, 34-40, 55, 67, 79`.) `/setup` and `/provider` have different descriptions for the same handler, so users will think they are different features.

**Recommendation:** use one format for every alias: "Alias for /x".

### IA-3. `/settings` buries the core-loop controls — **[typo order; Pi rows unaffected]**

`/settings` has 40 rows, and about 22 fit at 100x30 (`vis/vb/settings-100x30.png`). Rare transport and cache settings are on the first screen:

- "Transport" (row 16);
- "HTTP idle timeout" (row 17);
- "Cache warming" (row 18);
- "Cache miss notices" (row 20).

The controls a user changes in the coding loop are below the fold:

- "Theme" (row 36, `settings.rs:321`);
- "Service tier / Fast mode" (row 37);
- "Permission mode" (row 40, the last row, `settings.rs:385`).

Pi's own settings order is not a parity requirement, and typo already reorders it: compare `settings.rs:57-385` with Pi `settings-selector.js:271-603`.

**Recommendation:** move "Permission mode", "Theme" and the thinking-level row to the top. Move the transport, cache and HTTP rows down.

### IA-4. `/help` files core safety under "Utilities" and generic commands under "FreePi" — **[typo]**

`/permissions` and `/goal` sit in "Tools, Shortcuts & Utilities", after `/mcp` and `/hotkeys` (`src/interactive.rs:2694-2700`). `/copy-code` and the no-op `/tools` (OF-1) sit in the "FreePi" section (`2709`), although neither needs a FreePi account.

**Recommendation:**

- Put `/permissions` in the first section, beside `/model`.
- Move `/goal`, `/todo` and `/loop` to a "Work" section.
- Move `/copy-code` next to `/copy`.

### IA-5. Picker footers use one key for different actions — **[mostly Pi]**

- `Ctrl+S` means "set default" in `/model` (`vis/vb/model-100x30.png`), "sort" in `/resume` (`vis/vc/resume-all-100x30.png`), and "save" in `/scoped-models` (`STORY-011`).
- `Ctrl+P` means "cycle model" globally but "path" in `/resume`.

The `/resume` keys match Pi (`session-selector.js:148-151`), so they are **[Pi]**: leave them. `Ctrl+S` "set default" in `/model` is typo's addition (`STORY-061`). It is acceptable, but note the overload.

The picker titles also differ from Pi: typo uses "Select session" (`src/lib.rs:395`, `vis/vc/resume-all-100x30.png`), Pi uses "Resume Session (All)" (`session-selector.js:109`). Typo's `/fork` and `/tree` titles match Pi.

**Recommendation:** rename the `/resume` header to Pi's "Resume Session", so the title matches the command name.

### IA-6. One concept, several names — **[typo]**

| Concept | Names in use | Evidence |
|---|---|---|
| Model identity | `openrouter/openai/gpt-4o-mini` (card), `openai/gpt-4o-mini` (footer) | `vis/va/main-100x30.png` |
| `!` prefix | "shell" (welcome card), "run shell" (`/help`), "Run bash command" (`/hotkeys`) | `src/interactive.rs:2695`, `vis/vb/hotkeys-100x30.png` |
| "auto" | "auto mode" (permission badge) and "(auto)" (auto-compact, Pi footer `footer.js:172`) on one footer line | `vis/va/goal-100x30.png` footer: "ask mode … 3.3%/128k (auto)" |
| Speed | fast mode, speed tier, service tier | OF-4 |
| Task | subagent task, todo task | OF-2 |
| Theme list | `/theme` description lists 5 themes; `/help` lists 8 forms | `src/editor_completion.rs:15` against `src/interactive.rs:2683` |

The "(auto)" footer text is Pi's, so it is **[Pi]**: do not rename it. The **[typo]** badge could become "permissions: auto" to avoid the clash.

**Recommendation:** use "shell" everywhere for `!`. Use one theme list from one constant. Rename the permission badge as above.

### IA-7. Important features that are buried — pass, with one exception

`/model`, `/provider`, `/theme` and `/help` are on the welcome card hint bar (`src/interactive.rs:2782-2788`). `/resume` is available as `-r` on the command line and in the popup, and `/tree` is on double-`Esc`. Nothing important is more than one step deep, except the permission-mode setting (IA-3). `/permissions` itself is one command away, and the footer badge shows the current mode whenever it is not `unrestricted`. **Pass.**

---

## Counts

| Section | Findings | Pass / clean items |
|---|---|---|
| Duplicate Paths | 7 (DP-1, 3, 4, 5, 6, 7, 8) | 1 (DP-2) |
| Duplicate Information | 4 (DI-1 to DI-4) | 1 (DI-5) |
| Overlapping Features | 4 (OF-1 to OF-4) | 2 (OF-5, OF-6) |
| Hierarchy & IA | 6 (IA-1 to IA-6) | 1 (IA-7) |

## Not verified

- I did not run typo. Behaviour claims come from code and from today's captures.
- DI-2: the goal capture may predate the notice change at `src/interactive.rs:1733`.
- DP-8: the picker key inconsistency is the catalog's claim, not re-checked.
- Catalog §5 row 7 says `Ctrl+S` in `/model` changes `enabledModels`. I did not re-verify that, and it is not counted above.

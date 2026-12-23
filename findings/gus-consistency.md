# Consistency across screens (UX critic "gus")

Evidence: the real `typo 0.1.26` driven with `ux gus1..gus4` at 100x30 (also 100x50, 100x60, 60x20), real OpenRouter home for
`gus2`, real local Ollama for `gus3`. Source line numbers are from `~/develop/typo-ux` at `3f4536e`; the binary may be a
slightly different build. "live" = seen on screen. "source" = read in code only. Paths are under `typo-ux/src/`.

## 0. Worst problems (not only wording)

1. **`/logout` deletes a key on one Enter, with no question** (live; `interactive/auth.rs:1193-1225`). `gus4`: `/logout`,
   "Log out of a provider / → Mistral", Enter, `auth.json` is `{}`. Removing from `/provider` and `/disconnect` both ask first.
2. **A stopped shell is not asked about in one place and is in another** (live). `/shells`: `x stop` stops at once. `/panel`:
   `X stop` asks "Stop this command?".
3. **The `/shells` drawer ignores the theme** (live): a dark block under a light "paper" screen. `users/gus2/shots/shells.png`;
   `interactive/shells.rs:380-435` hardcodes its colours.
4. **Esc can jump two levels or close everything** (live). API key screen: Esc goes to the provider list, skipping
   "Connect OpenRouter". Provider menu, "Choose a model", Esc closes all of it.
5. **Text typed into the provider picker turns into an address** (live). After Esc "back" lands on "Connect a provider", typing
   `/provider` opens "Add a provider" with `› /provider` filled in (and `› /loginhttp://localhost:9/v1`). Smallest fix: text that
   starts with `/` in this picker closes it and keeps the text in the chat box.
6. **Settings rows save on Enter but the footer says "Esc cancel"** (live). Permission mode went `unrestricted` to `ask`, Esc,
   reopened: still `ask`, and `settings.json` holds it.
7. **Esc twice (to back out) opens the Session Tree** (live; setting "Double-escape action: tree"). In an empty session it prints
   "No entries in session", which explains nothing.

## 1. Matrix

Move = `↑↓` unless stated. "-" = none.

| Screen | Title | Choose | Back / close | Search | Delete / confirm | Footer (as shown) | Count / step | Result or empty text |
|---|---|---|---|---|---|---|---|---|
| First start | "How should Typo start?" | Enter select | "Esc cancel" | - | - | `↑↓ move   Enter select   Esc cancel` | - | - |
| Trust (start) | "Trust this folder?" | Enter save | "Esc cancel" | - | - | `Enter save` | - | - |
| `/trust` | "Project trust" | Enter save | "Esc cancel" | - | - | `Enter save` | - | - |
| Colour wizard | "Welcome to Typo · Color Mode (1/7)" | Enter save | "Esc skip" | - | - | `Enter save   Esc skip   ↑↓ preview   c color-blind: off` | (1/7) | - |
| `/theme` | "Theme (6/10)" | Enter select | "Esc cancel" | none | - | standard | (6/10) | "Theme: x" |
| `/thinking` | "Thinking Level" | Enter select | cancel | none | - | `+ Ctrl+S set default` | - | - |
| Per-model thinking | "Per-Model Thinking Level (1/458)" | Enter select | "Esc back" | yes | - | standard | "Step 1 of 2" | "No matching models" |
| `/settings` | "Settings (1/42)" | Enter change | "Esc cancel" (already saved) | "Search:  type to filter" | - | `Enter change` | (1/42) | "No matching settings. Ctrl+U clears the search." |
| `/model` | "Select model (1/458)", tabs "[ OpenRouter ]  + Add provider" | Enter select | cancel | yes | - | `←→ provider   Ctrl+S set default` | (1/458) | "No matching models. Ctrl+U clears the search. ← opens + Add provider." |
| `/scoped-models` | "Model Configuration (1/458)" | Enter toggle | "Esc close" | yes | - | `Enter toggle   Ctrl+S save   Esc close` | (1/458) | "No matching models" |
| `/login` | "Connect a provider (1/129)" | Enter select | "Esc cancel" | "type a name or paste an address" | - | standard | (1/129) | "+ Not in the list. Add it by its address" |
| Method menu | "Connect OpenRouter" / "Connect FreePi" / "Sign in to OpenAI Codex" / "Connect Amazon Bedrock" | Enter select | "Esc cancel" (goes back) | - | - | standard | - | - |
| Key entry | "API key · OpenRouter" | Enter save / Enter next | "Esc cancel" (goes back 2) | - | - | `Enter save   Esc cancel` | - | "The provider rejected this key. Paste another one, or press Esc." |
| Browser sign-in | "Sign in to OpenRouter" | Enter submit | "Esc cancel" (goes back) | - | - | `Enter submit   Tab copy link   Esc cancel` | - | "Waiting for your browser" |
| Copilot | "Connect GitHub Copilot" | Enter save | cancel | - | - | `Enter save` | - | - |
| Add address | "Add a provider" | Enter next | cancel | - | - | `Enter next   Esc cancel` | - | "Addresses start with https:// or http://..." |
| Endpoint options | "Options" | Enter select | "Esc cancel" (goes back) | - | - | standard | - | - |
| Endpoint models | "Choose a model · Ollama" | Enter select | cancel (goes back) | none | - | standard | - | "Save all, keep my current model" |
| Unreachable | "Nothing answered" | Enter select | cancel | - | - | standard | - | good, see section 6 |
| Add model ID | picker, then "Add a model · FreePi" | Enter save | cancel | picker only | - | `Enter save` | - | - |
| `/provider` | "Your providers" / "Providers" | Enter select | cancel | - | via submenu | standard | - | "✓ in use" |
| Provider menu | "Ollama" | Enter select | "Esc cancel" | - | "Are you sure?" | standard | - | "Removed Ollama. Choose another model with /model." |
| External agents | "Claude Code" | Enter select | "Esc cancel" (goes back) | - | "Turn off" | standard | - | - |
| `/logout` | "Log out of a provider" | Enter select | cancel | - | **none** | standard | - | "Removed stored API key for Mistral. ..." / "No stored credentials to remove. ..." |
| Generic confirm | "Are you sure?" | "Enter confirm" | "Esc cancel" | - | yes | `Enter confirm   Esc cancel` | - | - |
| `/resume` | "Resume Session (1/1)" | Enter open | cancel | yes; Tab changes folder | Ctrl+D, "Delete session?" `Enter delete   Esc cancel` | two key rows | (1/1) | "No sessions in this folder. Tab shows all." / "No sessions found" |
| `/tree` | "Session Tree   default (7/7)" | Enter navigate | cancel | yes | - | extra key row | (7/7) | "No matching entries" / "No entries in session" |
| `/fork` | "Fork from Message (2/2)" | Enter fork | cancel | - | - | `Enter fork` | (2/2) | "No messages to fork from" |
| `/agent`, `/mode` | "Select Agent Mode (/agent)" | Enter select | cancel | - | - | standard; current = "(active)" | - | - |
| Tool approval | "Allow bash to run this command?" | Enter choose | "Esc deny" | - | - | `Enter choose   Esc deny` | - | "You denied this, so it did not run." |
| `/permissions` | "What may Typo do without asking?" | Enter select | cancel | - | - | standard; "✓ ask" | - | "Permission mode: ask. Lasts until you exit; ..." |
| Panel Permissions | tab | S keep for next time | "Esc chat" | - | rules | `↑↓ move   S keep for next time   1-7 or ←→ section   Esc chat` | - | radio "● ... on" |
| Panel Now | tab | Enter output | "Esc chat" | - | X stop, "Stop this command?" `Enter stop   Esc go back` | `X stop` | - | "Nothing is running" |
| Panel Agents, `/tasks` | tab | - | "Esc chat"/"Esc back" | - | x, "Stop <name>?" `Enter stop   Esc keep working` (source `interactive/tasks.rs:758`) | | - | "No agents yet." + example |
| Panel Changes | tab | Enter diff, Space stage | "Esc chat"/"Esc back" | - | - | `C commit all` | - | "This folder is not a git repository." |
| Commit | "Commit all 3 files on main: what changed?" | "Enter commit" | cancel | - | - | `Enter commit   Esc cancel` | - | - |
| Panel Schedule | tab | N new (closes panel, fills `/loop`) | "Esc chat" | - | X delete, `Delete "x"?` (source) | `N new` | - | "Nothing is scheduled." |
| Panel MCP | tab | - | "Esc chat" | - | - | | - | "No MCP servers yet." |
| Panel Skills | tab | Enter read, U use in chat | "Esc chat"/"Esc back" | "/ find", "Find:" | - | `Enter read   U use in chat   / find` | "78 more (↑↓)" | `Nothing matches "zzzz".` |
| `/shells` list | "Background Shells" (no box) | Enter inspect | "Esc close" | - | x, **none** | `↑↓ select · Enter inspect · x stop · Esc close` | - | "No background shells yet. ..." |
| `/shells` detail | "sleep 600" | - | 3 ways | - | x, none | `← to go back · x to stop · Enter/Space to close · Esc to close` | - | "No output yet" |
| `/bug` | "Report a bug" | Enter submit | cancel | - | - | `Shift+Enter new line   Enter submit   Esc cancel` | - | "Bug report cancelled" |
| `/card` | full screen | any key | any key | - | - | "Press any key" | - | - |

Words: **provider** is also "server" (logout empty text), "stored credentials". **Sign in**: Connect, Sign in, Log out, Sign out,
Remove, `/connect`, `/disconnect`. **Key**: "API key", "token", "credentials", "Bearer token". **Model**: consistent.
**Agent**: `/agent` = persona ("Agent Mode"), `/agents` = external CLIs, `/tasks` `/subagents` panel "Agents" = running workers,
"External coding agents" / "harnesses". **Task**: `/tasks` shows agents; `/todo` is the task list; `/jobs` and `/shells` are both
background commands. **Session**: consistent.

## 2. Rules (12, each testable)

Each picks the pattern that is already most common.

1. **Footer:** `↑↓ move   Enter <verb>   <extra keys>   Esc <word>`, three spaces, no `·`, no "to", key names capitalised.
2. **Esc word tells the truth:** `Esc back` if a previous screen reappears; `Esc close` if changes are already saved;
   `Esc cancel` if it closes and discards; `Esc deny` only on approvals. (`interactive/settings/theme.rs:204 back_hint` exists.)
3. **Esc goes back exactly one screen.**
4. **Anything that removes, stops, deletes or signs out asks first.** Title `<Verb> <thing>?`, footer `Enter <verb>   Esc cancel`.
5. **One word per action:** Connect / Remove for providers and keys; Sign in / Sign out only for accounts; "Add a provider"
   only for the custom-address screen. Never "Log out".
6. **Titles:** sentence case, subject after ` · `, no slash command in brackets.
7. **`(n/m)` only when the list does not fit on screen.** Steps are written "Step n of m".
8. **Empty state:** `No <things> <yet|match>. <key or command that fixes it>.`
9. **Result messages:** full sentence, names the thing, ends with a period. Errors say what to do next.
10. **One sentence per unmet requirement**, naming one command.
11. **Every list longer than 8 rows has `Search:  type to filter`** and says `No <things> match. Ctrl+U clears the search.`
12. **Same marks and values everywhere:** cursor `→`; current item `✓` before the name; switches show `on`/`off`.

## 3. Violations and replacement text

### Rule 1, footer (5)
- `interactive/shells.rs:432` `↑↓ select · Enter inspect · x stop · Esc close` to `↑↓ move   Enter inspect   X stop   Esc close`
- `interactive/shells.rs:370` `← to go back · x to stop · Enter/Space to close · Esc to close` to `← back   X stop   Esc close`
- `interactive/settings/theme.rs:642-650` `Enter save   Esc skip   ↑↓ preview   c color-blind: off` to `↑↓ preview   Enter save   C color-blind: off   Esc skip`
- Bug editor `Shift+Enter new line   Enter submit   Esc cancel` to `Enter submit   Shift+Enter new line   Esc cancel`
- `modal`/`/card` `Press any key` to `Press any key to close`

### Rule 2, Esc word (10 screens)
`Esc cancel` to `Esc back`: method menus (`interactive/auth.rs:948`), key entry (`interactive/provider_setup.rs:205`), browser
sign-in (`interactive/sign_in.rs:259`), endpoint "Options" (`provider_setup/setup.rs:144`), endpoint model list, provider menu
(`provider_setup.rs` `provider_menu`), external-agent screens. `Esc cancel` to `Esc close`: settings (`session_picker.rs:1441`).
`Esc go back` to `Esc cancel` (`interactive/panel/mod.rs:692`). `Esc keep working` to `Esc cancel` (`interactive/tasks.rs:758`).

### Rule 3, one step (2)
- Key entry returns to the method menu when there was one (now: provider list).
- Provider menu, "Choose a model", Esc returns to the provider menu (now: closes all; `provider_setup.rs` `Do::Models`).

### Rule 4, confirm (5)
- `/logout` (`auth.rs:1193`): add `Remove the Mistral key?` / `Enter remove   Esc cancel`. Live.
- `/shells` x (`interactive/shells.rs:95-112`): `Stop this command?` / `Enter stop   Esc cancel`, as the panel does. Live.
- `/workflow delete <name>` (`interactive.rs:2758`): `Delete "<name>"?`. Source.
- `/codemode delete <name>` (`codemode/library.rs:163`): same. Source.
- `session_picker.rs:680` title `Are you sure?` to `Remove Ollama?` / `Sign out of FreePi?`; hint `Enter confirm` to
  `Enter remove` / `Enter sign out` (callers `provider_setup.rs:1128,1144`, `auth.rs:288`). Live.

### Rule 5, words (6)
- `auth.rs:1193` `Log out of a provider` to `Remove a provider`
- `auth.rs:1208` `Logged out of {name}` to `Signed out of {name}.`
- `session_picker.rs:1075,1187` `+ Add provider` to `+ Connect a provider`
- `interactive/auth.rs:889` `+ Another provider, by URL or name` and `session_picker.rs:1673`
  `+ Not in the list. Add it by its address` to one label: `+ Add by address or name`
- `auth.rs:188` `Connect your API key` to `Connect a provider`; `auth.rs:255` `Remove which connected API key?` to `Remove a key`
- `editor_completion.rs:110` "Remove provider authentication" to "Remove a provider's key or sign-in"

### Rule 6, titles (8)
`Select model` (ok); `Model Configuration` (`scoped_models.rs:118`) to `Models for Ctrl+P`; `Per-Model Thinking Level`
(`settings_thinking.rs:147`) to `Thinking level · per model`; `Thinking Level` (`session_picker.rs:1371`) to `Thinking level`;
`Select Agent Mode (/agent)` (`interactive.rs:3048`) to `Agent mode`; `Resume Session` (`session_picker.rs:2042`) to
`Resume a session`; `Fork from Message` (`:847`) to `Fork from a message`; `Session Tree   default` (`interactive/tree.rs:457`)
to `Session tree · default`; `Options` (`provider_setup/setup.rs:144`) to `Options · <provider>`.

### Rule 7, counters (5 seen)
Drop `(n/m)` when everything fits: colour wizard `(1/7)` (reads as "step 1 of 7"), `Theme (6/10)`, `Fork (2/2)`,
`Resume Session (1/1)`, search results `(1/1)`/`(1/2)`.

### Rule 8, empty states (10)
| Now | Replace with | Where |
|---|---|---|
| `No entries in session` | `No messages yet. Send one, then /tree shows its branches.` | `interactive/tree.rs:699` |
| `No messages to fork from` | `No messages yet. Send one, then /fork can branch from it.` | `interactive.rs:2195` |
| `No matching entries` | `No entries match. Ctrl+U clears the search.` | `interactive/tree.rs:511` |
| `No matching models` | `No models match. Ctrl+U clears the search.` | `scoped_models.rs:192`, `settings_thinking.rs:168` |
| `No sessions found` | `No sessions match. Ctrl+U clears the search.` | `session_picker.rs:1997` |
| `Todo list is empty.` | `No todos yet. Add one with /todo add <title>.` | `tasks_loop.rs:317` |
| `No active in-session loops / cron jobs.` | `Nothing is scheduled. Add one with /loop 30m <prompt>.` | `tasks_loop.rs:1084` |
| `No background jobs in this session.` | `No background jobs yet.` | `freepi/jobs.rs:382` |
| `No active goal.` | `No goal yet. Start one with /goal <objective>.` | `interactive.rs:1954`, `turn_input.rs:1038` |
| `/goal` also prints `Todo list is empty.` | delete that second line | `interactive.rs:1947` |

### Rule 9, result messages (12)
Add the period: `Copied last agent message to clipboard` (`interactive.rs:1356`; also say "Copied the last reply."),
`Session name set: x` (`:2295`, `turn_input.rs:556`), `New session started` (`:2278`), `Resumed session` (`:1777`, say
`Resumed "my first".`), `Cloned to new session` (`:2234`), `Session exported to: <file>` (`:1531`), `Import cancelled`
(`:1567`), `Bug report cancelled` (`interactive/bug.rs:174`). Name the thing: `Stopped.` (`panel/mod.rs:664`) to
`Stopped sleep 600.`; `Deleted.` (`panel/mod.rs:672`) to `Deleted "<name>".`. `Remove Ollama? Typo forgets its key, address
and saved models.` when Ollama has no key: list only what exists (`provider_setup.rs:1134`).
`Save all, keep my current model` with no current model: `Save all, choose later` (`provider_setup/setup.rs:397`).

### Rule 10, requirements (5 texts for one thing, all live)
All to `This needs FreePi. Run /free on.` (or `/login free-pi` when not signed in):
`interactive.rs:1494` "This command is for FreePi. Run /free on to switch to it.";
`:1464` "Use /free to select your FreePi account first."; `:1453` "Use /free to switch to a FreePi account first.";
`interactive/freepi.rs:194` "Connect to FreePi to share a session.";
`interactive.rs:936` "FreePi is not signed in yet. Run /login free-pi ... or /login guest ...".

### Rule 11, search (3)
"Choose a model · Ollama" (a server can list hundreds), `/theme` (10 rows), panel Skills (`/ find` then `Find:`; change the
label to `Search:`).

### Rule 12, marks and values (4)
- `interactive/shells.rs:410` cursor `▸ ` to `→ `.
- `interactive.rs:3027-3034` `default (active)` to `✓ default`.
- `session_picker.rs` "Your providers" `Ollama  ✓ in use` to `✓ Ollama  in use` (same in the connect list).
- `interactive/settings.rs:15` `BOOLEANS = ["true","false"]` display as `on`/`off` (stored value unchanged).

## 4. Friction per journey (keys counted from the chat box; "live" unless noted)

| Journey | Now | Needed | Verdict |
|---|---|---|---|
| Add a local server (Ollama) | `/login` Enter, `ollama`, Enter, Enter = 4 | 4 | minimal |
| Add a custom endpoint | `/login` Enter, paste URL, Enter, key or blank Enter, pick model Enter = 5 | 5 | minimal |
| Add a known key-only provider | `/login` Enter, name, Enter, paste, Enter, pick model = 6 | 5 (`/login mistral`) | acceptable |
| Add a known account-or-key provider | same plus method menu = 7 | 7 | acceptable; Esc from the key screen loses a level |
| Same via `/provider` | `/provider` Enter, Down, Enter, then the above = +2 | 0 extra | the extra level is only needed to manage providers |
| Change permission mode | `/permissions`, choose = 2; settings row cycles blind | 2 | remove the settings row or open the same picker |
| Remove a provider | `/provider`, pick, Remove, Enter = 4 | 4 | good |
| Stop a background command | `/shells`, `x` = 2 (no confirm) | 3 | add confirm |
| First run to chat | start choice, trust, colour picker, provider picker | provider first | acceptable; the colour picker could wait (`/theme` exists) |

Simpler "add a provider": `/login` is the only door. Picker: type a name or paste an address, Enter; (method menu only when
both exist); paste key; pick model; done. `/provider`, `/model` "+ Connect a provider" and `/connect` all open exactly this.

## 5. Duplicated or removable
- Four ways to add: `/login`, `/provider` "+ Connect a provider", `/model` "+ Add provider", `/connect`. Keep `/login`; others call it.
- Four ways to remove: `/logout`, `/provider` Remove, `/provider remove`, `/disconnect`. Behave differently (no confirm, confirm, refuses while in use). Keep one function.
- `/usage`, `/session`, `/status` print the same block (live for `/usage` and `/session`; the help calls `/usage` "Credits and session cost"). Make `/usage` cost only, drop `/status`.
- Aliases to hide from help: `/clear`=`/new`, `/rename`=`/name`, `/todos`=`/todo`, `/mode`=`/agent`, `/subagents`=`/tasks`, `/wf`, `/setup`.
- `/shells` drawer repeats panel "Now" with different keys, look and safety. Make `/shells` open the panel, as `/tasks` does, and delete the drawer.
- Permission mode is in three places (`/permissions`, panel 7, settings) with two vocabularies (`unrestricted` / "Run everything without asking").
- Settings "Theme" and "Default thinking level" show `›`; other rows that open something should too, or none.
- Settings has 42 rows in one list; "Editor padding", "Output padding", "Clear on shrink", "Show hardware cursor", "Terminal progress" could sit under "Advanced ›".

Also seen: `/d` with no recap to dismiss is sent to the model as a prompt (live); it should say "Nothing to dismiss."
`/dream` on a non-FreePi model starts a model turn although `/help` describes it under "On FreePi use ...".

## 6. Already good, keep
- One boxed modal style, title in the border, footer separated by a rule, on about 30 dialogs.
- "Nothing answered": says what failed and offers Try again / Change the address / Type a model ID / Save without a model.
- "The provider rejected this key. Paste another one, or press Esc." and the address error with an example.
- Local server in four keystrokes; the picker accepts a name or a pasted address.
- Panel empty states teach the next action with an example.
- Confirmations say what is forgotten and that it can be redone.
- Approval dialog: shows the command, why it asks, and "Esc deny".
- Unknown command: `Unknown command "/nosuch". Type /help to see available commands.`
- `/model` empty search names the key that clears it.

## 7. Not reached
FreePi signed-in screens (guest or account, credits, hive, drive, dream apply, rooms, `/buy-credits`, ads); completing any
browser or device-code sign-in; a real key through the key screen (`paste-key` had no key); plan approval and ask-user dialogs;
panel Agents with running agents and its stop/message dialogs (source only); schedule new/delete and MCP with a server; llama
screens; `/import` with histories; extension UI; mouse; narrow widths except `/resume` at 60x20 (fine).

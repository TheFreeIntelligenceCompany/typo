# dee: first-time user, Typo 0.1.26 (2026-12-23)

Shots are in `/tmp/ux-kit/users/dee/shots/` (names below, `.png`).
`ux` = `~/develop/typo-lab/naive/ux dee`. Total spent in the two sessions with prompts: about $0.04.

## 1. Steps

Each row: what I saw / wanted, the key I chose and why, Clear?, and what happened.

| # | See | Want | Next (why) | Clear? | What happened |
|---|-----|------|-----------|--------|---------------|
|1|"Trust this folder?" dialog|get in|Down Down Enter (arrows shown)|yes|Main screen. The list of "This folder contains" skills confused me|
|2|Welcome box, footer|which model, cost, spent|read it|partly|Model and $0.000 spent shown. No price|
|3|Editor|see models|`/model` Enter (banner)|yes|Picker, 458 models, no prices|
|4|Picker|find a cheap one|type `cheap`|no|2 unrelated Cohere models|
|5|Picker|find a free one|type `free`|yes|15 `:free` models|
|6|Editor|see cost|`/cost` (habit)|no|Top suggestion was skill:runpod-cost-audit|
|7|Editor|see cost|`/usage` (list)|partly|Session info. No cost line at $0, no price|
|8|Chat|ask the price|typed the question|no|The model said it was Claude at $3/$15. It was moonshotai/kimi-k2.6|
|9|After a turn|spent so far|`/usage`|yes|"Cost Total: $0.004"|
|10|Editor|cheaper model|`/model gemma` Enter|partly|Switched at once. I did not know if it was cheaper|
|11|Editor|free, then back|`/model :free`, `/model kimi k2.6`|yes|Both switched. Footer now "thinking off", was "medium"|
|12|Picker|default for next time|Ctrl+S (hint "set default")|yes|"Default model: ..." and the current model changed too. Survived restart|
|13|Editor|favourites|`/fav`|no|Two unrelated skills|
|14|Command list|favourites|`/scoped-models` ("cycling")|no|All 458 ticked|
|15|Model Configuration|keep 3|Ctrl+X, search, Enter, Ctrl+S|partly|"Model selection saved". A later Enter on a ticked row removed Kimi|
|16|Editor|jump between them|Ctrl+P (from that description)|partly|"Switched to ..." works|
|17|Editor|think harder|`think harder` typed, then Shift+Tab (guess)|no|Shift+Tab cycled "Thinking level: ..."|
|18|Editor|see the levels|`/thinking`|yes|Clear dialog with token sizes|
|19|Chat|what high changes|asked 17*23|partly|Reasoning shown. Cost went $0.004 to $0.034|
|20|Picker|search after saving favourites|`cluade`, `gemni`, `google`|no|All "No matching models" (scope was 2 models)|
|21|Picker|search all|Tab ("Tab switch")|no|google 61, gemni 53, antropic 30, "open ai" 82, cluade 0, xqzvbn 0|
|22|Editor|settings|`/settings`|yes|42 rows with a description each|
|23|Settings|change three|type name, Enter|yes|Values cycle. No "saved" note|
|24|Settings|leave without keeping|Esc ("cancel")|no|Change was kept|
|25|Restart|saved?|quit, start|yes|Kept. I undid them and they stayed undone|
|26|Settings|per-model thinking|Enter on the "›" row|yes|"Step 1 of 2: choose a model"|
|27|Theme picker|try all|`/theme <name>`|yes|All applied. Arrows preview live|
|28|Theme picker|automatic|Enter on automatic|yes|Light/Dark/Apply dialog|
|29|Editor|help|`/help`|partly|Long text pasted into the chat, ends at the bottom|
|30|Editor|shortcuts|`/hotkeys`, PageUp|yes|Full list. Some key names cut with "…"|
|31|Editor|all commands|`/`, Down|partly|5 rows at a time, 185 entries, no count|
|32|Editor|guess a command|`/shortcuts` Enter|yes|'Unknown command "/shortcuts". Type /help...'|
|33|60x18 picker|repeat goal 1|`/model`, Tab, `free`, Enter, Ctrl+P, `/usage`|partly|Works. Default hint and model names are gone|
|34|60x18 settings|repeat goal 4|three changes, restart, undo|yes|Readable, saved, restored|
|35|60x18 help|repeat goal 6|`/help`, `/hotkeys`, `/`|partly|Readable, much scrolling|

## 2. Problems, worst first

No blockers. 7 major, 16 minor.

### M1. After saving favourites, `/model` cannot find anything else (major)
Screen: `Scope: scoped   Tab switch` / `No matching models. Ctrl+U clears the search. ← opens + Add provider.`
Repro: `ux type /scoped-models; ux key Enter C-x; ux type haiku-4.5; ux key Enter C-s Escape; ux type "/model google/gemma-3-12b-it"; ux key Enter`
Hurt: anyone with favourites believes the model does not exist, even when typing its exact ID. Shot `20-none`.
Fix: when the scoped search is empty, search all. Or say: `Not in your favourites. Press Tab to search all 458 models.` Rename `Scope: scoped` to `Showing: favourites (2)   Tab: all models`.

### M2. No price anywhere (major)
Screen: picker rows are only `id  Name`; `/usage` shows only `Cost Total: $0.004`.
Repro: `ux type /model; ux key Enter`
Hurt: nobody can choose "a cheaper one". Shot `03-model`.
Fix: add a column `$0.60 in / $2.50 out per 1M` (or `free`), and a `/usage` line `Model price: $X in / $Y out per 1M tokens`.

### M3. The assistant states the wrong model and price (major)
Screen: `...if you mean Claude (the model answering you), it costs roughly $3 per million input tokens and $15 per million output tokens via Anthropic's API.` Footer: `moonshotai/kimi-k2.6`.
Repro: `ux type "what does this model cost? answer in one sentence"; ux key Enter`
Hurt: a user believes it, and is wrong about both the model and the bill. Seen once. Shot `07-done`.
Fix: tell the model, in its instructions, its provider, ID and price, and to use those.

### M4. `/cost` leads to a Runpod skill (major)
Screen: `→ skill:runpod-cost-audit  [p] Read-only Runpod spend audit...`
Repro: `ux type /cost; ux key Tab` gives `/skill:runpod-cost-audit`. I did not press Enter, so running it is not verified.
Hurt: the most natural word for "what have I spent" offers to start an unrelated agent task. `/price` offers a Cloudflare skill.
Fix: make `/cost` and `/price` aliases of `/usage`. Rank built-in commands above skills, and do not auto-select a skill on a fuzzy match.

### M5. Thinking level is silently reset to off (major)
Screen: footer `anthropic/claude-haiku-4.5 • thinking off` (was `• medium`).
Repro: `ux type "/model google/gemma-3-12b-it"; ux key Enter Tab Enter; ux type /model; ux key Enter; ux type haiku-4.5; ux key Enter` (Tab only needed with favourites saved).
Hurt: visiting a model without thinking makes every later answer shallower. Shot `60-thinkoff`.
Fix: remember the chosen level and restore it. At minimum print `Thinking: off (gemma-3-12b-it has no thinking). Returns to medium on models that do.`

### M6. Settings say "Esc cancel" but every change is already saved (major)
Screen: `↑↓ move   Enter change   Esc cancel`
Repro: `ux type /settings; ux key Enter; ux type transport; ux key Enter Escape` leaves `"transport": "sse"` in settings.json.
Hurt: someone who pressed Enter to "look" and then Esc keeps a change they think they threw away. Shot `22-settings`.
Fix: `↑↓ move   Enter change (saved at once)   Esc close`. Show the default next to a changed value.

### M7. Favourites are not findable, and easy to get backwards (major)
Screen: `scoped-models  Enable/disable models for Ctrl+P cycling`; `Model Configuration` with all 458 ticked.
Repro: `ux type /fav` shows two hyperframes/cloudflare skills. `ux type /scoped-models; ux key Enter Enter` UNticks the first model.
Hurt: I had to guess the command, then Enter (which selects everywhere else) removed a model from my list. Shots `12-scoped`, `13-scoped3`.
Fix: rename to `/favorites  Pick your short list of models (Ctrl+P switches between them)`; title `Favourite models`; start with none ticked; show `3 chosen`; hint `Enter add/remove`.

### m1. Switching model can make the next reply far more expensive, with no warning
`$0.004` before, `$0.034` after one "391" on haiku (footer `W24k`). Shot `19-high`. Fix on switch: `Next message re-sends 24k tokens to the new model (about $0.03).`

### m2. Thinking levels do not say cost or speed; Shift+Tab is only in help
`high  Deep reasoning (~16k tokens)`. Shot `18-thinkingcmd`. Fix: `Deep reasoning (~16k tokens, slower, costs more)`; footer `medium (Shift+Tab)`.

### m3. At 60 columns the picker loses "Ctrl+S set default", "↑↓ move" and model names
`←→ provider   Enter select   Esc cancel`. `ux start 60 18; ux type /model; ux key Enter`. Shot `51-small-model`. Fix: two hint lines, or `Enter use  ^S default  Esc close`.

### m4. Search gaps
`cluade` finds nothing (`gemni` works). `cheap` returns two Cohere models. Fix: allow swapped letters; `No match for "cluade". Did you mean claude?`

### m5. "Ctrl+S set default" also switches the current model
Fix: `Ctrl+S use + set default`.

### m6. Footer codes are unexplained
`↑323 ↓849 R37k W24k CH0.0% $0.034 11.8%/200k (auto)`. Fix: explain them in `/usage`, or write `spent $0.034 · context 12% of 200k`.

### m7. "light" theme on a dark terminal stays dark and is the weakest to read
Description `Light palette, terminal background`. Measured contrast on the test background #111: file names 3.4, heading 3.7, URL 3.8. `system` URL 3.9. All other themes' text measured 4.5 or higher (borders not measured). Not tested on a light terminal background. Shot `32-light`. Fix: `light   For terminals with a light background`, and warn or paint the background if the terminal is dark.

### m8. Old "Theme: x" lines keep the old theme's colour
On freepi-day, `Theme: obsidian/ember/nord` are pale on white. Shot `32-freepi-day`. Fix: colour them with the current theme.

### m9. The `/` list is 185 entries, 5 rows, no count
102 are skills. `/gift`, `/setup`, `/q` appear in `/help` but were not in the list I walked. Shot `57-small-slash`. Fix: `(1/185) ↑↓ more`, built-ins grouped before skills.

### m10. Command names that are duplicates or make no sense
See section 2a. Fix: hide aliases from the list.

### m11. Settings values only cycle forward
Undoing Autocomplete max items 5→7 took 5 more Enters (10, 15, 20, 3, 5). Fix: `←→ change`.

### m12. Trust screen says the folder contains skills from elsewhere
`This folder contains: · 95 skills from ~/.agents/skills` for an empty project. Shot `01-start`. Fix: `Trusting also loads:`.

### m13. Help is pasted into the chat and shortcut names are cut
You land at the bottom and PageUp. `/hotkeys` shows `Option+Left/Ctrl+Left/Optio…` at 100 columns. Shot `42-hotkeys`. Fix: a searchable scrolling panel; wrap key names.

### m14. Unsaved favourites are thrown away by Esc without a word
Hint `Esc close` under `Unsaved changes (Ctrl+S)`. Repro: toggle a row, Esc, reopen. Fix: `Esc discard changes` while unsaved.

### m15. Two names for keys and odd help lines
Help says `Option+Enter Submit when idle`; settings say `Alt+Enter queues follow-up messages`; `/copy-code` says `Alt+C`, hotkeys `Option+C`. `/hive, /remote, /d  Share a session, link Telegram or dismiss the yearly recap` puts three unrelated things on one line. Fix: use Option on macOS; one command per line.

### m16. Theme preview hides the chat
The picker blanks the screen, so you only see the picker in the new colours. Shot `33-preview`. Fix: keep the conversation visible behind it.

## 2a. Command list (goal 6)

- Duplicates: `/status`=`/session` (and `/usage`), `/rename`=`/name`, `/todos`=`/todo`, `/subagents`=`/tasks`, `/wf`=`/workflow`, `/mode`=`/agent`, `/quit`=`/exit`; `/new` vs `/clear` read the same.
- Look like duplicates: `/shells` vs `/jobs` (both "background"); `/agents` vs `/agent` vs `/tasks` vs `/panel`; `/provider` vs `/login`; `/reload` vs `/reload-app`; `/trust` vs `/permissions`; `/free` vs `/freehand`; `/fork` vs `/clone` vs `/tree`.
- Made no sense to me: `/card` ("Show a Freepi card"), `/d` ("Dismiss the FreePi year recap"), `/hive`, `/dream`, `/freehand`, `/codemode`, `/secret-shield`, `/spend-bonus-credits`, `/close-other-session` ("session lease"), `/llama`, `/journal`, `/loop` vs `/goal`.
- Would never find: `/scoped-models` (favourites), `/thinking` if I searched "effort", `/theme` if I searched "color", `/hotkeys` if I searched "shortcuts", `/usage` if I searched "cost", "price", "balance" or "money".
- `/theme` description lists 7 names; the picker also has automatic, freepi-day is listed but `dark` and `light` are not.

## 2b. Settings, all 42 (goal 4)

"Yes" = I understand it and what would change.

| Row | Understand? | What would change |
|---|---|---|
|Auto-compact|yes|old chat is summarised when too big|
|Idle compaction|partly|"work log", "cache expiry" unexplained|
|Free Mode at startup|no|"FreePi" is not explained; description says "/free now"|
|Color-blind friendly colors|yes|added lines blue|
|Auto-resize images|yes|large images shrunk|
|Block images|yes|no images sent|
|Skill commands|partly|skills appear as /skill:name|
|Show hardware cursor|no|"IME support"|
|Editor padding|yes|side margin of editor and footer|
|Output padding|yes|side margin of messages|
|Autocomplete max items|yes|height of `/` list|
|Clear on shrink|no|cannot picture it|
|Terminal progress|no|"OSC 9;4"|
|Steering mode|no|"steering messages" unexplained|
|Follow-up mode|partly|queued messages, one or all|
|Transport|no|auto/sse/websocket/websocket-cached, no reason to pick|
|HTTP idle timeout|partly|how long to wait on a stalled reply|
|Cache warming|no|"continuation stays profitable"|
|Hide thinking|yes|reasoning hidden|
|Sound level|yes|off/on/max|
|Cache miss notices|no|"provider recovery diagnostics"|
|Collapse changelog|yes|shorter update notes|
|Quiet startup|partly|value "header" is odd for a "quiet" switch|
|Install telemetry|no|"(no-op in typo)": a switch that does nothing; remove it|
|Default project trust|yes|ask or not on new folders|
|Double-escape action|partly|"tree" not explained here|
|Tree filter mode|no|what /tree is|
|Default thinking level per model|yes|level per model|
|TUI mode|partly|fullscreen vs normal scrollback; "TUI" is jargon|
|Fullscreen exit output|partly|"resume-hint"|
|Fullscreen scrollbar|yes|scrollbar|
|Fullscreen copy on select|yes|auto copy|
|Fullscreen wheel scrolling|yes|wheel speed|
|Theme|yes|colours|
|Service tier / Fast mode|partly|faster, probably costs more, not said|
|Max subagent depth|no|"spawned subagents"|
|Workspace peer bus|no|"peer bus"|
|Hot reload policy|no|"reload_harness / save_capability"|
|Allow self binary exec|no|"mode=exec"|
|Fullscreen bottom margin|yes|blank rows|
|Show response stats|yes|speed/time line|
|Permission mode|yes, except "System-1 classifier"|what the agent may do unasked. Default "unrestricted" is the last row of 42|

## 3. Already clear, keep it
- `/model <part>` with a live suggestion list; `:free` in model IDs.
- Footer shows model, spend and thinking level; `/usage` breaks down tokens and cost.
- `/thinking` dialog with one line per level.
- Ctrl+S "set default" and `Model selection saved`; defaults survive restart.
- A one-line description under every setting; settings search; settings fit 60x18.
- Theme picker descriptions, live preview, automatic dialog; contrast of the named themes.
- `Unknown command "/shortcuts". Type /help to see available commands.`
- `/hotkeys` is complete and well grouped.

## 4. Would I keep using it?
Probably yes: switching models, thinking and themes work and are quick. I would have doubted it when the assistant told me it was Claude at $3/$15 while the footer said Kimi, and given up on favourites when "google" returned "No matching models" after I had saved my short list. Not knowing any price is what would push me back to a tool that shows it.

# J2: Switching models mid-task and keeping a favourite set

Stories: STORY-010 (`/model`), STORY-011 (`/scoped-models`, cycling, thinking).
Evidence: `catalog.md:839-909`, `src/session_picker.rs:1060-1330`, `src/interactive.rs:1019-1160,1556-1625`,
`src/interactive/scoped_models.rs`, `src/terminal.rs:977-1008`, and captures in
`/private/tmp/claude-501/s/838772252675/scratchpad/vis/vb/` (`model-100x30.png`, `model-search-100x30.png`,
`scoped-100x30.png`, `set-think-100x30.png`). Typo was not run. Every claim is marked **measured** (read in code or seen in a
capture) or **suspected** (inferred, not observed).

## Friction Scorecard

| Goal | Ideal | Actual | Note |
|---|---|---|---|
| Switch to a known model for this session | 1 (`/model id`) | 1 | Exact `provider/id` or unambiguous id skips the picker (`interactive.rs:1112`, catalog "Exact direct switch"). **Measured.** |
| Switch via picker to an in-scope model | 2 (open, Enter) | 2 to 4 (`Ctrl+L`, optional type, optional `←→`, Enter) | Search jumps to the best tab, so tabs are rarely needed (commit 1aaf2b2). **Measured** (`model-search-100x30.png` shows the query `claude son` selecting rows under one tab). |
| Pick an out-of-scope model | 3 | 4 (`Ctrl+L`, `Tab`, type, Enter) | One extra decision, the scope toggle. Only shown when a scope exists (`session_picker.rs:1161`, `has_scope`). **Measured.** |
| Make a model the default | 2 | 2 (`Ctrl+L`, `Ctrl+S`) | Good: Enter versus Ctrl+S distinction is on the hint bar (`session_picker.rs:1288`). **Measured.** |
| Build a favourite cycling set | 4 to 5 | 8+ (STORY-011 keyboard path: open, `Ctrl+X`, search, Enter, `Ctrl+U`, search, Enter, reorder, `Ctrl+S`, `Esc`) | Start state is "everything on"; user must clear first. **Measured** (`scoped-100x30.png` shows every model checked). |
| Cycle models | 1 key | 1 key (`Ctrl+P`) | Minimal. **Measured** (`keybindings.rs:166`). |
| Change thinking level | 1 key | 1 key (`Shift+Tab`), or `/thinking` plus select | Minimal. **Measured** (`keybindings.rs:165`). |

Other friction points:

- **Decisions a default could carry.** The scope toggle starts on "scoped" when a scope exists (`only_scoped = has_scope`, `session_picker.rs:969`). That is reasonable: most users want their favourites first. No change needed. **Measured.**
- **Re-entry.** `Ctrl+S` in `/model` also appends the model to `enabledModels` when it was outside the scope (catalog step 5). The user does not re-enter it in `/scoped-models`. **Measured** (story text; not re-verified in code).
- **Confirmations.** None. Switching is instant and undoable by switching back. **Measured.**
- **Dead ends.** `/model` with zero models opens provider setup rather than an error (`interactive.rs:1099-1117`). A tab with no match shows `No matching models in this provider tab (←→ switch tabs)` (`session_picker.rs:1217`), which offers the next action. **Measured.**
- **Hesitation: `/scoped-models` has no preview of what Ctrl+P will do.** Header says `Session-only. Ctrl+S to save to settings.` (`scoped-100x30.png`). The user cannot see the order cycling will follow except from list position. **Suspected.**

## Take-away Pass

**`/model` picker** (`model-search-100x30.png`)
- Title `Select model (6)`: the count is useful when searching. Keep.
- Tab strip: when only one provider is authenticated it shows `[ OpenRouter ]  + Add provider` (capture). Tabs help with several providers; with one provider the strip costs a row but carries the add-provider route. Keep; low cost.
- Descriptions column (`Anthropic: Claude Sonnet 4.5`): partly repeats the id (`anthropic/claude-sonnet-4.5`). Removable at no loss for users who search by id; useful for display names that differ from ids. **Suspected** low value.
- Ids keep the `anthropic/` prefix in the capture because the tab is OpenRouter. The code strips only the tab's own prefix (`session_picker.rs:1230-1240`). Correct, but the repeated `anthropic/` on every row is noise on an aggregator tab. **Measured.**
- `Scope:` row: absent in the capture (no scope configured), which is right. Appears only when it can be toggled. Keep.
- Hint bar: five verbs. `↑↓ select` can drop (every list is navigable by arrows). It is already dropped at narrow widths (`session_picker.rs:1290`). **Measured.**

**`/scoped-models`** (`scoped-100x30.png`)
- The footer holds 6 shortcuts across 2 lines (`Enter toggle`, `Ctrl+A`, `Ctrl+X`, `Ctrl+P provider`, `Alt+↑/↓ reorder`, `Esc close`) but no `Ctrl+S save`. Save is only in the header sentence. A user scanning the footer for how to save does not find it. **Measured.**
- `Ctrl+P` means "toggle provider" here and "cycle model" in the editor. Same key, different meaning in adjacent screens. **Measured** (`keybindings.rs:166` against the footer in the capture).
- Detail line `Model Name: Anthropic: Claude Fable 5` is the only place that shows the display name. Fine.

**`/thinking`** (`session_picker.rs:1575`)
- Picker with `✓` current and ` · default`, hint `Ctrl+S set default` from the shared `selection_hint` (`terminal.rs:1002`). One screen, one job. Minimal. **Measured.**
- `set-think-100x30.png` actually shows "Per-Model Thinking Level" from `/settings` (`settings_thinking.rs:145`), a separate, two-step screen ("Step 1/2"). That is a second place to set thinking levels. See Clarity.

## The Simpler Version

Current flow is close to ideal for switching and cycling. The favourite-set path is the long one. Proposed:

1. `Ctrl+L`, type a few letters, `Enter`: switch (unchanged; already minimal).
2. `Ctrl+L`, highlight, `Ctrl+S`: make default (unchanged).
3. Favourites: in `/model`, add a one-key "toggle in cycle set" (for example `Ctrl+F`) on the highlighted row, so a user can star models as they browse and never open `/scoped-models`. Keep `/scoped-models` for ordering and bulk edits.
4. `/scoped-models`: show `Ctrl+S save` in the footer, and open with enabled models first (or with an "only enabled" filter on) when a scope already exists. When no scope exists, the screen showing all models checked is accurate but forces `Ctrl+X` first. Offer the start state "nothing checked" for a user who has never set a scope.

Concrete changes:
- `src/interactive/scoped_models.rs` footer: add `Ctrl+S save`. Small. Not parity-sensitive for text, but Pi's `/scoped-models` footer text may be a parity target; check against Pi 1.0.0 before changing. **Parity-bound: verify.**
- `/model` in-picker favourite key: new feature, not in Pi. Optional. Saves about 5 steps for the favourites journey. **Suspected benefit**, not measured on users.
- Remove duplicated `anthropic/` prefix on aggregator tabs: cosmetic.

Parity-bound steps (do not remove): `Ctrl+L`, `Ctrl+P` / `Shift+Ctrl+P`, `Shift+Tab`, `/model`, `/scoped-models`, `/thinking`, and `enabledModels` / `defaultModel` settings (catalog parity table lines 257 and 264).

## Clarity Issues

1. **"scoped" versus "all" (`session_picker.rs:1165`).** The label `Scope: scoped` says the word twice and does not say scoped to what. Plain wording: `Showing: your cycle list` / `Showing: all models`. Pi parity: the term "scope" comes from Pi's `--models`; keep the word in docs but the on-screen label could be clearer. **Measured** wording; fix is a proposal.
2. **"default" versus "current".** The picker marks the highlighted current model with `→` (a cursor, not "current") and the default with ` · default` (`interactive.rs:1141`). A user cannot see which row is the active model once they move the cursor. The catalog says the active model is pre-highlighted, but after scrolling nothing marks it. Add a `✓` or `current` badge like `/thinking` uses. `/thinking` already does this, so the two pickers are inconsistent. **Measured** (`interactive.rs:1572-1580` against `1141`).
3. **`Ctrl+S set default` versus `Enter pick`.** "Pick" does not say the choice is for this session only. `Enter use now` / `Ctrl+S use and save as default` is clearer. Ctrl+S in `/scoped-models` means "save to settings", and in the model picker means "set default" (different meaning of the same key). **Measured.**
4. **`Ctrl+S` side effect is invisible.** In `/model`, `Ctrl+S` on an out-of-scope model also adds it to `enabledModels` (catalog step 5). The hint says only "set default". The user learns about the scope change from the printed notice afterwards. **Measured** from the story; **suspected** that users are surprised.
5. **Ctrl+P collision.** Cycle model in the editor, toggle provider inside `/scoped-models`. See Take-away Pass.
6. **Two thinking-level screens.** `/thinking` (current model, session or default) and `/settings` Per-Model Thinking Level (`settings_thinking.rs:145`, "Step 1/2"). Names differ ("Thinking Level" and "Per-Model Thinking Level") and the second is the only place to set levels for models other than the active one. This is a legitimate feature but is not discoverable from `/thinking`. **Measured** existence; discoverability is **suspected**.
7. **"Model Configuration"** is the title of `/scoped-models` (`scoped_models.rs:116`), but the command and help text call it "scoped models" / "Ctrl+P cycle list" (`interactive.rs:2682`). Three names for one list: scope, cycle list, model configuration. Pick one on screen ("Cycle list" matches the key users press). **Measured.**
8. **`/model` argument forms.** `/model add`, `/model refresh [provider]`, `/model <query>` all share one command (`interactive.rs:1029-1085`). `refresh` is not mentioned in the picker hint bar or the slash-description line. Rarely needed. **Measured.**

## Verdict

**acceptable**. Switching, default saving and cycling are at or near the ideal step count. The favourite-set journey is 3 to 4 steps longer than it needs to be (start from "all checked", no save hint in the footer, no way to star a model from `/model`), and the naming of scope, cycle list and model configuration is inconsistent.

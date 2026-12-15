# J1: Brand-new user, first launch to first useful answer

Scope: STORY-001 (colour-mode picker), STORY-007 (`/provider` API key, `/setup` hub), STORY-008 (custom provider wizard).
Labels: **measured** = read directly in code or seen in a capture; **suspected** = inferred, not observed.
Captures: `vis/va` = `/private/tmp/claude-501/s/838772252675/scratchpad/vis/va/`, `vis/vb` = `.../vis/vb/`. The capture set has no capture of the `/provider` hub, the key prompt, or the no-model Welcome Card.

Verdict: **acceptable**.

## Friction Scorecard

### Steps, actual against ideal

| Path | Ideal (catalog) | Actual in code | Source |
|---|---|---|---|
| Colour mode | `3`, `Enter` (2 keys) | 2 keys; `Enter` alone also works | STORY-001 Ideal path; `theme.rs:741-748` (measured) |
| API key, no key in environment | ~10 s, 6 inputs: `/provider` `Enter`, `Enter`, `anth` `Enter`, paste `Enter` | Same, plus the hub now has a 5th option (harnesses), so the catalog is stale | STORY-007; `provider_setup.rs:826-832` (measured) |
| API key already in the environment | 0 steps | 0 steps for the key. Setup only starts if no model is available. The capture `va/first-after-100x30.png` shows a model already chosen. | `va/first-after`; `help.txt:139` (measured) |
| Custom provider (Ollama) | 5 prompts | 5 prompts plus the `/provider custom` entry. Prompt 1 asks for a provider ID, which is a name. | `provider_setup.rs:275-365` (measured) |
| First useful answer | n/a | Colour mode (1 screen), then `/provider`, key, and a model that is already activated. No separate model step. | `provider_setup.rs:249-251` (measured) |

The key-to-model path is already short. `add_api_key` saves the key, activates the provider's default model and writes `defaultProvider` and `defaultModel` in one action (`provider_setup.rs:234-251`, `136-170`).

### Decisions a default could carry

1. **Colour mode before anything useful.** The picker appears before the user has done anything. The default (Obsidian) is already pre-selected and previews live, so the cost is one `Enter`. **Measured**: `theme.rs:685-707`, `va/first-100x30.png`.
2. **Colour-blind toggle on the first screen.** The `c color-blind` hint sits in the first-run picker. It is a real accessibility need, but most users never use it. **Measured**: `theme.rs:711`. See Take-away Pass.
3. **Provider picker on a fresh machine.** The user picks a provider from 12 popular ones (`provider_setup.rs:128-133`, STORY-007 step 2). If exactly one provider has a key in the environment, no pick is needed because that provider is already active. This is fine. With no key anywhere, the user must choose, which is a real decision.
4. **Custom wizard Step 3 (API protocol).** Most local servers (Ollama, LM Studio, vLLM) use `openai-completions`. The picker has that item first, so the user presses `Enter`. But the wizard still shows a 3-item picker with jargon (see Clarity Issues). When the provider ID contains `ollama` or `lmstudio`, protocol and base URL are both known (`provider_setup.rs:288-297`). **Measured** for the code; **suspected** that a skip would save a step.
5. **Custom wizard Step 4 (API key, optional).** Pressing `Enter` stores the placeholder `"local"` (`provider_setup.rs:386-388`). 90% or more of local users will leave it blank. **Measured.**

### Re-entry of data the app already knows

- **Environment keys are not shown in the picker.** The `/provider` key picker marks only keys saved in `auth.json` with `· ✓ saved key` (`provider_setup.rs:208-218`). A user whose `ANTHROPIC_API_KEY` is already in the environment is not told that provider is ready. **Measured.** Whether this causes real re-entry is **suspected**, because such users usually never reach this screen.
- **Custom wizard asks for a provider ID before it can offer a default URL.** For `ollama` and `lmstudio` the URL is predicted from the ID, but the user must type the ID first (`provider_setup.rs:288-297`). The wizard never probes the local server (for example `localhost:11434`) to discover models. The user must type an exact model ID such as `qwen3:32b` (Step 5/5). **Measured** (no probe code in `add_custom_provider`); whether probing is worth the dependency is a product decision.
- **The wizard re-asks the key even though the key was already offered in `/provider` for built-in providers.** Not applicable: custom providers are separate.

### Confirmations that guard nothing destructive

None found. The wizards cancel with `Esc` and write nothing until the last step (STORY-008 edge cases). **Measured.** The key prompt overwrites an existing key without a confirmation (STORY-007 alternate paths); that is acceptable because the row is marked `✓ saved key` first.

### Dead ends

1. **`Esc` on the colour picker does not save, so the picker returns on every launch.** Code: cancel resets the preview and returns without writing `theme` (`theme.rs:732-737`). Condition for showing the picker: `agent.settings.theme.is_none()` (`interactive.rs:3173`). STORY-001 edge cases confirm: "the next fresh launch ... will present the Color Mode Picker again." A user who skips with `Esc` sees the same screen at every start. **Measured.** The hint says only `Esc skip`, with no warning that it will reappear (`theme.rs:712`, `va/first-100x30.png`).
2. **No-model state.** With no key, the Welcome Card shows `Model: not set — run /provider or /login` and the subtitle `Run /provider or /login to get started.` (`interactive.rs:2756,2763`). The next action is named, and `select_model` auto-opens the hub on a bare `/model` when no models exist (`interactive.rs:1099-1110`). Typing a normal prompt with no model returns the text from `catalog::login_help()` (`agent.rs:2590`). I did not read `login_help()`, so whether it names `/provider` is **suspected**, not measured.
3. **`/provider` success message** names the model (`✓ Saved API key for X and selected provider/model.`, `provider_setup.rs:243-248`). The user is back at an empty prompt. That is the natural end; no dead end.
4. **Hub option "Add a model to an existing provider" with no provider configured.** Not walked. **Suspected** to show a picker of built-in providers; I did not confirm an empty-state message.

### Points where a first-time user would hesitate

1. **Two names for one thing: `/login` and `/provider` (and `/setup`).** The Welcome Card says "run /provider or /login" (`interactive.rs:2763`). `/login` opens a different picker, "Select authentication method: Sign in with an account / Sign in with an API key" (`vis/vb/login-100x30.png`, `auth.rs:287`), which gives a third route to an API key. The hint bar shows only `/provider setup` (`interactive.rs:2783`). **Measured.**
2. **Hub order.** "Add API key" is item 1 and the Enter-default (STORY-007 step 2), which is right for most users. But a ChatGPT or Claude subscription user sees "Sign in with account" as item 2 with no hint of which fits them. **Suspected.**
3. **Hub is 5 items, not 4.** `External CLI harnesses (Claude Code, Codex, OpenCode, Gemini ACP, custom)` appears as option 5 (`provider_setup.rs:831`). The catalog and `docs/GETTING_STARTED.md:60-66` list only 4. A new user is unlikely to need option 5, but it is first-run noise. **Measured.**
4. **At 40 columns the picker hint is cut mid-word.** `va/first-40x15.png` shows `c color-blind: off · Ent…`. In current code the hint builder drops whole items that do not fit (`theme.rs:716-721`) and puts `Enter save` first, so this capture appears to predate that code. **Suspected stale capture; re-capture to confirm.** The capture also shows the order `↑↓ preview · c color-blind · Enter save · Esc skip`, which differs from the code order (`Enter`, `Esc`, `↑↓`, `c`). Same cause.
5. **Wizard base URL for a non-local ID.** Code blocks a blank Step 2 when the default is `example.com` (`provider_setup.rs:305-312`). The catalog says a blank Step 2 accepts it (STORY-008 alternate paths); the catalog is stale here. **Measured.**

## Take-away Pass

### Screen: colour-mode picker (`theme.rs:685`, `va/first-100x30.png`)

- Remove or demote the colour-blind row. If kept, first-run screens show five choices plus an unrelated switch. Keeping it is justified because an accessibility setting is hard to guess at first launch. Cheaper alternative: show it only when `/theme` is used, since the picker text already says "change it anytime with /theme". **Suspected** low value: no story measures how often `c` is used.
- One primary action: `Enter`. Yes, one. The hint order lists `Enter save` first in code. Good.
- Repeated information: the intro says "change it anytime with /theme" and the Welcome Card repeats "(run /theme to change)" (`interactive.rs:2796`, `va/first-after-100x30.png`). That is two statements in two consecutive screens. Removing the picker's sentence would lose the reassurance that the choice is not final, so keep it. Removing the Welcome Card's repeat is also safe. Low value either way.
- The preview content (a sample "Fix the failing test in cart.py" transcript, `va/first-100x30.png`) is not in the code path I read; I assume it is a screen-capture fixture. Do not count it.

### Screen: Welcome Card with no model (`interactive.rs:2756-2800`)

- States the missing model twice: `Run /provider or /login to get started.` (subtitle) and `Model: not set — run /provider or /login` (row), plus the hint bar `/provider setup`. **Measured.** Three statements of one instruction. Keep one: the `Model:` row (it is where the user looks), and drop `or /login` from both.

### Screen: `/provider` hub (`provider_setup.rs:826-832`)

- Primary action: option 1 is pre-selected, so yes.
- Option 4 (add a model to an existing provider) and option 5 (harnesses) are not first-run actions. Option 4 duplicates `/model add` (`editor_completion.rs:19`, STORY-009 entry). If any option goes, it is option 4: the same function is reachable from `/model`. Option 5 stays; it is a different subsystem with its own commands.
- Option 2 ("Sign in with account / OAuth") is the same function as `/login` with no argument (`provider_setup.rs:810-813` and `interactive.rs:1642`). One of `/login` and `/provider` could be the documented entry. But `/login` is a Pi 1.0.0 command (**suspected**: `src/editor_completion.rs:64` lists it with Pi-style wording). Keep it; point to `/provider` in onboarding text only.

### Screen: key prompt (`provider_setup.rs:29-127`)

- Title, subtitle with the save path, a placeholder `e.g. sk-...` and a hint line. Everything serves the user. The subtitle `Saved securely to ~/.typo/agent/auth.json` is justified: it tells users where the secret goes. Nothing to remove.
- Placeholder `sk-...` is wrong for providers whose keys look different. Not a removal, a correction (see Clarity Issues).

### Screen: custom-provider wizard (`provider_setup.rs:265-425`)

- Step 1 (provider ID) could be dropped or defaulted when the user enters through a "local server" route. Most users do not know the word "ID" here (see Clarity Issues).
- Step 3 (protocol) could be hidden behind a disclosure and defaulted to `openai-completions`. It is the right choice for Ollama, LM Studio, vLLM, DeepSeek and Groq, which is the list in the picker itself.
- Step 4 (API key, optional) could also be hidden for loopback URLs (`localhost`, `127.0.0.1`).
- Step counts "Step N/5" are accurate and useful. Keep.

## The Simpler Version

Keeps every Pi-compatible command (`/login`, `/model`, `/theme`) and every existing flag. None of the changes below remove a Pi 1.0.0 behaviour.

**New user with an API key:**

1. Launch `typo`. The colour-mode picker opens with Obsidian selected.
2. Press `Enter` (or press `3` then `Enter`).
3. The Welcome Card says `Model: not set — run /provider`.
4. Type `/provider`, press `Enter`. (Option 1, API key, is selected.)
5. Press `Enter`. Type the first letters of the provider, press `Enter`.
6. Paste the key, press `Enter`. The default model is active and saved.

That is the current path. It is already 6 interactions after the colour picker, with no avoidable screens. The simplification is not fewer screens but fewer places where the user has to work out what to do:

1. **First launch with no model: open the hub automatically after the colour picker.** The picker already runs only on a fresh launch (`interactive.rs:3171-3190`). When `agent.connection` is `None` afterwards, call `provider_setup::run(agent, args, "", sink)` once. This replaces "read the Welcome Card, then type `/provider`". It saves one step and removes the one place a new user has to remember a command name. Needs a product decision: auto-opened dialogs can surprise users who want to look around first. Mark: **suspected** benefit, not measured.
2. **Offer the hub's likely first choice as a single key path.** Already done (option 1 is the `Enter` default).
3. **Esc on the colour picker: save the default.** Skipping a choice should not mean being asked again at the next launch. Write `theme: "obsidian"` on `Esc` (or at least on the second launch). Alternatively change the hint from `Esc skip` to `Esc skip (asks again next launch)`.

**Local-model user (custom wizard):**

1. `/provider` → option 3 (or `/provider custom`).
2. Enter ID. If it contains `ollama` or `lmstudio`, jump straight to Model ID with a pre-filled URL, protocol and no key. Offer the full 5 steps behind a short "Edit details" row.
3. Type the model ID, `Enter`. Done.

That turns 5 prompts into 2 for the two most common local servers.

## Changes needed (concrete)

| # | Change | File | Value |
|---|---|---|---|
| 1 | Save `theme: "obsidian"` on `Esc` at first run, or add "(asks again next launch)" to the hint | `src/interactive/settings/theme.rs:732-737`, hint at `:712` | Removes a repeating dead end |
| 2 | After the colour picker, if `agent.connection` is `None`, open `provider_setup::run` once | `src/interactive.rs` after line 3190 | Removes one manual step; needs product call |
| 3 | Make the no-model Welcome Card say only `Model: not set — run /provider`; drop the duplicate subtitle instruction and `or /login` | `src/interactive.rs:2756-2763` | Fewer repeats |
| 4 | Mark providers whose environment key is set (`· key in environment`) in the key picker | `src/interactive/provider_setup.rs:208-218` | Do not make the user wonder if they need to enter a key |
| 5 | Custom wizard: for `ollama`/`lmstudio` IDs, ask only for the model ID, with URL, protocol and blank key preset and an "edit details" option | `src/interactive/provider_setup.rs:265-425` | 5 prompts to 2 |
| 6 | Correct the stale catalog and getting-started docs: hub has 5 options, Step 2 requires a URL for non-local IDs | `docs/ux-paths/catalog.md` (STORY-007, STORY-008), `docs/GETTING_STARTED.md:60-66` | Docs match code (the repo requires docs updates with every change) |
| 7 | Demote or remove the first-run colour-blind switch from the first-run picker | `src/interactive/settings/theme.rs:711,745-749` | Product decision; the `c` key path only exists for first run |

## Clarity Issues

1. **`/provider`, `/setup`, `/login` are three names for overlapping flows.** `/provider` and `/setup` are aliases (`interactive.rs:1636`). `/login` is a different entry that offers account or key (`vis/vb/login-100x30.png`). The Welcome Card names `/provider` and `/login` as equals (`interactive.rs:2763`). **Measured.** Pick `/provider` as the documented first-run command; keep `/login` for Pi parity.
2. **"Provider" is jargon for a new user.** The hub title is `Provider & Model Setup` and the picker says `select provider`. For someone with an Anthropic key, "company" or "service" would be clearer, but "provider" is also the word used by `--provider` and `/model` throughout the app, so renaming is not recommended (heuristic 14). Add the example in the subtitle instead: `Where do your models come from? (e.g. Anthropic, OpenAI, Ollama)`. **Suspected** low risk.
3. **Hub option wording is long and lists names the user must scan** (`provider_setup.rs:826-831`: `Add API key (Anthropic, OpenAI, OpenRouter, Gemini, xAI, Mistral, ...)`). The popular-first picker on the next screen shows the same list. Shorten the option labels to `Add an API key`, `Sign in with an account`, `Use a local or custom server`, and leave the names for the next screen. **Measured** duplication.
4. **"OAuth"** in `Sign in with account / OAuth` is jargon; the `/login` picker already uses the plain `Sign in with an account` (`auth.rs:282`). Use the plain form in the hub.
5. **"API Protocol", `openai-completions`, `openai-responses`, `anthropic-messages`** (`provider_setup.rs:331-335`) are internal protocol names. The user knows "Ollama" or "OpenAI-compatible", not "completions". The parenthesised server list in the label helps (`Ollama, vLLM, LM Studio, DeepSeek, Groq`); lead with that and move the protocol name to the end. **Measured.**
6. **"Provider ID"** (Step 1) is a name the user invents. The subtitle explains it (`Short identifier used in --provider and /model`), but it mentions flags a first-time user has not seen. Rename the step `Name` and keep the ID explanation to `(used in /model, e.g. ollama)`.
7. **Key placeholder `sk-...`** is shown for every provider (`provider_setup.rs:219-225`). A Gemini or Mistral key does not start with `sk-`. **Measured** (hard-coded); minor, because the user's key comes from the provider's own page.
8. **Hint wording differences.** Colour picker: `Enter save · Esc skip`. Key prompt: `Enter save   Esc cancel`. Wizard: `Enter next   Esc cancel`. `skip` versus `cancel` for the same key in two onboarding dialogs; `Esc` means different things (keep the preview as default but ask again, versus abort). **Measured** from `theme.rs:712`, `provider_setup.rs:90-95`.
9. **Catalog drift.** STORY-001 says the Esc hint is `Esc keep Obsidian`; code says `Esc skip` (`theme.rs:712`). STORY-001 says the picker uses `Ctrl+C`/`Ctrl+D` too, which code confirms (`theme.rs:732`). Mention only for walk accuracy.

## Evidence not available

- No capture of `/provider`, the key dialog, the no-model Welcome Card or the custom wizard. All claims about those screens come from code and the catalog, not from pixels.
- Real-time cost (seconds to first answer) was not measured.
- I did not run typo.

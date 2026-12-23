# ben: connecting and managing AI provider keys (typo 0.1.26, 100x30 and 60x18)

Made-up keys only. Shots are in /tmp/ux-kit/users/ben/shots/.

## 1. Steps

| # | Screen | Wanted | Clear? | What happened |
|---|---|---|---|---|
|1|How should Typo start?|start|yes|two choices|
|2|same|use my own key|partly ("FreePi" unexplained)|Down, Enter|
|3|Trust this folder?|get to the key form|partly|unexpected question mid-setup; Enter took "Don't trust"|
|4|Color Mode (1/7)|skip|partly (skip one step or all?)|Esc skipped all, landed on Connect a provider|
|5|Connect a provider|OpenRouter|yes|Down, Enter|
|6|Connect OpenRouter|use a key|yes|Down, Enter|
|7|API key - OpenRouter|paste, Enter|yes|"Checking with https://openrouter.ai/api/v1...", then "The provider rejected this key"|
|8|same|Enter on empty field, then Esc|yes|"Paste an API key or press Esc to cancel."; back to list|
|9|API key - Groq|paste OpenRouter key by mistake|yes|same generic rejection|
|10|same|key in quotes + space + newline|yes|newline did not submit; 27 dots for a 25-character key; rejected|
|11|list|Anthropic via "claude"|yes|found; key with trailing space rejected|
|12|list|Mistral via "mistrel"|partly|only "Not in the list. Add it by its address"|
|13|Add a provider|type the name there|yes|"not an address or a provider Typo knows"|
|14|list|antropic, open router, chatgpt / grok, gemini, deep-seek|partly|first three found; last three not|
|15|list|DeepSeek via "deepsek"; then leave|yes|found, rejected; main screen: "Model: not connected, run /login"|
|16|main, /login|an address that does not exist|partly|"Add https://api.example.invalid/v1"|
|17|Nothing answered|save anyway|partly|"Save without a model"|
|18|main|second one|partly (/provider vs /login)|"Saved API key for example. Load its models from /provider"|
|19|Your providers|add second|no|"example  check connected"|
|20|Model ID|save with a model|yes|header shows green dot llm-second/made-up-model-1|
|21|llm-second menu|see actions|yes|Choose a model, Reload, Replace the key, Remove|
|22|chat|send "say hi"|yes|raw curl error five times|
|23|add by URL openrouter.ai|save a bad key|yes|recognised as OpenRouter; not attempted to save (rejected by name earlier)|
|24|Hugging Face by URL|same|yes|recognised and rejected|
|25|Replace API key - example|new key|partly|"Nothing answered ... Save without a model"|
|26|main|confirm replace|partly|"Saved API key for example", no word "replaced"|
|27-28|Are you sure?|remove unused, then the one in use|yes|"Removed llm-second. Choose another model with /model."|
|29|Sign in to ChatGPT|stop at browser|yes|link, Tab copies, timer; Esc cancels|
|30-31|External coding agents > Claude Code|Claude subscription|no|found only by guessing; install and `claude auth login` instructions|
|32|/model with no models|choose|yes|opens Your providers|
|33-34|60x18, fresh|repeat|yes|everything needed fits and wraps cleanly|

## Key presses and decisions (typed characters count as presses, a paste counts as 1)

| Task | Now | Decisions | Minimum |
|---|---|---|---|
|Fresh start to rejected OpenRouter key (same at 60x18)|10 (Down Enter, Enter, Esc, Down Enter, Down Enter, paste, Enter)|5 (own account, trust, theme, provider, account or key)|4 presses (Down, Enter, paste, Enter), 1 decision|
|Groq from the list|7 (groq, Enter, paste, Enter); +7 from chat for /login|1|the same|
|Anthropic from the list|9|1|the same|
|DeepSeek via "deepsek"|10|1|the same|
|Save an unreachable provider from chat|/login Enter (7) + URL + Enter, paste, Enter, Down x3, Enter|2|one fewer menu row would not matter; fine|
|Which provider / model|10 (/provider Enter); model is only in header and footer|0|10, with the model shown on the "in use" row|
|Replace a key|17 (/provider Enter, Down Enter, Down Enter, paste, Enter), +3 if unreachable|3|the same is fine|
|Remove a provider|15 (/provider Enter, Enter, Down x2-3, Enter, Enter)|3|13 with a Delete key on the list|
|ChatGPT sign-in from chat|16 (/login Enter, chatgpt, Enter, Enter)|2|the same is fine|
|Claude subscription|15 (/provider Enter, Down x3, Enter, Enter)|3, all guesses|9-10: /login, claude, Enter, pick "Claude subscription"|

## 2. Problems, worst first

No blockers.

### M1 (major) "connected" / "in use" for a provider that never answered
Text: `example  check connected`, later `llm-second  check in use`, `Model: (green dot) llm-second/made-up-model-1`, directly after "Typo could not reach ...".
Repro: `ux ben type /login; ux ben key Enter; ux ben type https://api.example.invalid/v1; ux ben key Enter; ux ben paste made-up-key-123; ux ben key Enter; ux ben key Down Down Down Enter; ux ben type /provider; ux ben key Enter`
Hurts: anyone who saved during an outage or with a mistyped address believes it works.
Shots: 27-provider.png, 29-saved2.png, 30-provlist.png
Fix: show `key saved, not checked` (no tick, no green dot) until the provider has answered once.

### M2 (major) A Claude subscriber is sent to "API key" only
Text: `Anthropic / Claude          API key`; Enter goes straight to `API key - Anthropic`.
Repro: `ux ben type /login; ux ben key Enter; ux ben type claude; ux ben key Enter`
Hurts: Claude Pro/Max owners conclude they must buy API credit. The route that exists is under /provider > External coding agents > Claude Code, a name nobody would guess.
Shots: 14-claude.png, 50-external.png, 51-claudecode.png
Fix: give "Anthropic / Claude" the same two-row chooser OpenAI has: `Use my Claude subscription (through Claude Code)` / `Use an API key`, the first opening the Claude Code screen. List label: `subscription or key`.

### M3 (major) Common product names are not found
Text: `Search: gemini` / `+ Not in the list. Add it by its address` (same for `grok`, `deep-seek`, `mistrel`, `subscription`).
Repro: `ux ben type /login; ux ben key Enter; ux ben type gemini`
Hurts: a user thinks Google, xAI or DeepSeek are unsupported; "Add it by its address" then asks for a URL they do not know.
Fix: aliases Google = gemini; xAI = grok; ignore hyphens and spaces; allow one wrong letter and show `Did you mean Mistral?`.

### M4 (major) Send errors are raw curl lines, repeated, with no next step
Text: `Error: curl: (6) Could not resolve host: llm.second.invalid` x4, then `Error: Retry failed after 3 attempts: curl: (6) ...`
Repro: with llm-second selected (step 20), `ux ben type "say hi"; ux ben key Enter`
Hurts: every user whose saved provider stops working.
Shot: 32-send.png
Fix: one line: `Could not reach llm-second (llm.second.invalid). Check the address or key with /provider, or switch with /model.`
Not verified: what a send says when a saved key is refused (401); Typo would not save a refused key for any real provider I tried.

### m1 (minor) Rejection does not say what was wrong or where to get a key
Text: `The provider rejected this key. Paste another one, or press Esc.` Identical for an OpenRouter key pasted into Groq and a quoted key.
Repro: `ux ben type groq; ux ben key Enter; ux ben paste sk-or-v1-notarealkey123; ux ben key Enter`
Shot: 11-wrongkey.png
Fix: `That looks like an OpenRouter key, not a Groq key.` / otherwise `Groq rejected this key. Get one at console.groq.com/keys, or press Esc.`

### m2 (minor) Quotes around a pasted key appear to be kept
27 dots for `"gsk_notarealkey1234567890"` (space and newline were dropped). With a made-up key I cannot tell whether quotes are removed before the check.
Shot: 12-quoted.png. Fix: strip surrounding quotes on paste.

### m3 (minor) Replacing a key talks about models and does not say "replaced"
Text: `Save without a model`, then `Saved API key for example. Load its models from /provider when it is ready.`
Repro: /provider > example > Replace the key > paste > Enter. Shots: 38-replaced.png, 39-replsaved.png
Fix: row `Save the new key without checking`; message `Replaced the key for example (not checked).`

### m4 (minor) Folder trust question interrupts setup
Appears between "My own account or API key" and the key form, default "Don't trust this time". Shot: 02-own.png, s2.png.
Fix: ask after the provider is connected.

### m5 (minor) Three names for the same place
`/login` ("Sign in with Codex, ChatGPT or a key", menu row `login <provider|guest>`), `/provider`, "Connect a provider".
Fix: description `Connect a provider (ChatGPT, or an API key)`; the header and messages use one command.

### m6 (minor) Removing the provider in use looks like removing any other
Text: `Remove llm-second? Typo forgets its key, address and saved models.` Shot: 44-removeinuse.png
Fix: add `You are using it now; you will need to pick another model.`

### m7 (minor) "Your providers" does not name the model
Shot: 30-provlist.png. Fix: `llm-second  in use: made-up-model-1`.

### m8 (minor) Coming back to the list loses the place
After Esc from a key form the search is cleared; after Esc from "Add a provider" the list opens at the very bottom (`129/129`, TypeSafe, Upstage ...). Repro: search `mistrel`, Enter, Esc. Fix: restore the search text and selection.

## 3. Already clear, keep it
- Keys are checked before saving; after three rejections nothing was half-saved ("Model: not connected, run /login").
- "Checking with <address>..." gives a sign of life.
- Esc on the colour step skips the whole tour and goes straight to Connect a provider.
- Paste is masked; a trailing newline does not submit.
- Recognising a pasted known address (openrouter.ai, huggingface) as that provider.
- "Nothing answered" screen with Try again / Change the address / Type a model ID.
- Remove confirmation and "Removed llm-second. Choose another model with /model."
- ChatGPT sign-in screen: Tab copy link, paste-back field, timer, Esc.
- 60x18 layouts.

## 4. Would I keep using it?
Yes, for an API key: search, paste, Enter is short and it refuses bad keys. With a Claude subscription I would have given up at the screen that only says "API key". With Gemini or Grok in mind I would have given up at "Not in the list".

Note: at step 8 I listed the file names and sizes in my own test home's settings folder, which the guide does not allow (no file was opened). The claim that nothing was half-saved rests on the screen.

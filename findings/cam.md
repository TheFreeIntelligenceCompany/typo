# cam: connecting providers that may not be in the list

Typo 0.1.26, 100x30 (step 7 at 60x18), made-up keys only. Real Ollama with llama3.2:3b.
Shots: /tmp/ux-kit/users/cam/shots/ (s* = 100x30, t* = 60x18).
All commands below are `ux cam ...`. "OPEN" = `type /provider; key Enter`.

## Steps

| Screen | I wanted | Clear? | What happened |
|---|---|---|---|
| How should Typo start? | a local model | partly | Neither choice mentions local; picked "My own account or API key" |
| Trust this folder? | get on | yes | Enter (don't trust) |
| Color Mode (1/7) | skip to the model | partly | Esc skipped the whole tour to Connect a provider (good) |
| Connect a provider (1/129) | Ollama | yes | typed "ollama", "this computer" is clear |
| Choose a model · Ollama | llama3.2 | yes | Enter; "Saved Ollama. Loaded 1 model. Selected llama3.2:3b." |
| Chat | an answer | partly | Answer came, but the model ran `echo Hello World!` and printed junk (s08) |
| Connect, `localhost:11434`, `.../v1/`, `.../v1/chat/completions` | same by address | yes | All three recognised as Ollama |
| Chat, typed "add provider" | find the screen | no | It is just a chat message; found /provider by typing "/prov" |
| Choose a model, reached from /provider | confirm | no | Back on "Your providers", no confirmation; my next typing was ignored by the list |
| Connect, "lm studio" | see the error | yes | "LM Studio is not running" says what to do (s20) |
| Options > API format | pick Anthropic/OpenAI | no | Four names, no explanation, no current mark (s22) |
| Address 127.0.0.1:11434/v1 | company server with my name and key | no | Went straight to models as "ollama-2"; no name or key step (s23) |
| ollama-2 menu | rename, add key | partly | "Add a key" worked; no rename |
| Restart | find it again | yes | Still there and in use |
| "lcoalhost:11434" | see the error | partly | Asked for a key first, then "Nothing answered" (good message, late) |
| Tab > name "Acme Server", then fix the address | keep my name | no | Name became "ollama-2" again; had to rename a second time |
| https://example.com | see the error | no | Asked for a key, then "https://example.com answered" (s73) |
| Key pasted in search box, then address box | recover | partly | sk- key caught with a good message; "my-test-key-123" just "not an address" |
| "http//api.acmecorp.com/v1" | see the error | no | Became https://http//api.acmecorp.com/v1, provider "http" (s78) |
| Esc on API key screen | fix a typo | no | Back to the full list, address gone |
| Saved provider menu | edit address and key | no | Key only |
| Add a model by its ID | qwen3:32b | yes | Added; send gave "404: model 'qwen3:32b' not found" (clear) |
| Remove | delete | yes | Confirmation and result are clear |
| 60x18 step 1 and LM Studio | same | yes | Everything needed fit; long lines end in an ellipsis |

## Key presses and decisions

Counts include the 4 first-run keys (Down Enter, Enter, Esc) where marked. Typed characters count.

| Task | Keys | Decisions | Minimum |
|---|---|---|---|
| Ollama from list, first run | 12 | 5 (start choice, trust, theme, provider, model) | 1 key, 1 decision: offer the running Ollama on the first screen |
| Ollama from list, provider part only | 8 (6 typed, 2 Enter) | 2 | 7: with one model, select it without asking |
| `localhost:11434` | 17 (+4) | 2 | 16 |
| `http://localhost:11434/v1/` | 28 (+4 or /provider) | 2 | as typed + 1 |
| `.../v1/chat/completions` | 43 | 2 | as typed + 1 |
| LM Studio not running | 10 | 1 | 10, fine |
| Company server with own name and key | not possible in one pass; address+Enter, model, /provider, open, Add a key, paste, Enter (about 45), and naming needs a failed address first | 6+ | address, name (prefilled), key, model: 4 screens |
| Add a model by hand | /provider, 3 Down, Enter, "acme", Enter, ID, Enter, Enter (about 30) | 4 | from the provider's own menu: ID, Enter (context prefilled) |
| Delete a provider | /provider, Enter, 3 Down, Enter, Enter (about 15) | 3 | Delete key on the row + confirm |

## Problems, worst first

### Blocker

**1. A saved provider's address and name cannot be changed.**
Menu text: "Choose a model / Reload its model list / Replace the key / Remove". Reproduce: OPEN, Enter on any provider. "Replace the key" shows the address but it cannot be edited. When the server stops answering, "Reload its model list" offers only "Try again / Type a model ID" (s58), which is exactly when the address is needed. Re-adding under the same name makes "acme-server-2". Who is hurt: anyone whose company server moves; they must Remove (losing key and saved models) and start over. Shots s47, s48, s58.
Fix: add "Change address, name or format" to the provider menu and to that failure screen, opening the existing Options screen.

### Major

**2. A web page is accepted as an AI service, and gets the key.**
"This provider does not list its models / https://example.com answered. Type the model ID from its documentation." Reproduce: Connect a provider, `type https://example.com`, Enter, `type my-test-key-123`, Enter. Who is hurt: someone who pasted the docs or dashboard page; they now believe the address is right and can save it. Shots s72, s73.
Fix: if the reply is a web page or is not a model list in JSON, say "https://example.com is a web page, not an API address. Look for one ending in /v1 in the provider's docs." with "Change the address" first. Check the address before asking for a key.

**3. A missing colon becomes a nonsense address.**
"API key · http / https://http//api.acmecorp.com/v1". Reproduce: Add a provider, `type http//api.acmecorp.com/v1`, Enter. Shot s78.
Fix: show "Did you mean http://api.acmecorp.com/v1?" on the address screen; never prepend https:// to input that starts with "http".

**4. You cannot name your server (or give it a key) while adding it, and a chosen name gets dropped.**
A server that answers goes straight to "Choose a model · ollama-2" (s23). The name and format options exist only behind "Tab address, name and format" on the key screen, which appears only when the address is not recognised. I named one "Acme Server", fixed its address, and the title went back to "API key · ollama-2" (s41). Reproduce: Connect, `type http://127.0.0.1:11434/v1`, Enter. Who is hurt: the company-server user, who gets "ollama-2" for their own server.
Fix: for any address not picked from the list, show one screen with Name (prefilled), Address, Key (optional), Format (detected). Keep a name the user typed when the address changes.

**5. After choosing a model you are left on "Your providers" with no confirmation.**
Reproduce: OPEN, + Connect a provider, `type localhost:11434`, Enter, Enter. The screen is the provider list (s18). I typed my next command into it, it was ignored, and Enter opened something else. Adding a new provider by "+ Another provider" returned to the chat instead.
Fix: always close to the chat and print "Saved Ollama. Loaded 1 model. Selected llama3.2:3b."

**6. The first answers from a small local model are junk.**
"say hello in three words" ran `background_shell ... echo Hello World!` and printed "Verified response to tool call: {...}". "reply with one word: banana" ran a shell list, and on another try `send_message`, failing with "send_message requires non-empty `to`". 3 of 3 prompts on llama3.2:3b, about 5.8k tokens sent for one short line. The model is small, but the user will blame Typo. Shots s08, s44, s70.
Fix: send small local models only the basic file and shell tools (or no tools for a plain chat message).

**7. A dead server gives raw curl errors in chat.**
"Error: curl: (7) Failed to connect to 127.0.0.1 port 9999 after 0 ms: Could not connect to server" three times, then retries. Reproduce: save a model on a port with nothing listening, send "hi". Shot s55.
Fix: one line: "Nothing answered at http://127.0.0.1:9999/v1 (acme-server-2). Start the server, or change its address in /provider."

### Minor

8. API format list: "OpenAI Chat Completions / OpenAI Responses / Anthropic Messages / Google Gemini" (s22). Typo does decide correctly from the address (`/v1/messages` gave "ollama-anthropic"), but the model screen never says so and I would not know what the choice means. Fix: subtitle "Detected from the address. Change it only if messages fail. Most servers use OpenAI Chat Completions.", mark the current one "(detected)".
9. The same Ollama can be saved three times: "Ollama", "ollama-2" (127.0.0.1 instead of localhost), "ollama-anthropic". No notice. Fix: treat localhost and 127.0.0.1 as equal; say "You already have this as Ollama."
10. "Ollama   added, no key" (s28) reads as if something is missing. Fix: "Ollama   ready, no key needed".
11. Esc on "API key · ..." goes back to the 129-item list and drops the address. Text typed in the search ("Acme Server") is also dropped by "Add a provider" (s34). Fix: Esc returns to the address screen with the text kept.
12. A pasted key is shown in clear in the search box and the address box (s74, s77). Fix: clear the box and show "That looks like an API key. Paste the address first; the key is asked for next."
13. "Save all, keep my current model" (s06): with one model and none selected yet I did not know what "all" or "current" meant. Fix: hide it on first setup; otherwise "Add these models, keep using <current model>".
14. "Add a model to which provider?" lists 48 providers, my own "acme-server" 14th among ones I never connected (s63). "Type a model ID" shows a grey "qwen3:32b" that looks prefilled (s52). Fix: connected providers first; placeholder "e.g. qwen3:32b".
15. One action, two names: "+ Another provider, by URL or name" and "+ Not in the list. Add it by its address". The first sits at the bottom of 129 rows. Fix: use "+ Add a server by its address" and pin it at the top.

## Already clear, keep it

- "type a name or paste an address" in the search box, and "Ollama / LM Studio  this computer".
- All three ways of typing the Ollama address work, and so does `/v1/messages`.
- "LM Studio is not running ... Start its server in LM Studio, or run `lms server start`" with four useful choices.
- "That looks like an API key. Paste the address first" (for sk- keys).
- "Enter a value or press Esc to cancel." and "Enter one model ID without spaces."
- Remove: "Typo forgets its key, address and saved models." and "Removed acme-server-2. Choose another model with /model."
- Saved providers survive a restart. Esc steps back one level inside /provider. 60x18 works.

## Would I keep using it?

For Ollama, yes: connecting was the easiest part, about eight key presses. I would have given up at the company server: no name or key step, then no way to change the address later. A less patient person would stop earlier, when the first "hello" to llama3.2 came back as a shell command and JSON.

## Not verified

- Whether a real key is sent correctly or trimmed (Ollama ignores keys).
- A server with more than one model, and a real Anthropic-format service other than Ollama.
- Whether the "128k" context shown for llama3.2:3b is right.

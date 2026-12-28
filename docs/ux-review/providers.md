# UX review: providers

Branch `claude/ux-providers`, started from `origin/ux/clear-everywhere`. December 2026.

## What was walked

First-time users (subagents with a goal and no knowledge of the program) drove the real binary at 100x30 and 60x18:

- first start and the trust question;
- adding a server by address, with and without a key, with mistyped addresses and wrong keys;
- the provider list, search, known providers with invented keys, Ollama and LM Studio not running;
- switching models, replacing a key, changing an address, renaming, removing;
- quitting and coming back, and typing a question with nothing connected.

Six rounds. The sixth full walk, on the final code, found no blocker and no major problem (seven minor).

The servers were real: llama.cpp through `llama-cpp-python` serving SmolLM2-360M, one open and one that requires a key.

## Problems found and fixed

| Before | After |
|---|---|
| Every message to some OpenAI-compatible servers failed with `Stream ended without finish_reason` | Added servers get `compat.requiresStringContent`; a cut-off reply is explained in plain words |
| `Esc` after an address lost it; `127.0.0.1:8080` and `http://127.0.0.1:8080` got different names | The address stays in the search box; both get one name |
| One failure showed four times after a redraw, later as raw `curl` text | One plain line that names the provider it was sent to |
| Sign-in at 60x18 was only a long link | Instructions and the waiting line stay; the link is shortened, `Tab` copies all of it |
| The Claude subscription row read as if it would connect chat | The API key comes first; the subscription row says it runs Claude Code, not this chat |
| Save messages did not say why a key was unchecked, or that a server had no models | They name the unreachable host, say there are no models and which model is still in use |
| A server could be renamed to `anthropic` | Names of known providers are refused |
| A chosen name showed as the lower-case ID in errors and titles | The chosen name is shown |
| Arrows, `Home` and `End` did nothing in setup fields | They move the cursor |
| A new address where nothing answered was saved silently; pasting one appended it to the old | Typo asks before saving it; the field starts empty and shows the current address |
| The key warning could claim the key was only used with an address that never worked | `It was saved for <address>.` |
| `Esc` on "Nothing answered" dropped the typed key | It goes back to the key; leaving asks first |
| A `/model` switch was forgotten at restart without a word | The message names what the next start uses and how to change it |
| Fixing a server's address and picking a model silently changed what Typo starts with | Editing a provider keeps the startup model and says so |
| A server that had asked for a key later said the field could be left blank | It keeps asking for the key |
| Removing the default provider did not say it was the default | It says so and how to pick another |
| After removing the provider Typo starts with, the next start picked another one and sent messages there | It starts with no model and says to choose one |
| `Esc` from a provider's menu put the cursor back at the top of "Your providers" | It stays on that provider |
| At 60 columns two servers with one model name looked the same | The footer keeps the server's name; its menu shows the address |
| `htp//…` and `antropic` became new providers or gave a generic error | `Did you mean …?` |
| The first question's footer said `Esc cancel` but moved on | `Esc skip`, and it names the setting that changes the answer |

Smaller wording: `added, no key saved`; `Change the key` once a key was typed; `Add it` for one model; `/login` after removing the last model.

## Still open

- Typing a provider's name in "Your providers" finds nothing instead of offering to connect it.
- With nothing connected, the "was removed" warning points at `/model` (which opens the provider list) while the welcome card says `/login`.
- The first screen does not say what FreePi is beyond the training notice. Consent and legal wording were left alone.
- The footer's `runs without asking`, `(auto-compact)` and `(detached)` confused several walkers. They belong to the shared footer.
- The in-use provider moves to the top of "Your providers", which can catch a habitual `Down Enter`.
- A command typed inside "Your providers" becomes a search.
- The `/model` picker and provider search have no cursor movement (the setup fields now do).
- At 60 columns a bundled provider's name can still be dropped from the footer, as in Pi.
- A server added by address is assumed to have a 128k context window when it does not report one.

## Not seen

- Any successful sign-in to a hosted provider or account: there are no keys or accounts here, and outside hosts are mostly blocked.
- Ollama and LM Studio actually running: neither could be installed.
- A real expired key from a hosted provider. A wrong key was tested against the keyed local server, Anthropic and Google.

## Final round (`claude/ux-final-providers`)

Started from `origin/ux/clear-everywhere`. Every item was reproduced or checked in the source before it was changed.

| Before | After |
|---|---|
| `deep-seek`, `mistrel`, `antropik`, `gemeni` found no provider | Punctuation is ignored, one wrong letter is accepted; a miss says `No provider matches` |
| Connecting a second provider changed what the next start used | The default stays, and the message says what the next start uses |
| `Checking with …` did not move | A spinner and seconds; `Esc stop` returns to the typed key |
| A quoted model ID kept its quotes | Quotes and spaces are dropped |
| FreePi without a network showed `curl` text | `Could not reach FreePi (host). Check your connection, then try again.` |
| `Ctrl+C` on `Leave without saving?` returned to the key | It leaves |
| `Connect a provider` said `Esc cancel` where Esc went back | `Esc back`, or `Esc close` from the message box; from `/model` it returns to the models |
| Replacing a key promised a check a silent server cannot give | The field says you choose; the row is `Save the key anyway` |
| `Esc` on `Remove <name>?` went back two levels | It stays on the provider; the list says `Removed <name>.` |
| The first session showed `off` or `low`, a restart `medium` | Both show the same level |

The walk then found, and this round fixed: a default whose provider was signed out was still promised for the next
start; a provider could take another's name; a signed-out server still read as in use with nothing missing; a keyless
server was listed as `API key`.

**A reported MCP hang was not found** (read in the source, not run): only the event-stream `GET` has no total time
limit, nothing waits for it, and closing the server kills its `curl`.

Walked at 100x30 and 60x18 against two real llama.cpp servers (one requiring a key) with a tiny untrained model,
because model downloads are blocked here: the protocol is real, the replies are gibberish.

Still open from this walk:

- A keyless server picked from the connect list still opens a key field that needs a key; `Esc` leaves it.
- A provider's own key screen (Groq and other known providers) drops a typed key on `Esc` without asking.
- `/sign` finds `/logout`; `/remove` suggests no command, and `/logout` removes one key at a time.
- `grock` finds nothing: `grok` has four letters, under the five the search forgives.
- Renaming returns to the chat, while removing stays on the list.
- The no-key error names `/login`, `/provider` and `/setup`.

Not seen: any successful hosted sign-in, FreePi itself (its consent was not accepted), Ollama and LM Studio running,
macOS and Windows.

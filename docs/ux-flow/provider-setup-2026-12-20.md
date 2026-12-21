# Provider setup and sign-in, December 20, 2026

This review followed four terminal journeys. It used the original Typo 0.1.19
screens, the existing walkthroughs for stories 007, 008, 010 and 012, and the
revised release binary in tmux and Chromium with xterm.js. A running local
llama.cpp server required a key and reported one model. The browser checks
used 1440 px and 390 px viewports.

## Friction scorecard

Choosing a menu option or submitting a field counts as one terminal action.
Browser consent and correcting a rejected key are separate from these counts.

| Journey | Before | Revised | Recovery |
| --- | --- | --- | --- |
| Replace a known key | Four actions from the setup menu | Two with the direct key command and paste | Rejection stays in the field. Cancel keeps the original files. |
| Connect a compatible endpoint | Five fields after the custom command | Three prompts for address, key and model | Edit options without restarting. A missing list allows manual entry. |
| Select a model | Open, search and select | Same three actions | The selected tab remains active. Clear the query or change tabs explicitly. |
| Start ChatGPT login | Command and method choice | One direct command | Copy the link with Tab. Blank input and a stale URL keep the listener open. |

## Changes in priority order

1. The old custom form required both a protocol and a precise model ID.
   Inferring the endpoint and loading its models removes two fields. Advanced
   options remain available for proxies and unusual providers.
2. The old sign-in screen could truncate a link or finish on an empty entry.
   The new prompt uses the normal terminal screen, allows selection and
   copies the complete URL. It masks pasted text and accepts another attempt.
3. The old menu mixed six connection and management choices. Four top-level
   choices now lead with adding a provider and name key replacement directly.
   On narrow terminals the footer prioritizes Enter and Escape.
4. The picker previously matched a combined label containing repeated model
   identifiers. It now matches separate ID and name fields on the visible tab.

## What stayed simple

Direct commands remain available. Saving a returned model still selects it,
and the prompt reports what was saved. API-key repair retains the active model.
Manual selection and saving without switching remain distinct actions.

## Observed results and limits

The real terminal saved a discovered model, normalized a pasted header,
rejected a bad replacement without changing stored files, opened a second
provider and listed both after an offline restart. The narrow menu showed
Escape. A search for `ultrult` stayed on the selected tab and had no matches.

Claude, Codex and ChatGPT produced complete browser links. Each matched the
text copied through tmux. Unrelated loopback requests were rejected and a
second ChatGPT port worked while Codex held the preferred one. An incomplete
ChatGPT callback returned HTTP 400 in Chromium at both widths. The browser
explained that Typo was waiting and pointed to the latest sign-in link. Escape
released the listener without saving credentials. The browser defers the final
sign-in status to the terminal because the token exchange can still fail. Claude's
copy-code path and the Codex device-code screen were also exercised. Fireworks
and Boundless returned HTTP 401 without a key and offered a retry. These
checks stopped before account approval or authenticated hosted inference.

In fresh 80-column tmux sessions, Claude, Codex and ChatGPT each rejected two
ambiguous redirects with the correct state. One contained both a code and an
error, the other a code and an error description. Each listener returned HTTP
400 with caching disabled. Both manual pastes stayed masked. After each
rejection Tab still copied the original complete link. Escape closed the
listener and left the credential store empty.

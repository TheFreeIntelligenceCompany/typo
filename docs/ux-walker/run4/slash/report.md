# Round 4 slash command walk (typo 0.1.4, openrouter/openai/gpt-4o-mini, Linux sandbox, tmux)
Terminals: 120x36 fullscreen, 120x36 regular, 60x20 fullscreen, 60x20 regular (partial). About 17 real model calls.

## Coverage (pass = renders correctly; FAIL = see finding)
| Command | Result |
|---|---|
| /export default, explicit, missing dir, spaces, 300 chars, .jsonl, .json | FAIL S4-02, S4-03, S4-13 |
| /import (usage, missing file, jsonl, html, Esc/Ctrl+C) | works; FAIL S4-04, S4-05, S4-06 |
| /new, /clear | pass (S4-12 wording) |
| /compact tiny, /compact after 3 turns | tiny pass; S4-10 |
| /reload, /reload-app | pass (S4-09 during a turn) |
| /logout (no creds) | pass |
| /free, /free on/off/model/bogus (signed out) | pass; S4-14 |
| /gift, /redeem BOGUS (signed out only) | pass; not tested signed in |
| /dream | works; S4-15 |
| /clone (saved and unsaved), /tree after /clone | pass |
| /setup | pass at 120; FAIL S4-07 at 60 |
| /name set, show, no arg, 300-char | S4-01, S4-11; 300 chars accepted, footer truncates with "..." |
| /copy, /copy-code with no assistant message and with one | pass; S4-11 |
| /quit while streaming | pass (aborts, prints resume hint) |
| Esc and Ctrl+C at /tree /setup /settings /model /resume /theme /import /login /mcp /provider /hotkeys /help | pass: all close the dialog, app stays alive |

## Top findings
S4-09 (commands during a turn), S4-01 (stale frame after /name), S4-02 (/export path with spaces), S4-04 (/import shows internal temp path), S4-03 (/export errors), S4-05, S4-07, S4-08 (60 column clipping), S4-10, S4-11.
See findings.json for repros and PNG evidence.

## Not covered
/session foo (known to go to the model), /gift and /redeem with a signed-in account, /logout with stored credentials, /compact with summaries of long sessions, 60x20 regular mode for every command (only /clone, /tree, /name checked), whether /copy really reaches a system clipboard.

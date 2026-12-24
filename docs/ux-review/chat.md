# UX review: chat (branch `claude/ux-chat`, from `ux/clear-everywhere`)

## What was walked
Six first-time walkers (kim, lou, max, noa, pia, plus a direct check of the recent changes), at 100x30 and
60x18, on the real binary with no API key and no model: first start, home, `/help` and resizing, the slash
menu, typos, `!` commands, `@` files, themes, settings, skills, MCP add/inspect/remove, a server at an
unreachable address (retry, Esc, giving up), the tutorial, quit, resume and tree. Each finding was reproduced
on screen before it was changed.

The reasoning heading and bar were checked by opening a session built from the `message_end` events of a
recorded real run (`docs/ux-walker/run5/parity/t2/typo.jsonl`). They read well and were not changed.

## Unknown command within two letters of a real one
Enter never sends it the first time. A bare name (`/hlp`) only gets `Did you mean /help?`. A line with more
on it may be a message (`/home is full`), so it stays in the box with `Press Enter again to send it as a
message.` and the second Enter sends it unchanged.

## Fixed (before → after)
| Problem | After |
|---|---|
| Resume and `/tree` printed raw `curl: (7)` text, once per retry | The plain sentence, once |
| `!ls` with nothing connected opened the provider list | It runs |
| `!` output was drawn above earlier notices, off screen | Below them |
| `/tutorial` with no model switched mode silently; with an unreachable one it just failed | Says what is needed and how to go on |
| Entering or leaving the tour hid the chat | Says `/resume` |
| A theme change or `/settings` wiped `/help` and other notices | Kept (in the new text colour) |
| `/mcp` cut the error off, had no Remove, unexplained Exposure, Esc jumped to the chat | Whole error, Remove, explained and marked choices, Esc goes back |
| `/mcp add` without a name, or with `htp://`, "succeeded" | Refused with what to type |
| Adding a server that cannot start, or changing one, said nothing useful | Says why, and what changed |
| A switched-off HTTP server spilled `curl` over the screen and offered Sign in | `Nothing answered at <host>` |
| `/skills` missing from the `/` list; no folder or `description:` shown | Both shown |
| At 60 columns the retry line lost `Esc to stop`; stopping printed an error twice | Short line; `Stopped trying.` once |
| Theme search with no match was blank; `←→ back/next` changed values | Says so; `←→ change value` |
| `/exti`, `/colour` had no suggestion; home did not say what Typo is; `0.0%/0` with no model | Fixed |

`tests/slash_commands.rs` failed on the base branch and passes now.

## Still open
Providers area (not changed here):
- `Add a model to which provider?` calls a server that never answered `connected`.
- After `Save without a model`, Enter opens the whole provider list, not the saved server.
- `My own account or API key` opens the list with FreePi highlighted.
- The provider list does not say why it opened until it is closed.
- A model ID typed in quotes keeps them.
- Setting up FreePi offline shows raw `curl: (6) …`.

Minor, left: `/help` opens at its end; `/tree` shows `[system]` and one row per retry and does not explain
`Summarize branch?`; a turn stopped with Esc reads as `Could not reach` after resume; the tour's opening line
becomes the session title; panel tabs are numbers only at 60 columns; `/hotkeys` wraps to column 1 at 60
columns; the footer's `runs without asking` does not name `/permissions`; `description is required` does not
say where it goes.

## Could not be seen
No model could be installed (Ollama and Hugging Face are blocked here), so these were never seen live: a
reply streaming, live reasoning, tool calls and approvals in a turn, the tutorial's tracks, using a skill or
`@` file with an answer, and a connected MCP server in a walk (the PTY test `mcp_manager` covers one).

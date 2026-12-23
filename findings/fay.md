# fay: first-time user test of Typo 0.1.26

Terminal 100x30 (some steps at 100x45/60 to read long output, and 40x12). Model: openrouter/moonshotai/kimi-k2.6.
Shots are in `~/develop/typo-lab/naive/users/fay/shots/`. All commands below are `~/develop/typo-lab/naive/ux fay ...`.

## 1. Steps
| Screen | What I wanted | Clear? | What happened |
|---|---|---|---|
| Trust this folder? | get in | partly | Chose "Always trust". Lists 102 skills from PARENT folders under "This folder contains" |
| Welcome | know what to do | yes | Good. `/panel control` and `0.0%/262k (auto)` unexplained |
| Chat | ask | partly | Answered. The model's reasoning looks exactly like the answer |
| `/` menu, `/name` | name the chat | partly | Enter on `name` printed `Usage: /name <name>`; typed `/name Tides talk`, footer showed it |
| `/new`, `/resume` | leave and return | yes | Worked, history restored |
| `/tree` | go back to an earlier message | partly | "Summarize branch?" unexplained. My old question came back into the input box (good) |
| `/tree` again | which branch am I on | partly | Only a small dot marks the current path; the chat screen says nothing |
| `/export` | save as a file | yes | HTML written; name `pi-session-<timestamp>_<uuid>.html`, no folder shown |
| `/share` | share | yes | Menu says "secret GitHub gist". Not run |
| `/hotkeys` | find new-line key | yes | Very useful list |
| Input | edit 3 lines, cancel, restore | no | Ctrl+C cleared silently. Ctrl+Y did nothing for it; Ctrl+- (undo) restored |
| Input | paste 60 lines | yes | `[paste #1 +60 lines]`, all 60 sent |
| `@pic` + Tab | attach a file by name | yes | Quoted the name with a space for me |
| `@/abs/.../home.apng` | attach picture (I mistyped) | no | Sent with no warning; the model found home.png itself |
| Ctrl+X, Option+C, Ctrl+Shift+X | copy | yes | All copied, with confirmation |
| `/mcp` | add a server | no | "Add them to .../mcp.json" with no format and no add action |
| Chat: "add an MCP server..." | add it | partly | Assistant ran `typo mcp add`; then wrongly claimed the npm package does not exist |
| `!typo mcp ...` | add/check | no | Output printed over the footer while running |
| Chat: get-sum | use a tool | partly | 42, after a failed script; raw JavaScript shown under `[codemode]` |
| `/mcp disable`, `/mcp remove` | off, then remove | no | Disable worked ("is off"); no remove inside Typo |
| Broken server | see the error | no | `/mcp` said "starting" the whole time |
| `/skills` | learn about skills | no | RAN an unrelated skill and sent it to the model |
| Ctrl+R, 6 | browse skills | yes | Good panel |
| Make a skill | create and use | no | Assistant wrote broken YAML; `/reload` reported success; `/haiku` unknown. Error only in panel. Fixed, then `/skill:haiku rain` worked |
| `!for ... sleep 1` | long command | no | No running state or stop hint; Esc did stop it and kept what I had typed |
| Background shell, Ctrl+R | see and stop | yes | Excellent: listed, timer, X, confirm |
| `/context` | how full | no | Unknown command. Footer `11.5%/262k` is the only sign |
| `/compact` | shorten | yes | `Nothing to compact (session too small)` |
| Bad arguments | break it | partly | Most are good; `/theme blorp` switched theme |
| `/thema` | (typo) | no | RAN the skill agentmail-check-email |
| Ctrl+C | odd moments | partly | Closes dialogs; silent when the input is empty, idle or working |
| 40x12 and back | resize | yes | Everything stayed usable |

## 2. Problems, worst first

### Blocker
None. I got past everything.

### Major
**M1. A mistyped or unknown slash command runs an unrelated skill.**
Screen: typing `/thema` shows only `→ skill:agentmail-check-email [p] Read, search, summarize, and triage AgentMail inboxes…`; Enter sends it: `Got it — loaded the agentmail-check-email skill`. `/skills` did the same with `sandbox-migrate-to-next`.
Repro: `type "/thema"`; `key Enter`. Or `type "/skills"`; `key Enter`.
Who: anyone with a typo and installed skills. A skill that sends mail or deploys could act; money is spent.
Shot: 84-thema-menu.png, 52-skills.png.
Smallest change: Enter runs a skill only when the typed text starts its name or the user moved onto it. Otherwise print `Unknown command "/thema". Did you mean /theme? Type /help to see commands.` Make `/skills` open the Skills panel.

**M2. A running `!command` draws over the screen and looks unsent.**
Screen: the command stays in the input box, `tick 1 … tick 5` print below it where the footer was. No "running", no timer, no "Esc".
Repro: `type '!for i in $(seq 1 100); do echo tick $i; sleep 1; done'`; `key Enter`; wait 4s.
Who: anyone running a slow command; they think Typo is broken or that Enter did not work, and may Ctrl+C twice and quit.
Shot: 62-running.png, 39-mcp-readd.png.
Smallest change: clear the input, keep output inside the transcript, show `Running shell command · 4s · Esc to stop`.

**M3. `/theme blorp` silently switches to another theme and leaves the screen half painted.**
Screen: `Theme: system`; dark background with white blocks behind all earlier text.
Repro: with theme paper on a light-background terminal setup as here, `type "/theme blorp"`; `key Enter`.
Who: anyone who mistypes a theme name.
Shot: 74-theme.png.
Smallest change: do not switch; print `No theme "blorp". Themes: obsidian, freepi, freepi-day, ember, nord, paper, system, … Theme unchanged: paper.` Redraw the whole transcript on every theme change.

**M4. A skill that fails to load is not reported.**
Screen: `Reloaded keybindings, extensions, skills, prompts, themes, and context files`, then `Unknown command "/haiku".` Only Ctrl+R, 6 shows `Not loaded ! haiku/SKILL.md Nested mappings are not allowed in compact mappings at line 2, column 14`.
Repro: create `.agents/skills/haiku/SKILL.md` with `description: Answer any topic with a haiku. Trigger: "haiku"`, then `type "/reload"`; `key Enter`.
Who: anyone writing a skill; they believe it loaded.
Shot: 59-haiku-panel.png.
Smallest change: after reload add `1 skill did not load: haiku (the description contains ":" and needs quotes). Ctrl+R, then 6, for details.`

**M5. A broken MCP server shows "starting" and never says why.**
Screen: `→ broken · starting · codemode`; Enter offers only Reconnect / Exposure / Disable. Unchanged 15+ seconds later.
Repro: `type '!typo mcp add broken -- blorptool --go'`; `key Enter`; `type "/reload"`; `key Enter`; `type "/mcp"`; `key Enter`.
Who: anyone with a wrong command or missing PATH entry; they wait for nothing.
Shot: 49-broken-panel.png.
Smallest change: `broken · failed: command "blorptool" not found. Check that it is installed and on PATH.`

**M6. The "command not found" error is a raw OS error.**
Screen: `No such file or directory (os error 2)`. The assistant read it as "the package doesn't exist", which was false (`npx` was missing from PATH; with the full path the same package gave 17 tools).
Repro: add a server whose command is not on PATH; `!typo mcp list`; `/mcp reconnect <name>`.
Who: new MCP users, and the assistant helping them.
Shot: 38-mcp-list.png, 50-reconnect.png.
Smallest change: `Could not start "npx": command not found. Install it or give its full path, then /mcp reconnect everything.`

**M7. A mistyped `@file` is sent without a warning.**
Screen: `Describe this picture in one sentence: @/Users/…/brand/home.apng` went out; only the model noted the file did not exist and picked another one.
Repro: `type "What is in @nothing.txt"`; `key Enter`. (I observed it with the absolute picture path above.)
Who: anyone attaching a file; the answer can be about the wrong file.
Shot: 30-pic-answer.png.
Smallest change: keep the text in the box and show `No file at …/home.apng. Fix the path, or press Enter again to send it as plain text.`

**M8. Adding and removing MCP servers is not possible from `/mcp`.**
Screen: `No MCP servers configured. Add them to …/mcp.json or .pi/mcp.json.` and `Usage: /mcp, /mcp login [server], … /mcp disable <server>`.
Repro: `type "/mcp"`; `key Enter`; `type "/mcp add everything npx -y …"`; `key Enter`; `type "/mcp remove everything"`; `key Enter`.
Who: every new MCP user; I only got further by asking the model.
Shot: 34-mcp.png, 46-remove.png.
Smallest change: accept `/mcp add` and `/mcp remove` (the `typo mcp` CLI already has both). Until then: `No MCP servers yet. Add one with: !typo mcp add <name> -- <command>`.

**M9. Model reasoning is indistinguishable from the answer.**
Screen: `The user is asking a general knowledge question - … I should just answer concisely` in the same black text directly above the real answer; for neap tide it reads as the answer given twice.
Repro: `type "In one sentence, what is a tide?"`; `key Enter`.
Who: everyone, on every message with this model; they may copy or trust the wrong paragraph.
Shot: 04-answer.png, 15-branch-answer.png.
Smallest change: dim it and head it `Thinking (Ctrl+T to hide)`.

### Minor
1. Ctrl+C clears the input with no hint (22-cleared.png). Add `Input cleared · Ctrl+- to undo`. On an empty input, idle or working, add `Press Ctrl+C again to exit` (77-ctrlc-idle.png).
2. Trust dialog says `This folder contains:` for skills in parent folders (01-start.png). Say `Typo will also load:`. `Enter save` should be `Enter select`.
3. `/tree` asks `Summarize branch?` with no reason (13-navigate.png). Say `Keep a short summary of the messages you are leaving?` After it, say `Went back. The old messages are kept; /tree shows them.`
4. No branch indicator in the chat or footer. Add `branch 2 of 2` next to the session name, and a key line in the tree: `• = the path you are on`.
5. `/context` is unknown (69-context.png) and `/session` shows 801,271 total tokens but not how full the context is. Add `Context: 11.5% of 262k used · /compact shortens it` to `/session` and accept `/context`.
6. Export name is `pi-session-…_<uuid>.html` for a session I named (17-export.png). Use `tides-talk-2026-12-23.html` and print the full path.
7. Two words for one thing: `/name` and `/rename`, "session" and "conversation"; MCP `is off` vs `disabled` vs `disable`.
8. `[codemode]` with raw JavaScript and `mcp__everything__get_sum` for a simple tool call (44-mcp-use.png). Collapse to `● everything get-sum(19, 23) → 42`.
9. `(direct, global)`, `(codemode, global)`, `Exposure` are not explained.
10. `Option+C` says `Copied code block #1` for the latest block; say `Copied the last code block (python)`.
11. After making a skill, `/haiku` is unknown; only `/skill:haiku` works. Say `Unknown command "/haiku". Did you mean /skill:haiku?`

## Error messages judged
| Message | What happened? | What next? |
|---|---|---|
| `Usage: /name <name>` | yes | yes |
| `Usage: /mcp, /mcp login [server], …` | partly (does not say "add" is unsupported) | no |
| `No such file or directory (os error 2)` (MCP) | no | no |
| `Unknown command "/haiku". Type /help…` / `"/context"` | yes | partly |
| `Nothing to compact (session too small)` | yes | fine |
| `Unknown thinking level "enormous". Available levels: …` | yes | yes |
| ``Unknown /permissions argument `maybe`. Use …`` | yes | yes |
| `Could not export to /nope/nowhere/x.html: No such file or directory (os error 2)` | yes | partly; say `the folder /nope/nowhere does not exist` |
| `No matching models. Ctrl+U clears the search. ← opens + Add provider.` | yes | yes |
| `No MCP server named "nothere".` | yes | partly; list the names |
| `Choose a code block from 1 to 2.` | yes | yes |
| `Usage: /sound […]`, `Usage: /tools […]` | yes | yes |
| `/theme blorp` -> `Theme: system` | no | no |

## 3. Already clear, keep it
- Welcome box and the one-line hints.
- `@` completion, including quoting names with spaces.
- `[paste #1 +60 lines]`.
- `/name`, footer showing the name, `/resume` list.
- `/tree` putting the old question back in the input box.
- `/hotkeys`; copy confirmations; the code-block picker.
- Skills panel; background shell list with timer, X and confirm.
- Esc stops a shell command and keeps typed text.
- `No matching models…`, the `/thinking` and `/permissions` errors.
- 40x12 layout.

## 4. Would I keep using it?
Yes for chat, files, copying, resume and background commands, which worked at once. The moment I would have stopped trusting it is when `/skills` and then `/thema` ran skills I never chose, one of them about reading email. I would have given up on MCP at `No MCP servers configured. Add them to …mcp.json` if I had not thought to ask the model, and the `!` command screen would have made me think it had crashed.

## Not verified
- `/share` was not run (it would publish a gist). Exported HTML was not opened.
- Ctrl+V picture paste and Shift+Enter were not tried (Ctrl+J was used). `/compact` was not seen compacting a long session.
- `npx` was missing from this test's PATH because of the test harness; only Typo's message about it is a Typo finding.

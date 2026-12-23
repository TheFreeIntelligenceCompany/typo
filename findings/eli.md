# eli: first-time user, typo 0.1.26, model kimi-k2.6, 100x30 then 80x24

Shots: `/tmp/ux-kit/users/eli/shots/<name>.png`. All commands start with
`cd ~/develop/typo-lab/naive`. Setup: `./ux eli signin; ./ux eli start 100 30`.

Count: 2 blocker, 7 major, 9 minor.

## 1. Steps

| # | Screen | I wanted | Next key (why) | Clear? | What happened |
|---|--------|----------|----------------|--------|---------------|
|1|Trust this folder?|trust my folder|Down Down Enter (list)|partly|Trusted. Box says the folder "contains" 102 skills that live elsewhere.|
|2|Home|make a web page|type, Enter|yes|Two files written without asking.|
|3|Working|know what/when|watch|partly|Write rows and diff were readable. "Finished" = the Working line vanished.|
|4|Idle|find permissions|`/perm` Enter (autocomplete)|yes|Clear 4-mode list. I was in `unrestricted`; nothing had told me.|
|5|Mode list|ask more|Down Down Enter|yes|"Lasts until you exit" shown; footer `ask mode`.|
|6|Allow edit to index.html?|allow|Down Enter|partly|Allowed every edit, not just this file.|
|7|Allow bash?|say no|Esc (`Esc deny`)|yes|Not run. Row says `failed`.|
|8|Chat|take the grant back|`/permissions`|no|Grant not listed.|
|9|Chat|same|`/permissions status`|no|`1 session-approved`, unnamed.|
|10|Chat|same|`/permissions reload` (guess)|no|Switched to `unrestricted`; grant kept.|
|11|Working|send a second message|type, Enter|no|A box was open: text lost, command approved.|
|12|Working, no box|queue a message|type, Enter|yes|`Steering: ...` shown above the input.|
|13|Working|stop half way|Esc|yes|Stopped; queued text came back to the input.|
|14|Idle|plan first|`/plan` Enter|yes|Asked what to build, then planned, waited for "yes".|
|15|Chat|two helpers|plain words|yes|Agents box with `/panel to watch or stop`.|
|16|Panel/Agents|watch, message, stop|Enter, M, X|yes|All worked; message shows `waiting, read after this step`.|
|17|Panel|get back|Esc (`Esc chat`)|yes|Back in chat every time.|
|18|Panel 1-7, keys and click|visit all|1-7, click tabs|yes|All reachable. Grant list and `X ask again` found on tab 7.|
|19|Panel/Changes|undo one change|u, x, d, Backspace (guess)|no|Nothing happened.|
|20|Chat|undo|`/undo`, `/undo list`|no|`Use /free to switch to a FreePi account first.`|
|21|Chat|undo|`!rm a.txt` (`! shell`)|partly|Removed; no confirmation.|
|22|Panel/Changes|commit|C|yes|Failed: no git name/email.|
|23|Chat then panel|fix, commit again|`!git config ...`, C|partly|Message had to be retyped; then `Committed ddda61f.`|
|24|Chat|goal|`/goal <text>`|yes|Goal line with step count.|
|25|Working|stop goal|Esc, then `/goal clear`|yes|`Goal still active · /goal clear ends it` then `Goal cleared.`|
|26|Chat|repeat|`/loop 1m say the word tick`|partly|Scheduled; no stop instruction. First tick restarted the cleared goal's work.|
|27|Panel/Schedule|stop repeat|4, X, Enter|yes|`Delete "..."?` then `Deleted.`|
|28|80x24|redo 5 and 6|same keys, clicks|yes|All worked. `• medium` cut off; Changes hint bar drops `1-7 or ←→ section`.|

## 2. Problems, worst first

### B1 (blocker). A permission box swallows my typing, and Enter approves the command
Screen: `Allow bash to run this command?  touch marker.txt  → Allow once` while `wait, do not` sits in the input.
Reproduce: `./ux eli type "/permissions ask"; ./ux eli key Enter`, then
`./ux eli type "Think step by step, then run: touch marker.txt"; ./ux eli key Enter; ./ux eli type "wait, do not";`
`./ux eli wait 20 "Allow bash"; ./ux eli type " do that yet"; ./ux eli key Enter`.
Result: ` do that yet` is discarded, the command runs, `wait, do not` stays unsent. It also happened by accident:
my whole follow-up vanished and `sleep 25` was approved.
Who: anyone typing while Typo works. They approve a command they never read, possibly a destructive one, and lose the message.
Shots: r1-typed, r2-dialog, s15-typing, s16-queued.
Smallest change: when the input is not empty (or a key arrived in the last second), open the box with no option
selected, ignore Enter until an arrow key is pressed, keep typed characters in the input, and show
`You were typing. ↑↓ to choose, then Enter. Your text is kept.`

### B2 (blocker). Undo is not available to me
Screen: autocomplete `undo [list|N] — Review or restore a project file checkpoint`; result `Use /free to switch to a FreePi account first.`
Reproduce: `./ux eli type "/undo"; ./ux eli key Enter` (same for `/undo list`). The Changes panel has no undo either.
Who: anyone on their own provider key who wants a change back. The advertised command does nothing.
Shots: u1, u2, p-undo.
Smallest change: let `/undo` restore local checkpoints for every provider. If it must stay gated, say
`Undo needs a FreePi account. To undo now: ask "revert <file>", or !git restore <file>.`

### M1 (major). `/permissions reload` drops me to `unrestricted` and keeps the grant I wanted gone
Screen: `Reloaded permissions. Permissions mode: unrestricted ... 1 session-approved`; `ask mode` disappears from the footer.
Reproduce: in ask mode choose `Allow edit for this session`, then `/permissions reload`, `/permissions status`.
Who: someone trying to tighten control ends up with none. Shot: s13-reload.
Smallest change: reload keeps the mode in use, and prints `Rules reloaded. Mode is still ask. Session approvals: edit (remove in /panel, 7 Permissions, X).`

### M2 (major). A stopped and cleared goal starts again on the next scheduled prompt
Screen: `Goal cleared.` ... `❯ [loop cron-1] say the word tick` ... `No files were created - the bash command was aborted ... I need to create the files one at a time.`
Reproduce: `/goal Create n1.txt to n8.txt one at a time, running sleep 6 before each one`; Esc; `/goal clear`;
`/loop 1m say the word tick`; wait 60s. n1.txt and n2.txt were created.
Who: anyone who cancels work; files and commands they cancelled still run, unattended.
The todo list also stays (`☑ Todos (1/9): ● Create n2.txt`, `Task list 1 of 9 done`). Shots: l2, l4.
Smallest change: `/goal clear` clears its todos and tells the model `The user cancelled this goal. Do not resume it.`
Print `Goal cleared. Its task list is removed.`

### M3 (major). The footer says `(auto)` while the mode is `unrestricted`, and nothing says the default runs everything
Screen: `$0.000 0.0%/262k (auto)` at first start; files are written without a question.
Reproduce: start, look at the footer, then `/permissions` (✓ is on `unrestricted`).
Who: I believed I was in `auto` mode ("ask only when it looks risky"). Wrong belief about safety. Shots: s02-home, s06-permissions.
Smallest change: always show the mode, e.g. `runs without asking · /permissions`, and change `(auto)` to `(auto-compact)`.

### M4 (major). `Allow edit for this session` covers every file, and the way back is hidden
Screen: title `Allow edit to index.html?`, option `Allow edit for this session`; later style.css changed with no question.
`/permissions status` says only `1 session-approved`. The remove key exists only on panel tab 7.
Reproduce: ask mode, request an edit, choose option 2, request an edit to another file.
Who: they think they allowed one file. Shots: s08-prompt, s12-status, p100-7b.
Smallest change: `Allow all file edits until you exit`, then one line `Undo this in /panel > 7 Permissions.`
and in status `Allowed until you exit: edit`.

### M5 (major). The main assistant is not told that I messaged or stopped a helper
Screen: `a.txt exists with content Z (should have been A - the subagent made a mistake)` and `sa-2 was aborted`;
second run: `There's a ~45–47 second ceiling being hit.`
Reproduce: two helpers that `sleep 40`; `/panel`, Enter, `M`, `Write the letter Z instead`; select agent 2, `X`, Enter.
Who: the user is told their own actions were failures, is offered a "fix" that reverses them, and gets an invented cause. Shot: s33-done, n8.
Smallest change: add to each result returned to the main assistant `The user stopped this agent.` /
`The user sent it: "..."`.

### M6 (major). Trust box promises 102 skills; the Skills section says there are none
Screen: `This folder contains: · 7 skills from .../develop/.agents/skills · 95 skills from .../.agents/skills`
versus `No skills yet.` after choosing `Always trust this folder`.
Reproduce: start in a new empty project, trust it, `/panel`, `6`. Note: these folders are outside the project and outside my HOME.
Who: cannot tell what was loaded or what they trusted. Shots: s01-start, p100-6.
Smallest change: heading `Trusting also loads these, from folders above this one:` and list the loaded ones on tab 6
(or, if they are not loaded, leave them out of the trust box).

### M7 (major). Failed commit gives a half command and throws away my message
Screen: `Not committed: git needs your name and email: git config --global user.name and user.email`; next `C` shows `> ` empty.
Reproduce: HOME with no git identity, panel `3`, `C`, type a message, Enter, then `C` again.
Who: new machines; they retype and have no command to paste. Shots: u7.
Smallest change: keep the message in the box and print
`Not committed: git needs your name and email. Run: !git config --global user.name "Your Name" && git config --global user.email you@example.com`

### Minor
- m1. The model's thinking prints in the same style as its answer (`The user wants me to...`, `The user pasted the instruction block again`), so plans appear twice (s21, s23). Change: dim it under a `thinking` label or fold it.
- m2. A denied or Esc-stopped command reads `· failed`; in s10 the `✓ Edited` result sits under the Bash row and looks like its output. Change: `· denied` / `· stopped`, and keep each result under its own row.
- m3. With a permission box open the status still says `Thinking · Esc to stop` while Esc means deny (s08). Change: `Waiting for your answer above`.
- m4. After stopping one of two helpers the footer still says `● 2 agents working`, and the stopped one is counted under `Finished` (s31, n7). Change: `1 agent working`, `Done 1 · Stopped 1`.
- m5. Panel `Cost $0.0032` while the footer says `$0.021` / `$0.038` (s26, n2). Change: show the footer's total.
- m6. `Loop cron-1 scheduled [1m]` does not say how to stop (l1). Change: `Repeats every 1m: "say the word tick". Stop it: /panel > 4 Schedule > X.`
- m7. `As of the start of this turn. Changes apply when it ends.` appears twice on Permissions and also on MCP; I could not tell whether a mode change waits for the turn to end (n-p7; not tested). Change, once: `A new mode applies after the current reply finishes.` (only if true).
- m8. One click on a permission mode applies it at once, while one click on a file only selects. A stray click can turn on `Run everything without asking` (c100-perm). Change: click selects, second click or Enter applies.
- m9. Two names and unexplained words: `Sleeper B` / `sa-2`, `/panel` / `/tasks`, `Steering`, footer `R4.3k CH87.7%`. Change: use `Sleeper B` and `/panel` everywhere; `Queued: ... (read after this step)`.

## 3. Already clear, keep
- The `What may Typo do without asking?` list, and `Permission mode: ask. Lasts until you exit; /permissions save keeps it.`
- The permission box showing the exact diff or command, with `Esc deny`.
- Queued message line, and Esc putting it back into the input.
- `/plan`'s description and that it waited for agreement.
- Agents box under Working with `/panel to watch or stop`; the panel's hint bar; `Esc chat` / `Esc back`; stop and delete confirmations.
- `waiting, read after this step` on a helper message.
- `Commit all 4 files on main: what changed?` and `Committed ddda61f.`
- `Goal still active · /goal clear ends it`.
- Panel `You allowed for this session` with `X ask again` and `Typo asks again before it uses edit.`
- Tabs and rows work by mouse, at both sizes.

Not checked: whether `/new` clears a session approval; whether helper C ever read my `also say pear`; `/free` (account sign-in).

## 4. Would I keep using it?
Yes for small jobs: the panel, helpers, plan and commit screens are easy to follow. I would have given up trusting it
the moment my typed "wait" ran the command instead, and again when `/permissions reload` left me on `unrestricted`
with the grant still there. At the `/undo` message I would have gone back to plain git.

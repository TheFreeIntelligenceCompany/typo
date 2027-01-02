# Typo (`pi-port`) Changelog

## Unreleased

## 0.1.70

- **Added: automatic fast-model todo reconciliation.** Whenever unfinished todos exist, Typo now runs a lightweight non-blocking background check (after subagent results, every 5 tool calls, and at turn end) using the fastest available model to monotonically advance completed/active todos (`pending` → `in_progress` → `done`) even when the main model forgets to call the `todo` tool.

## 0.1.69

- **Added: click the footer's `● N background command · /shells` line** to immediately open the live background shell window (works both mid-turn and while idle).
- **Fixed: eliminated the remaining 1-row fullscreen layout jump** by omitting the popping `↳ Tip:` wait row in fullscreen mode.

## 0.1.68

- **Added: built-in Devin CLI (`devin acp`) external harness preset** with `--model` / `DEVIN_MODEL` passthrough (for Cognition SWE models like `swe-2` / `swe-2.1`) and automatic `typo_bus` MCP bridging.
- **Changed: `Esc` clears the Aside box** when idle (hint updated to `Esc · /aside clear to hide`).
- **Fixed: steady 1-row status slot above the composer** in fullscreen mode so `Waiting for model…` appearing and disappearing no longer bounces the transcript up and down.

## 0.1.67

- **Fixed: active todos no longer stall after compaction or during long turns.** Unfinished todos (with their exact IDs and statuses) are now re-anchored to the model right after compaction, whenever `subagent` / `wait_subagent` returns, and every 5 tool calls since the last `todo` update—without invalidating the prompt cache.

## 0.1.66

- **Changed: `Run freely (unrestricted)` no longer prompts on `KeyScript` checks** (including for subagents inheriting unrestricted mode), while direct credential-file reads and explicit `deny` rules remain blocked. In `ask`/`auto` modes, choosing `Always allow` on a `KeyScript` prompt now saves a script-scoped glob rule (`*<script>*`) so different commands referencing that trusted script are covered.

## 0.1.65

- **Changed: parallel `tasks` subagent groups now run in the background by default.** The main agent stays responsive to user messages (waking `wait_subagent` immediately when you type), can steer or message running subagents via `send_message`, and updates todos as each subagent finishes instead of blocking until the slowest one completes (pass `background: false` to block synchronously).

## 0.1.64

- **Added: `Always allow` option in permission approval dialogs.** Choosing `Always allow` saves a scoped `allow` rule (matching the command, path, or tool) into `~/.typo/agent/permissions.json` and applies it immediately for this session and any subagents.

## 0.1.63

- **Fixed: `todo` completion ergonomics and live progress.** `todo` now accepts `done: true` / `completed: true` on `set` and `update`, supports batch `update` via `items: [...]`, adds `action: "complete"` (for `id` or `ids`), shows active parallel counts (`Todos (2/6 · 2 active)`) when more than one item is in progress, and guides models to update todos incrementally as each step or background subagent completes.

## 0.1.62

- **Added: live fast-model AI summaries for subagents in `/panel`.** The `Agents` detail pane now shows a concise 1–2 sentence `Summary` of what the selected subagent is accomplishing, generated asynchronously on the fastest available model (`flash-lite`, `flash`, `haiku`, `mini`, etc.), and starts with `Task` collapsed to 2 lines until opened with `Enter`.
- **Changed: concise composer top-rule summary.** The session title on the composer border now shows a short 3–7 word AI summary of what's happening (or a filler-stripped fallback) instead of the raw first prompt.
- **Changed: `fullscreenBottomMargin` now defaults to `0`** to remove the extra blank row below the footer (explicit `settings.json` values are still honoured).

## 0.1.61

- **Added: click any tool row to toggle its details.** Clicking a `● <Tool>` row (such as `● Bash 2 times`, `● Read`, `● Agent`) or a `Ctrl+O to expand` / `Ctrl+O to open` hint toggles expanded tool output in place; click again to collapse.

## 0.1.60

- **Changed: collapsed `Edit` tool rows stay compact.** Edits now show a single summary line (`✓ Edited (+N -M) · Ctrl+O to expand`) instead of printing inline diff previews in the main transcript; press `Ctrl+O` to view the full diff.
- **Changed: removed the 900-second subagent timeout ceiling.** Subagents now run without an artificial 15-minute kill switch unless `timeout_secs` is explicitly passed.
- **Changed: rate-limited interactive audio cues.** Primary chimes/trills now enforce a 3-second global cooldown (8 seconds before repeating the same cue) so bursts of events never overlap or spam.
- **Changed: removed the redundant `agents working · /panel` footer line** since the bordered `Agents` card above the prompt already shows live subagent status.

## 0.1.59

- **Added: mouse click and scroll-wheel selection across the TUI.** The `↓ Jump to latest message · End` pill is now clickable, and modal pickers (`/model`, `/resume`, `/settings`, `/fork`, `/tree`, `/theme`, `/thinking`, `/scoped-models`, and confirmation/selection dialogs) accept mouse clicks and scroll wheel navigation (while keeping two-click safety on approval dialogs).

## 0.1.58

- **Fixed: `/undo` never overwrites a file saved at the same moment,** also on Windows and on disks such as USB sticks and network drives.
- **Fixed: a copy that `/undo` cannot remove because another program has it open** is named, and removed at a later start or `/undo`. This can happen on Windows.
- **Fixed: `/undo back` checks every file when the record of a cut-off undo is damaged or from an older Typo,** before it calls that undo settled.
- **Fixed: closing the terminal or stopping Typo no longer cuts a commit from `/panel` in half.** Typo waits up to 10 seconds for it (30 when you quit). A commit that takes longer is ended cleanly: no `index.lock` stays, and nothing stays staged that was not.
- **Fixed: a sign-in is no longer lost when Typo or an agent is stopped just while it renews it.** Typo first saves the new token, also when the terminal is closed or a scheduled run reaches its time limit. This covers subscriptions and MCP servers.
- **Fixed: Typo no longer asks you to sign in again when another Typo has just renewed that sign-in.**
- **Fixed: `typo trigger add --model` checks the model,** as `typo cron add` does. An unknown provider is refused, and a model that is not in Typo's list gives a warning.
- **Fixed: `/compact`, Bedrock and Codex over a WebSocket wait as long as the provider asks** before they try again, up to `retry.maxAgentDelayMs`. The working line shows the retry, and Esc ends the wait.
- **Fixed: one `Esc` ends the wait when sessions change** (`/new`, `/resume`), for the `SessionEnd` hooks, the `SessionStart` hooks after them, your extensions and MCP servers. The new session opens, and Typo says what did not run. A server that is still closing is closed before Typo ends.
- **Fixed: `Esc` stops `/reload` while it waits.** Before everything is loaded nothing changes; after that Typo goes on without waiting for your extensions, and says so.
- **Fixed: messages from hooks and extensions stay on screen when an extension changes the session,** in the full screen and in the inline chat, and after `/reload`.
- **Fixed: what waits during a reply or a command goes in the order you entered it.** `!` lines and commands no longer run before messages entered earlier, and a later message waits behind them.
- **Fixed: after a failed reply nothing that waited runs by itself.** Messages go back to the message box, waiting commands, `!` lines and further command-line prompts are named and `↑` finds them, and Typo says so. An unsent `!` line in the box is kept apart from returned messages, so it is never sent to the model.
- **Fixed: a message that a hook refuses also holds what waited behind it.**
- **Fixed: an error that cannot be printed because nobody reads the output no longer keeps Typo from ending.**
- **Fixed: in regular mode, dragging a short window narrower no longer leaves rows of the message box in the scrollback.** The box is drawn at half the width until the size is settled.
- **Fixed: in regular mode, text right under a long table shows while it is written,** not only when its line is finished.
- **Fixed: in `/doc`, your edit is no longer set aside when the model changes a line next to it.** Changes to different lines are put together, also when the file changed on disk. Only the same line changed in two ways, or text added at the same place by both, still sets your edit aside.
- **Fixed: the preview in a question scrolls through every row of a change.** Over 5000 rows, the middle was left out. Home and End go to its ends, replacing a file of up to 16 MB shows what is removed, and the full-screen view of a changed file no longer stops at 1500 lines.
- **Fixed: `/resume` and `/tree` close at once in a long conversation,** and opening a long session is faster. Every reply read `models.json` again when the conversation was drawn.
- **Fixed: after resuming a session from an older Typo, messages from agents show as the agents',** as they did live. They were missing, or looked typed by you.
- **Fixed: more commands that would read Typo's saved keys are refused:** code for `python -c`, `node -e`, `perl -e` and other interpreters that names the folder, `fd -x`, `xargs` after `fd`, `ls` or `echo`, `ln` and `mv` on the folder, and PowerShell's `Copy-Item -Recurse`.
- **Fixed: a command that runs a script which reads Typo's saved keys, or lists or copies their folder, is asked about in every mode.** A script that only names the folder is not. An `allow` rule with that `command` in `permissions.json` answers it for good.
- **Fixed: a `deny` rule for `read` also covers files you attach with `@file` or open with `/doc`.** An attached file is not sent, and Typo names the rule and how to allow it. `/doc` still shows you the file, but the model cannot read it and comments on it are not sent; the panel shows the whole reason. With an `ask` rule, you are asked when the model reads the open document.
- **Fixed: a `deny` or `ask` rule for writing a path covers every tool of Typo that saves a file there,** such as `agent_drive_get`, `create_artifact` and `generate_image`. It used to cover `write` or `edit` only.
- **Fixed: "Allow all" for `agent_drive_get` no longer lets it replace Typo's own settings.** That is asked about each time.
- **Fixed: a call in a Code Mode script that a `PreToolUse` hook changed is shown as it ran.** The finished line used to show the script's own arguments, and the hook's note was mixed into the value the script got. The note now stands at the end of the script's output, also when a rule refuses the call. A call that an extension changed is shown as it ran too.

## 0.1.57

- **Fixed: a mistyped key in `keybindings.json` no longer turns the action off.** The default key stays, and Typo names unknown actions, unusable keys and two actions on one key at start and after `/reload`.
- **Fixed: `/settings` says when a project sets an option.** The row says that `.pi/settings.json` wins after a reload.
- **Fixed: a broken `coordinators.json` is named** at start, after `/reload` and in `/coordinator`, so you know your profiles were not loaded.
- **Fixed: unusable `theme`, `retry` and `journal` values in `settings.json` are named.**
- **Fixed: an unknown theme in a project's settings is named**, with the file to fix.
- **Fixed: a `settings.json` you are not allowed to read** now says to check the file, not its JSON.
- **Fixed: a folder with only `.pi/coordinators.json` now asks for your trust,** and "Never trust" keeps the file from loading. Such a file can choose the model, tools and prompt.
- **Fixed: more shell commands are refused when they would show Typo's saved keys,** such as `diff -r`, `git diff --no-index`, `grep -d recurse`, `ag`, `7z` and `find -exec` on the agent folder or a folder above it.
- **Fixed: a misspelled key in `permissions.json` is reported** at start, on `/permissions reload` and in `/permissions status`, with the rule it is in and what happens to that rule.
- **Fixed: a question about an agent's multi-line command says that it has several lines,** not that it holds invisible characters.
- **Fixed: `typo guide permissions` says that SSH private keys are refused to the file tools only.** A shell command that you allow can read them.
- **Fixed: warnings and messages from `SessionStart`, `SessionEnd` and `Notification` hooks are shown.** The screen used to be painted over them. In the inline chat, `/new` also shows "New session started." again.
- **Fixed: when a `PreToolUse` hook changes a tool call, the chat shows what it now uses,** and the model is told, so it no longer guesses why the output is different.
- **Fixed: while a `Stop` hook runs, the working line says so,** with Esc to stop it. The screen used to look finished.
- **Fixed: in `typo mcp serve`, a `typo_prompt` call refused for its model or thinking level no longer leaves an empty conversation** in `typo_sessions`.
- **Fixed: in an editor, "MCP server not connected" starts on its own line,** not at the end of the reply.
- **Fixed: the RPC guide says how to answer a confirm dialog** (`confirmed`) and how to dismiss any dialog (`cancelled`).
- **Fixed: your own message shows every `$` you typed,** as in `for i in $(seq 1 9); do echo $i; done`.
- **Fixed: agent and workflow reports and `/tree` keep the `**` of code,** such as `a ** b`.
- **Fixed: the footer keeps `agent:NAME` in view down to 40 columns,** leaving out counts and the model name.
- **Fixed: `/aside off` also closes the answer box, and drops an answer still on its way.** The box says how to hide it.
- **Fixed: the goal line shows `follow-up 2/8` once Typo has gone on by itself,** instead of `step 1/9` beside the task count.
- **Fixed: switching from full screen to regular in `/settings` keeps the conversation on screen.**
- **Fixed: in regular mode, a long table whose rows do not start with `|` is shown once,** when it is complete. It used to be printed again and again while it was written.
- **Fixed: in regular mode, a long reply is no longer repeated when you resize the window while it is written.** Lines already shown keep their line breaks, and the reply goes on in the new width.
- **Fixed: in regular mode, making the window smaller no longer fills tmux's scrollback with copies of the message box** and the line above it.
- **Fixed: if Typo is killed while `/undo` restores files, the next start in that folder says so.** `/undo back` then puts every file and folder back as it was, also from a new session, and names any file that something else is in the way of.
- **Fixed: `/journal` knows what you took back with `/undo`,** so it no longer tells you to commit it.
- **Fixed: the model knows what your `/workflow run` did,** also when it failed or you stopped it. The report is saved in the conversation and shown again by `/resume`.
- **Fixed: when Typo's output cannot be written, as on a full disk, it says so in one line** and ends with exit code 1 instead of crashing.
- **Fixed: a long progress line that rewrites itself no longer pushes earlier output out of a `!` result,** and such output is not called truncated.
- **Fixed: your saved default model starts again** even when it is not one of your favourites. `--models` still limits a run to the models you name.
- **Fixed: `/model name` picks the model with that name,** such as `vendor/name`, not a look-alike like `name-abliterated`.
- **Fixed: the panel's Schedule and Skills pages scroll in a small window** with PgDn and PgUp.
- **Fixed: the permission mode message fits 80 columns,** including `/permissions save`.
- **Fixed: Enter on a provider's unchanged Name field keeps the name.**
- **Fixed: side questions (`? question`) are answered by your chat model when the automatically picked one is refused.** A failure now stays under your question, readable, and says what to do.
- **Fixed: `/aside` says its list is choosing the model for side questions,** not your chat model.
- **Fixed: `!git commit` without `-m` no longer hangs.** A `!` command that opens a full-screen editor or viewer is stopped and tells you what to do; editors with their own window still work.
- **Fixed: progress that rewrites its line shows as one line,** and a background command shows the line it is still writing.
- **Fixed: a failed background command no longer squeezes the other rows in `/panel`;** open it to read why.
- **Fixed: `!!` output no longer counts in the context percentage,** as it is never sent to the model.
- **Fixed: a paused loop no longer counts down in `/loop list`.** `/loop pause`, `resume` and `delete` accept `1` for `cron-1`, and say what to type when no loop is named.
- **Fixed: in full screen, live reasoning appears once,** in the chat, not again above the message box.
- **Fixed: `/resume`, `/fork`, `/clone` and `/import` say when they stopped running agents,** and the stopped agent's record says you switched sessions.
- **Fixed: the agent card of a worker fixing a review shows the problem** instead of "… [truncated]".
- **Fixed: the footer keeps `agent:NAME` and `coord:NAME` in view,** shortening token counts and the model name first.
- **Fixed: the automatic compaction line names Esc once.**
- **Fixed: the import and missing-folder questions show their title once.**
- **Fixed: Esc on a tool while a background command runs shows the tool once,** then the note about `/shells`.
- **Fixed: `/reload` starts your extensions again after their process has ended,** for example after Esc stopped one that was stuck.
- **Fixed: a message no longer vanishes after the extensions have stopped.** Typo says so once and goes on without them. If an extension could change what you send, the message stays in the box; if one checks tool calls, no tool runs until `/reload`.
- **Fixed: an extension that fails while handling a tool's result is reported in the terminal.** The model gets that result unchanged.
- **Fixed: a late error in an extension is a notice with the file and line,** instead of text written over the message box. `/extensions` lists it too.
- **Fixed: `typo list` and `typo install -l` say when a project's packages are left out** because the folder is not trusted.
- **Fixed: `typo remove` accepts a package as `typo list` shows it.**
- **Fixed: when an MCP server lists a tool Typo cannot use, the error names the tool and what is missing.**
- **Fixed: `/doc save` no longer replaces your unsaved edit with text the model wrote.** It says that your edit is set aside and that `/doc <file>` shows it, to be saved then.
- **Fixed: two `/doc` comments sent one after the other both take effect,** also when Typo changes the document while a comment is being answered. The second answer used to undo the first.
- **Fixed: leaving Typo asks before an unsaved `/doc` edit is lost,** in one question together with running work. This also covers `Ctrl+D` and `Ctrl+C` twice; when everything is saved, nothing is asked.
- **Fixed: the line about an unsaved `/doc` edit stays while the edit is out of sight,** also after `/doc close` and `/doc`.
- **Fixed: `/doc` comments and edits are kept when you open the same or another file, start or resume a session, or reload.** `/doc <file>` shows them again, `/doc <title>` a document that came from no file. A comment you were still typing is kept too.
- **Fixed: `/theme ` completion lists your own themes,** with the one in use first, so Enter does not switch away from it.
- **Fixed: `/skill:name` followed by a new line loads the skill,** with the rest as what you asked.
- **Fixed: workflow reports and `/workflow show` end cut text with `…`.** `/workflow status <run-id>` has the full output.
- **Fixed: `/workflow run` names the word it refused** and shows how to quote a value with spaces.
- **Fixed: a session started with `@file` is listed by what you asked,** not by the file's path.
- **Fixed: `typo -p` says on stderr when your input did not fit the model** and the answer comes from a summary.
- **Fixed: `typo --mode json ... | head -1` ends quietly** instead of failing with "Broken pipe".
- **Fixed: an empty `@file` gets a warning** that it was not attached.
- **Fixed: `typo preview --help` shows the shell commands,** not the `/preview` ones.
- **Fixed: `/doc` says when a comment's edit is not saved to the file.** Type `/doc save` to write it; closing the panel or opening another file keeps it, and `/doc <file>` shows it again.
- **Fixed: a command typed after a `/doc` comment runs as a command** instead of being sent as another comment.
- **Fixed: in regular mode `/doc` no longer offers the mouse wheel or a close mark,** which do nothing there. Use Shift+↑↓ and Alt+X.
- **Fixed: on a short terminal `/doc` asks you to enlarge it** instead of pushing the footer off the screen.
- **Fixed: resizing no longer scrolls the selected `/doc` paragraph out of view.**
- **Fixed: `/doc up`, `down`, `top` and `bottom` say when no document is open.**
- **Fixed: `/panel changes` says "detached HEAD"** instead of "on not on a branch".
- **Fixed: a commit refused because of conflicts tells you to resolve them** instead of pointing to a key that is not there.
- **Fixed: a `deny` or `ask` rule on reading a file now holds for every Typo tool that opens it,** such as `share_document`, `look_at_image` and `agent_drive_save`, and for the files `create_website` would publish. Only `read` and `grep` followed it before.
- **Fixed: in an editor (`typo acp`), the choice for the whole session names what it covers.** For `write` and `edit` it now reads "Allow all file changes for this session".
- **Fixed: `/panel permissions` says that in Ask me first Typo may answer routine questions from its own agents for you.**
- **Fixed: when `typo mcp serve` refuses a tool because nobody can approve it, it says how to allow it.** Start it with `--permission-mode unrestricted` or add a rule to `permissions.json`.
- **Fixed: stopping `/journal now` saves nothing,** and a summary the model could not write says which model failed. A working line shows while it is written; press Esc to stop.
- **Fixed: many waiting messages or `!` lines no longer push each other off a short window.** The first few show with how many more wait; Alt+Up takes them back.
- **Fixed: after a stopped or unreachable request, ↑ brings back the message you sent,** and Typo does not suggest ↑ when the message box is not empty.
- **Fixed: slow session hooks no longer look like a freeze** on `/new`, `/resume`, `/fork` and `/clone`. A working line shows; Esc stops a `SessionStart` hook.
- **Fixed: `/reload` says "Reloading…"** while slow extensions load.
- **Fixed: Esc during a `UserPromptSubmit` hook puts your message back in the box** and says it was not sent, instead of saying a hook blocked it.
- **Fixed: `/undo` says "Remove only" for a file it would delete,** not "Restore only", and then says it removed that file.
- **Fixed: a large `/undo` no longer looks frozen.** It shows how many files are done, Esc stops it with every file as it was, apart from ones edited meanwhile, which keep the edit and are named, and Ctrl+C pressed meanwhile no longer closes Typo.
- **Fixed: `/undo` and checkpoints are much faster with many changed files.** Restoring 3,000 files takes seconds, not minutes.
- **Fixed: an `/undo` that fails or is stopped also leaves folders as they were,** with their permissions and the empty ones.
- **Fixed: Typo waits as long as a provider asks before trying again.** If that is over a minute, it stops and tells you how long to wait.
- **Fixed: a session file that cannot be written is explained:** which file, and to check that you can write to it.
- **Fixed: a provider that goes quiet is no longer called unreachable.** Typo says how long it waited; try again or choose another model with `/model`.
- **Fixed: a server error or error page is one sentence in the chat,** not a page of HTML.
- **Fixed: a web page in place of a reply says so.** Check the address in `/provider`.
- **Fixed: a reply that breaks off and is tried again says so,** so the copies do not read as the model repeating itself.
- **Fixed: answering a plan with "Build as planned." or "build" ends planning,** so Typo no longer asks "You asked for a plan first" afterwards.
- **Fixed: a `deny` or `ask` rule works however you write the tool's name.** `Bash` or `Write` in `permissions.json` used to do nothing, without a word.
- **Fixed: a question from one of your `ask` rules no longer offers "Allow all … until you exit",** because the rule asks again next time. Choose `Allow once` or `Deny`.
- **Fixed: Ask when risky says when no classifier is connected** and that it asks each time, in `/permissions` and `/panel permissions`. Run `typo classify --list` to see the models you can connect.
- **Fixed: saving a permission mode says when this project's files hold a stricter one,** and `/panel permissions` marks that mode.
- **Fixed: `/permissions status` starts with what is wrong in a broken `permissions.json`.**
- **Fixed: an agent's question says "Left to you: …"** before the reason Typo did not answer it itself.
- **Fixed: Esc now stops everything that was waiting.** Queued commands and `!` lines no longer run afterwards: a single one returns to the box, otherwise they are listed and Up finds them.
- **Fixed: commands you queue are shown above the message box, and Alt+Up takes them back.**
- **Fixed: a message queued while a reply was failing returns to the message box.** Press Enter to send it.
- **Fixed: `/session` and `/name` show the whole conversation while Typo is working.**
- **Fixed: a message from a background agent is still shown after you resume a conversation.**
- **Fixed: after Ctrl+C on a workflow, the hint says Esc or Ctrl+C stops it.**
- **Fixed: cut command output no longer gives a wrong count of earlier lines.**
- **Fixed: a long table in a regular-mode reply is printed once, with its header.** Typo says it is writing the table until it is complete.
- **Fixed: a `/doc` comment whose answer is cut off or unreadable says so and leaves the document as it was.** Larger documents now get room for the whole answer.
- **Fixed: text pasted while writing a `/doc` comment goes into the comment.**
- **Fixed: `/doc` keeps the indentation of nested lists.**
- **Fixed: on a very narrow terminal `/doc` asks you to widen it instead of showing a cut box.** Alt+X still closes it.
- **Fixed: a commit refused in `/panel changes` shows the end of the hook's output,** where the failure usually is.
- **Fixed: leaving Typo while a `/panel` commit is running waits up to 30 seconds for it and tells you the result.** Ctrl+C stops waiting.
- **Fixed: `/panel changes` says a merge is in progress and can finish it,** even when no file differs.
- **Fixed: a pasted commit message keeps its subject and body on separate lines.**
- **Fixed: `mcp.json` with `servers` or `disabled` now says what to write instead.** Use `mcpServers`, and `"enabled": false`.
- **Fixed: prompt templates that could never run are named at start.** Rename one with a space or a built-in command's name; write text into an empty one.
- **Fixed: a settings.json that cannot be read now says why and where.** Correct that spot and type `/reload`.
- **Fixed: `/reload` names broken `mcp.json` entries.**
- **Fixed: `/reload` says when `permissionMode` in settings.json differs from the mode in use.** Type `/permissions <mode>` to change it.
- **Fixed: a setting with a value Typo cannot use is now named, with what it accepts.**
- **Added: `typo -p` says when it waits for piped input.** A script that leaves the input open no longer looks stuck; add `< /dev/null`.
- **Fixed: `"defaultTools": "read"` no longer takes every tool away.** Typo reads it as the list `["read"]` and asks you to write it that way.
- **Fixed: a reply is no longer cut in two by a second Thinking block.**
- **Fixed: your sent message shows what you typed.** `__init__`, `a**2` and `17*23` no longer lose characters, and lines keep their indentation.
- **Fixed: a question now names the "Allow ..." choice it says you can take back.**
- **Fixed: a renamed file in `/panel changes` says its old name and shows only the edited lines.**
- **Fixed: before replacing a very large file you can see what will be written.** Press PgDn to reach the end.
- **Fixed: clearing a name in `/resume` and pressing Enter removes it.**
- **Fixed: `/resume` shows each conversation's folder in an 80-column terminal.** Press Tab to see all folders.
- **Fixed: the trust question shows the whole warning about a broken `.pi/settings.json`.**
- **Fixed: typing a model's exact ID in `/model` selects that model.**
- **Fixed: `typo logout --help` or a mistyped argument no longer signs you out.** The same goes for `cron`, `trigger`, `timp` and `workflow delete`: asking for help or adding a stray word changes nothing.
- **Fixed: a prompt blocked by a hook now fails `-p` and `--mode json` (exit 1)** instead of looking successful. Cron and triggers record the run as failed.
- **Fixed: `typo trigger fire --data … name` works in either order,** and `--data` without a value starts no run.
- **Fixed: `typo cron add` refuses a model from a provider it does not know,** and warns when the provider's model list lacks the name or `--tools` names an unknown tool. Such a job used to fail on every run without a word beforehand.
- **Fixed: a default model that is not available is no longer replaced silently.** Typo names it and the one used instead; choose another with `/model`.
- **Fixed: `/settings` says when the permission mode shown is only for this session,** and what new sessions start on.
- **Fixed: `/theme` says when this folder's `.pi/settings.json` will override your choice** at the next start.
- **Fixed: closing the terminal at an approval question is no longer recorded as you denying it.**
- **Fixed: a message you send while another Typo works in the conversation stays in the box,** so you can send it after `/resume` or `/new`.
- **Fixed: exporting an unsaved conversation to HTML says what to do:** use `/export name.jsonl`.
- **Fixed: a conversation of only `!` commands is listed by its first command** instead of "(no messages)".
- **Fixed: you can type while `/compact` or `/workflow run` is at work.** The message box works as during a reply: your text is visible, a message you enter waits until the command ends, `/panel` opens, and a workflow's agents are listed as they run. Esc puts waiting messages back in the box and sends nothing.
- **Fixed: nothing typed during an extension's command is sent after you stop it.** It comes back to the message box as a draft.
- **Fixed: a `!` or `!!` command entered during a reply runs as your own command.** It waits above the message box until the reply ends, and is no longer sent to the model as a message.
- **Fixed: `!` alone shows how to run a command** instead of doing nothing.
- **Fixed: a question no longer says "You were typing" when you only entered a command.** Its first choice is selected and Enter answers it.
- **Fixed: a broken agent file is named.** Typo lists it at start with what is wrong, and `/agent` says why it could not be chosen.
- **Fixed: `/workflow list` names a workflow file it cannot read.** It shows the file and what is wrong with it, so you can correct it.
- **Fixed: a question from a background agent is shown at once.** Typo now answers it, or asks you, while the prompt is idle. If you are typing, it waits and tells you in one line; send your message and it is read first.
- **Fixed: Typo knows when background agents have finished.** It no longer says an agent has not reported when it has.
- **Fixed: an agent can report back without asking you.** A message from an agent to the main conversation no longer needs a yes. Messages to other agents still ask, and now say why. Your own deny and ask rules still apply.

## 0.1.56

- **The line above the message box says what you are working on.** It shows the conversation's name (`/name`), or else your first message. The name no longer repeats beside the folder at the bottom.
- **Typo answers its agents' routine questions.** In Ask me first and Ask when risky, the session's own model answers a routine question from one of its agents: an edit inside the project, a look around, a local git step, or a cargo build or test. You are asked about everything else, with a line saying why, and always about pushing, deleting, hidden files, credentials, build scripts, instruction files, commits that run hooks, replacing a file the agent has not read (or that changed since), git settings that define hooks or include project files, and anything while a `/plan` waits. What Typo answered is listed in the agent's details. For clients: `permission_request` gains `modeOnly` and `batchChanges`, a coordinator's `deny` carries a `reason`, and agent details gain `typoAnswered`.
- **`/provider` is now an overview of what you have left.** Opened without an argument, it lists everything connected — subscriptions, pay-as-you-go keys, local servers and Claude Code — in the layout of `/panel`, each row with how much is left: a subscription's tightest limit as a hairline with when it is back, OpenRouter and DeepSeek balances read only from their own official addresses, and Claude Code's limits read without sending a message. One quiet sentence beside the title says what matters most, once the reads have settled. Enter opens a provider as before, `C` connects another, `/` searches, `T` opens OpenRouter's top-up, and with a key in the terminal Claude's menu lets you choose what pays for Claude Code. Nothing is read offline.
- **`/provider` says plainly what is left.** A row reads `76% left` or `used up until January 11` instead of a bare percentage, an empty line no longer looks like a full one, and the row names the account's email. **A** adds another Codex or Claude account. The ChatGPT sign-in is called ChatGPT, not OpenAI.
- **`/model` says when a model uses your subscription.** Providers you signed in to with an account read `your subscription` (or `your ChatGPT sign-in`) in the price column; list prices are shown only for keys.
- **Several Claude and Codex accounts.** Keep a personal and a work subscription side by side (for ChatGPT plans, those signed in with **Sign in to OpenAI Codex**): on `/provider`, **Add another account** signs in to another one, or picks a Claude Code folder you already have. Each account shows what it has left, and **Use this account** switches with one key. Typo never switches by itself; when one reaches its limit, the message offers another that still has some left. Conversations and agents stay with their account.
- **Workflows are one thing now.** `/workflow run build goal="add a login page"` has a planner split the goal, workers do it in parallel and a reviewer check it. You can also ask Typo for it, or for your own steps in order without saving them. `build` is listed first in `/workflow list`.
- **The `build` workflow's reviewer can send work back.** It returns each problem to the worker that built that part, up to three times. Worker and reviewer keep their conversations, and the reviewer checks again after every fix. The session accepts the result and tells you in a sentence or two what was built, or what is still open.
- **Fixed: things that ran or were shown without your say.** A tool from an extension or MCP server called `read` or `grep` ran without a question, also in read-only mode. A tool call cut off by a Pi gateway could still run. Typo let its agents print tracked hidden files such as `.env` through `git diff`, `git show`, `git log -p` and `git grep`. A linked `AGENTS.md` in a project you have not trusted could put any of your files in the prompt. A provider's error could repeat your key. An exported conversation could run a script hidden in a session file.
- **Fixed: Typo no longer hangs or runs out of memory** when `settings.json` links to a device or a huge file, an approved file turns into a pipe, a program opens the message bus and stops halfway, or a workflow has thousands of steps in a row.
- **Fixed: conversations.** A summary no longer separates a tool call from its result. After renaming a conversation you had searched for, Enter opens that one. `/fork` keeps the earlier messages of imported conversations with numbered entries.
- **Fixed: `/provider` and `/model`.** A plan with two used-up limits shows when the last one is back, the open page follows changes made in another window, two accounts never share a name, very small prices are no longer `$0.00`, and almost empty or almost full limits say so.
- **Fixed: an error that only contains digits such as `50000` is not taken for a server error and repeated.** Workflow cards fit terminals narrower than 36 columns, and text that reverses what follows it is shown plainly.

## 0.1.55

- **Zero-curl TIMP setup & full in-TUI wallet commands.** `/timp setup` (and `typo timp setup`) now automatically installs the local `timp` verifier + SHA-256-verified NVIDIA `nvattest 2.1.0` when missing, creates your Base wallet, and displays the funding QR code with suggested amounts — without interrupting regular non-TIMP Typo users on startup.
- **All TIMP wallet commands inside Typo:** added `/timp reclaim` and `/timp withdraw <0xDestination> [--confirm]` (preview by default) right inside the TUI, plus `typo timp reclaim` on the CLI.
- **Zero-env `nvattest` discovery:** Typo prepends the verifier's `bin/` directory to the spawned proxy `PATH` so GPU attestation works out of the box without editing shell profiles.

## 0.1.54

- **TIMP defaults to Base mainnet production contracts and adds `/timp setup`.** Typo now defaults TIMP to Base mainnet (`8453`, `https://base-rpc.publicnode.com`) with the production `MarketChannel`, `ProviderMarket`, and bundled market policy for `Jaython/Qwen4-35B-A3B-FP8-Uncensored`. Run `/timp setup` directly inside Typo to create a wallet and display the Base funding address and QR code.

- **Fixed: a large measured input now brings the reply limit down with it.** `Estimate::request_with_policy` sized the reply from `Estimate::output_limit`, which knows only the estimate's running token count, while `fit_outbound_request` measures the actual outbound payload. When the measured input was the larger of the two the reply limit did not follow, so input plus output could exceed the context window: a 20,258-token request on a 32,768-token model still asked for 16,384 output tokens. A server that validates the sum, as vLLM does, rejects that outright instead of truncating. The reply is now also bounded by the window minus the measured input, and the emitted `budget_report` carries the limit handed to the provider adapter (an adapter may still adjust it - `src/responses.rs` enforces a floor of 16, and Codex requests omit the field). The bound deliberately does **not** come from the fitter's own `output_limit`, which is a tool-preview reservation capped at a quarter of the window: a small request still gets the model's whole output allowance.

- **Fixed: TIMP wallet screens and commands work on Base.** `/timp`, `/proof`, `/keeper` and `typo timp` used Base Sepolia also when the proxy paid on Base, so balances failed and `typo timp withdraw` refused. The network now comes from `TIMP_EXPECTED_CHAIN_ID` or the chain of `TIMP_RPC_URL`. On Base, set `TIMP_CONTRACT_ADDRESS`. `typo timp withdraw` asks once, before it closes deposits, and ends with an error if money may still be locked.
- **Fixed: TIMP offers the models that your market sells.** With `TIMP_MARKET_POLICY` set, `/model` lists the models that this policy approves and starts with the first one. It used to offer a built-in model that the market refused.

## 0.1.52

- **Security: the document panel could be used to read your credentials.** `share_document` loads a file by path and its `read` action returns the whole content to the model. It is classified read-only, so it ran without asking in every permission mode, and it was missing from the list of tools the credential floor guards — so a model following injected instructions could open `~/.typo/agent/auth.json` and read the API keys and OAuth tokens straight out of it, with no prompt. It is now covered by the same floor as `read`, and deny rules apply to it. Found by review before release, so no published version carried it. The panel also refuses anything that is not a regular file: a FIFO or `/dev/zero` reports zero length, which passed the size cap and let the read run without end.

- Added a live scrollable, closeable, interactively commentable shared document panel above the prompt (`share_document` tool and `/doc [<path>|close|up|down|top|bottom]`). Scroll with the mouse wheel or `Shift+↑`/`Shift+↓`; press `→` on an empty prompt (or click a block) to select blocks with `↑`/`↓` and leave inline comments (`│ > ... ↵ send`) answered asynchronously by the active main-thread model with live word-level diffs; close with the top-right `×`, `Alt+X`, or `/doc close`. Also skipped no-op mouse-motion repaints in fullscreen TUI to prevent hover flicker.

- **Typo now reads the output limit an endpoint states, instead of guessing one.** A listing that describes its models per modality keeps the context window under the text input and the reply ceiling under the text output, and Typo read neither: a model advertising a 1,048,576-token window and as much again of output was taken for an unknown model and given 16,384 — a 64-fold underestimate that silently cut long answers short. A limit counted in anything but tokens is ignored, and the largest value the `max_tokens` field will accept is no longer mistaken for what the model can actually write.
- **A reply cut off at the output limit no longer prints as if it were whole.** Asking for 9,000 numbers returned 5,616 with nothing to say the rest was missing. Print mode now says the limit ended the answer, and `--mode json` carries the same stop reason.
- **A cut-off reply that was hidden from the model no longer exits successfully having printed nothing.** The run says what happened and fails.
- **A tool call the model never finishes stops being asked for.** When a call is cut off at the output limit, Typo refuses to run it and tells the model to send it again, which usually works. Nothing counted those attempts, so a model that never manages a complete call was asked for ever: 52 paid requests in 45 seconds against an endpoint that always answered with a call of exactly the size it was allowed. Three attempts now, then the run stops and says so. The results explaining each refusal stay in the session, so the record shows what was tried.
- **No more flicker as the mouse moves over the conversation.** Mouse motion that changes nothing no longer forces a repaint, and frame draws are synchronised.

- A model's shell call is now bounded by default: `shellToolTimeoutSeconds` defaults to 600 seconds instead of unlimited. On terminal-bench 2.1 three of 87 runs ended on a command that never returned — `service postfix start`, a chess engine waiting on stdin, and a runaway query — against a median call of 6.7 seconds, and each took its whole session with it. The output so far still comes back with the timeout, so the model can re-run with a longer `timeout` of its own or with `background: true`. Raise the setting if your builds routinely run past ten minutes.
- Documented `"input": ["text", "image"]` in `models.json`. Without it Typo reads an image file but leaves the picture out of the request, which is what happens to a hand-written or undiscoverable custom endpoint entry, so images were being dropped on endpoints whose model accepts them.
- `benchmarks/harbor/typo_agent.py` takes `append_system_prompt`, `vision` and `settings` options, so prompt wording, image input and a setting can be measured against a released build before anything is baked into one.

## 0.1.51

- Per-model vs. session cost in footer: after switching models in a session where earlier models accrued spend, the footer now separates the active model's spend from the cumulative session total (e.g. `free ($9.865 session)`, `sub ($9.865 session)`, or `$0.042 ($9.907 session)`), while single-model sessions stay compact.

## 0.1.50

- Dropped image chips & pinned thumbnails: dragging or pasting a local image file path (including shell-escaped macOS screenshot paths like `/var/folders/.../Screenshot\ 2026-12-26\ at\ 10.38.52\ AM.png`) now collapses into a compact atomic `[image 1]` chip in the prompt box, pins a small right-aligned truecolor thumbnail preview directly above the input box while attached (up to 3 side-by-side, disappearing on delete or submit), and expands to `[image 1] (<path>)` on submit.
- Subscription & harness model selection: `/provider` → `Claude Code` (and `OpenAI Codex`) now puts **Choose a model** at the top of the menu, lists available models when picking the harness default model (instead of a blank text box), and adds a hint in `Anthropic` pointing Pro/Max subscribers to `Claude Code`.

## 0.1.49

- Live subagent token counters & friendly render-only tool verbs: `╭─ Agents` reserves a right-aligned `↓tok` badge (`reported + current-turn delta`, reset cleanly on `message_end`) and renders human-friendly tool phrasing (`Reading <path>`, `Searching <pattern>`, `Running <cmd>`) while preserving raw `activeTool` values for RPC clients.
- Intent-first `bash` / `powershell` descriptions: optional `description` parameter renders both the plain-English summary and `$ <command>` on line 1 (`● Bash Run unit tests · $ pytest -q`) so collapsed rows and one-line headers always show what executed, and preserves the description on the working line even during long commands.
- Contextual wait tips & humanized completion stamps: shows quiet rotating `↳ Tip:` guidance only during genuine >=6s waits (hiding wide-only tips on narrow terminals), formats completed reply footers as `✓ <duration> · <tok/s> · <timestamp>` (omitting `✓` on `length`-truncated replies), and nudges the model to give brief heads-ups before spawning subagents or multi-file edit batches.
- Inline image margins: `Read` image previews now align with a 3-cell left indent under the `✓ image/...` line and include a blank bottom spacer row so they never crowd the window border or the working line below.

## 0.1.48

- Live thinking preview: while a model is reasoning, Typo streams up to 3 compact rolling `│` lines of live thought directly above the working line and clears them automatically once thinking completes so the transcript stays clean.
- Live working line shimmer & telemetry: sweeps a theme-aware accent highlight across the active status text (respecting `NO_COLOR`), displays live `~tok` / `tok/s` counters, shows human-readable active tool verbs (`Reading <file>...`, `Editing <file>...`, `Writing <file>...`, `Running command...`, `Searching files...`, `Preparing tool`), and flags silent stalls (`quiet <dur>` after 15s, `Waiting for model · 0 tok yet` after 10s).

## 0.1.47

- `/coordinator` now uses Typo's standard centered floating `Modal` layout with `/model`-style scrolling profile tabs, `[ General ]` / `[ Advanced (Tools) ]` tabs, full-width selection highlights, 60×18 list scrolling, 3-way unsaved-changes confirmation (`Save` / `Discard` / `Keep editing`), and clean `Esc` cancellation.
- Model catalog refresh now sends `User-Agent: typo/<version>` to `pi.dev` so newly released models (including Claude Opus 5.6 and Sonnet 5.6) are discovered, stops caching 404 responses as fresh, and enables reasoning levels for Claude 5 / Haiku 4–5 / Fable models.
- Added post-session `/feedback` triage (`~/.typo/agent/feedback/`, mode `0600`) that analyzes the active session branch with secret redaction and lets you copy/share the Markdown postmortem or preview and save a reusable prevention `SKILL.md` (`~/.typo/agent/skills/` or trusted `.pi/skills/`).
- Text input modals now show `Ctrl+U clear` when pre-filled (dropping automatically on narrow terminals so `Esc cancel` always fits).
- Fixed right-side diff pane to use `git diff --no-ext-diff --no-textconv --no-color`, distinguish unchanged tracked files from new files, cap large new-file previews, and center the transcript "Jump to latest" pill in the left pane.
- `rm -r`, `chmod -R` and `chown -R` are no longer refused because of a `/` or `~` elsewhere in the command, as in `rm -rf dist && ls /` or a script that writes an nginx `location / {`.
- Typo installs and starts on older Linux systems, such as Debian 11 and Ubuntu 20.04, and Debian 12 on ARM. The installers chose a build that needs a newer system.
- `install.sh` works on a computer without Python and `jq`. It could download the Mac build on Linux.

## 0.1.46

- `/coordinator` (`--coordinator <profile>`) switches Typo into Coordinator Mode with saved profiles (`~/.typo/agent/coordinators.json`, optional trusted `.pi/coordinators.json`). The starter profile pairs a top-level Coordinator (read/search tools by default) with `planner`, `implementor`, and `reviewer`, and lets you add custom specialists (such as `tester` or `doc-writer`), pick each agent's provider/model, customize per-agent tools in an **Advanced (Tools)** tab, polish descriptions or audit for conflicting instructions using your default model (`/coordinator check`), and opt into nested sub-coordinator delegation.
- `/aside` (`? <question>`) runs a small, cheap companion model above the prompt that streams periodic plain-English progress summaries over changed files, token usage, todos/goals, and tool activity during long turns, and answers side questions at any time—even mid-turn—without interrupting or steering the main agent.
- Multi-line `Write` blocks in the transcript are compressed to a compact summary (`<N> lines · click for diff`), and clicking any `● Write` or `● Edit` block in fullscreen TUI opens a scrollable, colorized git diff pane on the right half of the viewport (`[×]` or `Esc` to close).

## 0.1.45

- With OpenRouter, the cost in the footer, `/usage` and the spending limit is what OpenRouter charged for each reply. Typo's own price list could be far too low for newer models.
- A command that writes a file with `cat > file <<'EOF'` and also uses `chown -R`, `chmod -R` or `rm -r` is no longer refused as reaching the credential store because the text of the file holds a `/`, such as `location / {` in an nginx config.

## 0.1.44

- A `/goal` with line breaks no longer repeats down the screen while Typo works.
- `/model` shows the thinking level of the highlighted model. `Shift+Tab` changes it, and Enter applies the model and the level together. Choosing the model already in use keeps a level set with `--thinking`.
- Claude Code's short model names say which model they are: `opus · Opus 5.6`.
- Claude Code models work with any sign-in Claude Code has: a subscription, an API key, or Bedrock, Vertex or Foundry. The footer and `/model` show which one pays. If the terminal has an `ANTHROPIC_API_KEY`, Typo asks once whether to use it or your Claude Code sign-in. `typo -p` and RPC cannot ask: there a key in the environment now pays, unless you have chosen the sign-in (`"claudeCodeUseApiKey": false` in `settings.json`).
- The footer shows how much of your Claude or Codex subscription's 5-hour and weekly limits is used and when they reset. `/usage` shows all of them, with the early resets Codex gives you.
- The spending limit covers Claude Code when an API key or a cloud account pays, with the cost Claude Code itself reports.
- The Agents tab of `/panel` shows an example to start from when no agent has run yet. Enter tries it.

## 0.1.43

- `/model` and `/thinking` say `Ctrl+S make default` instead of `Ctrl+S default`: Enter uses your choice now, Ctrl+S also starts Typo with it every time.
- Signing in over SSH, or on Linux without a desktop, no longer tries to open a browser there. The address is shown to open yourself.
- `/panel` has a **Usage** section with cost by model, tokens, messages and FreePi credits, with bars. `/usage` and `/cost` open it. `/session` still prints its text.
- Every `/panel` section has the same search row under the tabs: `/` starts it, words match in any order, the arrows move while you type, and `Esc` shows everything again.
- In `/panel`, `N` asks Typo to do something: say what to schedule, which service to connect, what a new skill or agent should do, or what to do with your changes. Asked during a reply, it starts when the reply ends.
- `/panel` Skills groups skills whose names start alike, headings show how many rows they have, Changes lists new files apart from edited ones, and the notes beside rows line up.
- A model you added yourself gets its price from models.dev when Pi's catalog does not list it, so a new Fireworks model no longer says `no price`.

## 0.1.42

- A Codex reply over WebSocket that the server or network cuts off is tried again, and the close code is shown.
- A prompt Gemini or Vertex blocks says so and is not sent again. A Google error inside a successful reply keeps its code, so a busy service is tried again. A Mistral error in mid-reply shows the server's message.
- After a model switch, long tool-call ids stay distinct instead of being cut into duplicates.
- Gemini below 3: images from several tool results no longer split the results into separate turns.
- Handing a session with two images in a row to Claude Code no longer adds an empty text block.
- A missing or failing AWS or Google credential is no longer reported as a network failure.
- An unreachable Vertex names the real host, not `{location}-aiplatform.googleapis.com`.
- Vertex sign-in errors say whether Google refused or could not be reached, name a damaged credentials file, and say what to run.
- `AZURE_OPENAI_RESOURCE_NAME` given an address says so instead of building a wrong one.
- A very large spending limit no longer stops Typo from starting.
- `/reload-app` and other hot restarts keep `/loop` and `cron_*` jobs.
- RPC: after `new_session`, `switch_session`, `fork` or `clone`, the peer bus, `abort` and the agent commands act on the new session.
- The HTML export of a long session no longer opens empty.
- Idle compaction no longer doubles the escapes of the previous checkpoint until they push out the history.
- Agent files may have comments after their values, and `/agent` says why a file was not loaded.
- `/undo` and checkpoints:
  - The line saying what was restored is shown once, not twice.
  - A lock left by a killed Git no longer stops every later checkpoint, and a session whose saved checkpoints are all damaged saves new ones again.
  - Undo no longer refuses with `core.filemode=false`, or when an ignored file sits under a path Git tracks as a file.
  - Files ignored through your own `core.excludesFile` are not saved or removed.
  - `/undo back` removes what the undo created, also where a tracked link had been or when the file is ignored.
  - New files that the undone `.gitignore` rules no longer cover are named.
  - "Restore only" works where a folder took a file's place.
  - A restore that fails on a full disk puts files back in an order that frees room first, and goes on past a file it cannot put back.
- A message to an agent that has left is reported as not delivered.
- Two terminals on one session can both send to other sessions.
- A workspace message that was sent but not acknowledged is reported as unconfirmed, not as "peer not found".
- Reopening the current session through a link no longer leaves it refusing every later save.
- A session missing its last newline opens from a file that cannot be written.
- `/resume` into another folder applies that project's stricter permission mode. It used to keep the old session's mode, so a read-only project could run freely.
- "Allow all ... until you exit" now holds across `/new`, `/resume`, `/fork`, `/clone` and `/agent` in the same folder. A session of another folder asks again.
- `edit` no longer doubles a line's indentation when `oldText` ends in spaces or tabs the file does not have; it says the text was not found. An `oldText` of only whitespace that is not in the file is no longer inserted at the start of a tiny file.
- `edit` and `write` on a file another program has locked can now be cancelled with Esc, and give up after 30 seconds with a message, instead of waiting for ever.
- An image of more than 128 megapixels is left out with a message, instead of taking gigabytes of memory and sometimes ending the program.
- A very thin image (such as 5000x1) is scaled down instead of being refused.
- With `images.autoResize` off, a damaged image is no longer sent to the model.
- `grep` keeps the matches it found when one folder cannot be read, and says which; before, only the error came back.
- `grep` with context lines reads UTF-16 files correctly.
- A `.gitignore` line such as `build**` now hides files from skills, prompts and themes, as in git.
- A tool call whose arguments break off at an unescaped quote followed by `}` is no longer run with half its content.
- Code Mode says which tool calls were cancelled because the script did not await them, and which `edit` or `write` calls failed; a cancelled `write` no longer leaves a new file empty.
- Code Mode scripts that look up the model catalog many times at once no longer use gigabytes of memory.
- Math after a URL is rendered again in Chinese and Japanese text and before `\)`.
- A formula with one very wide matrix cell and thousands of rows is shown as source instead of padding to megabytes; many URLs written without spaces no longer slow the screen; quotes nested with lists no longer run one column past the window.
- A git package pinned to a short commit id no longer makes `typo update --extensions` fail.
- When a package cannot be fetched at start, the error now says to start with `--offline` or names the `typo remove` command.
- The `typo remove` command suggested for a package folder that is gone now works: it names the full folder, with `-l` for a project package.
- An HTTP MCP server that says `retry: 0` and closes at once no longer makes Typo start curl over and over without pause.
- After a message over 16 MB or cut short, an MCP server is restarted on the next call instead of that call failing too, and the error names the server.
- A tool an MCP server lists twice, or two servers that would give a tool the same name, no longer declare it twice to the model; a warning names the server and tool.
- A helper program that ignores SIGTERM is no longer left running after its MCP server stops.
- An image from an MCP server that a model cannot take (SVG, another type, no data) no longer goes into the history, where it could make the provider refuse every later turn: SVG is read as text, a BMP is converted, and the rest is named.
- A U+2028 or U+2029 in a message, tool result or description no longer splits a frame to the extension host and leaves Typo waiting.
- An agent run by Claude Code, Codex or another harness no longer comes back empty when the harness writes bytes that are not UTF-8 to its error output, and a huge error line no longer becomes a huge error message.
- A line a harness writes that is not UTF-8 is skipped instead of ending the run with an unnamed error and leaving the harness running; a line over 32 MB is skipped too.
- An agent whose harness crashes or exits with an error before finishing is reported as failed, with the exit status and the text so far, not as a success with part of the answer.
- An ACP agent whose own request carries the same id as Typo's prompt no longer ends the run early with an empty answer.
- An ACP agent that asks for something Typo does not offer is told so, instead of waiting until the run times out.
- A process a harness leaves outside its process group no longer makes an agent ignore its time limit or cancel.
- `typo harnesses list` and `/agents` no longer wait for a background program the probed command left running.
- A Codex agent that reports an error, recovers and completes its turn is no longer marked failed.
- Hook settings in the wrong shape now warn instead of being dropped or changed silently.
- Problems in hook settings are now shown at start and after `/reload`, not only in `/hooks`.
- `/reload` names a `settings.json` it cannot read and says the previous settings are still in force.
- A skill or prompt saved by `save_capability` with `: ` in its description now loads.
- `save_capability` no longer puts a second frontmatter in front of one written with CRLF or a byte order mark, which dropped an agent's `mode: read_only`.
- `ctx.ui.setToolsExpanded()` without a boolean no longer stops every extension with "Extension host exited".
- An extension whose `session_start` or `session_shutdown` handler never returns no longer leaves Typo unusable or unable to quit: after 30 or 10 seconds the extension is named and Typo goes on.
- When the extension host ends, the message no longer sends an RPC or ACP client to `/reload`, which only the terminal has.
- A program an extension started with `pi.exec` no longer keeps running after Typo quits.

## 0.1.41

- `/provider` can remove just a provider's key. A server on this computer then works without one.
- FreePi: after a limit, Typo can offer another model and resend, and summarizing with a free model works again.
- Removing a key no longer drops the model in use when it can still be reached, for example with a key from your environment.
- A renamed provider has its new name in the welcome box and in error messages too.
- After a misspelled provider name or address, Enter takes the correction instead of asking you to type it out.
- Provider screens use one name per action: **Replace the key**, **Load its models**, **Add a model by its ID**, **Add a provider by address**.
- llama.cpp is listed once in `/login`, as a server on this computer.
- A model added by its ID gets a 128,000-token context unless you type another, the same on both screens.
- A key pasted with spaces in it, or into the ChatGPT sign-in, says what is wrong.
- `/settings` shows the whole permission mode name at 60 columns, and `/panel` Skills no longer cuts off the note about an untrusted project.
- The full-screen scrollbar no longer covers the last letter of a notice.
- A stopped agent no longer shows its last step as still running.
- A resumed session shows what `/undo` restored or removed, where it happened.

## 0.1.40

- A refused message to a finished agent no longer uses up an agent slot.
- An agent can no longer be given a handle such as `sa-2` that is another agent's id.
- Stopping all agents also stops a running workflow, which starts no more steps.
- The agents view no longer lets a child's tool name send control codes to the terminal.
- Of two workflow files with the same name, `<name>.json` is used, not whichever the folder listed first.
- A workflow step runs when the step it waits for was skipped and says `onError: continue`.
- Resuming a copied or edited run file saves to that file, whatever `runId` it holds.
- A literal `{{` in a workflow prompt no longer leaves the next placeholder unfilled or changes other braces.
- An apostrophe inside a word, as in `q=what's`, is kept and no longer swallows the arguments after it.
- `typo workflow` no longer sends control codes from workflow files or step output to the terminal.
- An unfinished title sequence in `!command` output no longer hides everything printed after it.
- A very long line of background output no longer starts with a broken character.
- A command that deletes Typo's output log no longer fails with "No such file" and lose its output.
- Background output no longer keeps pieces of escape sequences such as the `(B` that `tput sgr0` prints.
- A background command killed by a signal shows its exit code, such as 137, not -1.
- A background command in a deleted folder says the folder does not exist.
- The journal card, its saved files and its notice no longer print control codes from a session or a model.
- `typo journal` no longer leaves out a whole session because of one broken byte.
- Journal runs at the same time no longer leave `latest.json` unreadable.
- A journal summary that is cut off or empty is reported, not saved with raw text as its headline.
- Resuming a scheduled job that has used all its `--max-runs` says so instead of running it again.
- `typo cron logs 2024` finds the job named 2024.
- `typo cron show` no longer sends control codes from a job's prompt to the terminal.
- A scheduled run's log with a byte that is not UTF-8 is shown, not refused.
- A job the agent schedules with a relative folder uses the folder under the session's, not the process's.
- A message typed during a long FreePi run is no longer lost when the pause for input and compaction fall together.
- `/resume` no longer deletes a session another Typo is working in.
- A package that is a single file can be switched off in `typo config`, globally and for one project. Before, it showed as off and still loaded.
- Deeply nested YAML frontmatter in a skill, prompt or agent file is refused with a message. It used to crash Typo with a stack overflow.
- Control characters in an MCP server's messages, a package file's name, a prompt's file name or a theme setting are no longer written to the terminal by `typo mcp list`, `typo config` and startup.
- `/import` lists a history that begins with a large record, such as a pasted screenshot, instead of leaving it out.
- Opening an old session through a symbolic link upgrades the file it points to and keeps the link.
- One damaged undo checkpoint no longer takes `/undo` away from the whole session or stops new ones.
- A file name that is not UTF-8 is named in the message that says why there is no undo.
- Session ids that differ only in dots or past 48 characters no longer share undo checkpoints. Checkpoints saved earlier under such a custom id are not listed any more.
- In RPC, reopening the current session while a background agent runs no longer makes every later write fail.
- In RPC, a `compact` still waiting when input ends gets an answer.
- `typo mcp add` and `typo mcp remove` accept an `mcp.json` that starts with a byte order mark.
- `typo mcp serve` answers each request of a JSON-RPC batch instead of rejecting the whole array.
- An MCP result with line-wrapped, unpadded or URL-safe base64 is read. A blob that cannot be read is named in place, and the rest of the result is kept.
- An MCP server that stops reading its input no longer holds Typo past timeouts and cancel.
- A theme that cannot be used is named together with the colour that is wrong or missing, on `--export` too.
- `/import` saves the copy of a damaged old session beside the imported one, not under a hidden temporary name.
- A `keybindings.json` that cannot be read is named at start and by `/reload`, instead of being ignored silently.
- A `package.json` that is not valid JSON is named, instead of its package loading nothing in silence.
- One bad entry under `packages` in `settings.json` no longer stops `typo update --extensions`; `typo remove` can take it out.
- `typo list` and `typo update` say when `packages` is not a list.
- `typo install` refuses a file that cannot be an extension, after which Typo would not have started.
- With `showHardwareCursor` on, typing `!` switches to the shell box border at once.
- A file saved by the external editor with a byte that is not UTF-8 keeps your text instead of discarding it.
- The Delete key works in one-line fields such as Rename session.
- Text from extensions and provider errors can no longer slip title, clipboard or screen-clear sequences to the terminal.
- Withdrawing the Esc hint while a reply that quotes it is streaming no longer crashes.
- A commit from `/panel` no longer changes how git hooks read path patterns, so a `*.js` check in a pre-commit hook runs again.
- A subscript or matrix inside the limits of a displayed `\sum` or `\lim` is drawn, not shown as unprintable characters.
- A huge or very uneven LaTeX matrix is shown as source, and deeply nested lists and quotes stop indenting part way across the window.
- Code in replies and your own messages is shown as written: `$`, backslashes and URLs in indented, listed, quoted or fenced code are no longer rewritten as maths or links.
- URLs containing `$` or ending in a bracket are shown and linked whole.
- A very long line without spaces next to a URL no longer stalls the screen.
- An emoji split between two streamed pieces shows as the emoji, not as internal marker codes.
- A refused sign-in refresh says to run `/login`.
- A streamed reply that holds half a surrogate pair no longer gets quadratically slower as it grows.
- The Codex WebSocket follows `httpIdleTimeoutMs`, as SSE does, instead of giving up after 180 seconds of silence.
- A server that answers a chat request with a JSON error and a success status now has its message shown.
- A byte that is not UTF-8 in a streamed reply becomes `\ufffd` instead of failing the whole reply.
- Denying access in the browser ends a ChatGPT or Codex sign-in and says so.
- Typed sign-in text with a stray quote or bracket stays, with a message, instead of vanishing on Enter.
- A failed GitHub Copilot sign-in no longer prints the server's whole web page.
- `/login llama.cpp` accepts `localhost:8080`, and a wrong or unreachable address stays in the field instead of closing the sign-in.
- On a short terminal the key and address fields keep their error message and shorten the explanation instead.
- Zero-width characters are removed from a pasted key, and other non-ASCII characters, such as the … of a shortened copy, are refused.
- Adding `http://[::]:8000/v1` no longer creates a provider with an empty name.
- `--list-models` strips control characters from model and provider IDs.
- A `models.json` that is a named pipe or a device is refused instead of hanging the start.
- Saving a `models.json` or `settings.json` that is not UTF-8 first keeps a `.bak` copy of the original bytes.
- `contextWindow` and `maxTokens` written as `1e6` or `200000.0`, in `models.json` or a model list, are no longer silently ignored.
- A provider error page over 16,000 characters is cut to its first 4,000, and errors printed by `typo -p` can no longer send control sequences to the terminal.
- A key with dots or slashes pasted where an address goes is masked and refused, not saved and contacted as a host name.

## 0.1.39

- `/model` shows what each FreePi model costs, also at 60 columns, instead of `no price`.
- A `/mcp` sign-in that runs out of time says so, and a wrong pasted address keeps the box and the text so you can correct it.
- The guest trial's GitHub bonus is shown as plain lines that wrap, not a box that breaks at 60 columns.
- Sign-in boxes wrap a long status message instead of cutting it.
- A failed sign-in names the next step, including timeouts and a busy Radius port.
- The `/free` model picker's title fits at 60 columns, and a name that matches no model says to run `/free`.
- `/drive ls` lists one file per line instead of raw JSON, says when there are more, and `/drive status` no longer shows an internal id.
- When a FreePi command such as `/redeem`, `/invite` or `/usage` fails, it says what happened and what to do, not a raw HTTP or `curl` error.
- `/hive` and `/remote` errors are full sentences that name the command to run.
- Every FreePi limit message says what to do next.
- In `/bug`, Esc goes back one step with your text kept, and offline you can still export the report.
- `/whats-new` shows Typo's version and points to `/changelog`.
- Private FreePi models use TIMP-E2EE-v2 and `timp.attest.v2`. v1 is refused. A cut or altered sealed answer is an error, and the enclave is verified again for every request. The quote must come from a TD and Intel TD quoting enclave that are not in debug mode. RTMR0, RTMR1 and RTMR2 can be pinned too. Sealed streaming works with `timp up`. Every part of a streamed answer must name the same answer. A request whose connection breaks before any output is repeated up to twice with the same sealed bytes. A private answer may take up to 15 minutes to start, also with a shorter `httpIdleTimeoutMs`. Pins set with `FREEPI_TIMP_*` replace the cached model with the same ID.

## 0.1.38

- Ctrl+C on a first-start question (how to start, trust, theme, permissions) now leaves Typo and saves no answer; Esc still skips.
- `/trust` shows the whole saved decision, including which parent folder it comes from.
- In the provider lists, **+ Add a provider by address** is always the last row.
- Searching Your providers for a provider such as Groq keeps **+ Connect a provider**, and a key pasted into a provider list is met with what to do.
- Leaving a new key for a saved provider asks to discard the key, not to exit without saving the provider.
- Esc in Add a model by its ID and Add a coding agent goes back one step, with what you typed still there.
- Empty fields no longer mention Esc, and a key screen after a refused key no longer promises a choice.
- `/favourites` says Ctrl+P switches in the chat, and that in this list it takes the whole provider.
- `/settings` shows a setting's whole description on a small terminal.
- Typing on the Connect a provider tab of `/model` now searches the models.
- A message that reaches an agent as it is stopped now reads `not read: stopped first` in `/panel`, not `read`.
- A permission rule in `/panel` shows the whole rule and its reason in its detail, and Enter opens it.
- Pausing, resuming or removing a scheduled job or `/loop` prompt names it instead of an internal id.
- The system theme on a light terminal draws grey, thinking and signal text with a contrast of at least 4.5.
- The light theme's thinking text is darker, as are the yellows of the light export used when the terminal reports no colours.
- In full screen, clicking or dragging the scrollbar scrolls the transcript instead of selecting and copying text.
- Starting an agent mode shows `◆ Agent mode started` instead of the greeting request as your own message.
- The `/mode` list shows each mode's whole description, marks the current one, and is titled Agent mode.
- `/fast` says in one sentence when the provider does not offer the saved speed, and how to turn it off.
- `/compact` leaves the message box at once, and the working line says `Compacting context · Esc to stop`.
- `-p` text output explains a failed reply as the chat does, instead of printing raw `curl` or JSON errors.
- A failed `/export` names the file once, without an operating system error code.
- `/shells` says `1 line`, not `1 lines`.
- `/changelog` is added to the conversation, where it stays and can be scrolled, instead of being painted over.
- `/tools` outside FreePi says that it needs FreePi, instead of saying the mode was set.
- The `/import` history list shows each conversation's date and first message instead of its id.
- `/llama`, `/debug` and changing model with a key now answer in full screen.
- The two borders of the journal card are the same width and fit the terminal.
- `/import` refuses a folder or a file that is not a session before asking to replace yours.

## 0.1.37

- An agent that starts its own background agent is now told to wait for it, since it stops when that agent answers.
- Agents started by a continued agent are listed in `/panel` and counted, instead of reusing earlier ids.
- A message to a finished agent is listed under Messages in `/panel`.
- A workflow step with `readOnly` or `tools` of the wrong type is refused, instead of running without that limit.
- A workflow step waits for a free agent slot instead of failing when `maxSubagents` is reached.
- `/workflow run` refuses a mistyped input name and a value without `=`, instead of dropping it.
- Resuming a workflow runs a step again when a step it depends on runs again.
- A workflow step with `{{name}}` of an input that has no value fails, like `{{inputs.name}}`.
- `/workflow delete` removes the file that `list` and `show` use, and says when to add `--project`.
- A provider change that cannot be saved now says so and names the file, instead of blaming the session.
- The provider Name field refuses an API key.
- A refused address or name that looks like a key is cleared from the field.
- Removing a provider also takes its models out of your favourites in `/model`.
- A provider whose key is in `models.json` no longer reads "added, no key saved".
- `/d`, `/connect` and `/disconnect` answer where they do not apply, instead of being sent to the model.
- A mistyped command typed during a reply gets the same "Unknown command" answer as when idle.
- `/help` says that `/update` installs the latest version.
- The "Free Mode at startup" setting names the command that signs in.
- A question that opens just after you send a message no longer says your text will come back.
- Enter on an empty message box no longer adds a line to the chat.
- The first-start folder trust question says `Esc skip`.

## 0.1.36

- One name for one thing: the bottom line now says `run freely`, the name `/permissions` uses, and both provider lists call the last row "+ Add a provider by address".
- `/permissions` says that a choice lasts until you exit and that `/permissions save` keeps it.
- Removing a provider you just renamed names it correctly.
- In the agent list, "Finished" also counts stopped and failed agents, so the tabs add up.
- `/help` ends with Quick Start, the part a full screen shows first.
- Closing `/permissions` with Esc no longer leaves a blank screen; every command that opens a dialog now repaints.
- `--use-theme` also colours the first-start and folder trust questions.
- An agent's card is as wide as the other boxes, and marks a shortened answer with "…".
- The first-start questions say `Esc skip`, which is what Esc does there.

## 0.1.35

- Pasting a key while Typo still asks how to connect no longer shows it as a search with no matches. The key stays hidden, and Typo says where to paste it.

## 0.1.34

- The resume command shown when you quit now holds the full session id. The short one could open another session started within the same minute.
- The "agents finished" line counts the agents that background agents started, as `/panel` does.
- `/panel` offers "M message" on a finished agent only while its conversation can still continue.
- Stopping an agent, or quitting, also removes the temporary conversations of the agents it started.
- `/agents` says which external coding agents are installed and where to set them up.
- Provider screens: renaming a provider goes back to that provider, "Did you mean http://…?" says what to do, and the list is always called "Your providers".

## 0.1.33

- Claude through Claude Code: when it is signed in with an API key instead of a subscription, Typo now stops before anything is sent. A project's settings can no longer make it the start model. After `claude` ends in the middle of a reply, the last message is no longer given to it twice.
- Claude through Claude Code no longer repeats a command when the thinking level changes, or when `claude` ends, while that command runs. A new thinking level starts with your next message.
- `/workflow run` and `resume` show a working line that says Esc stops them. Workflow reports and `{{steps.id}}` hold each agent's answer, without Typo's agent header.
- Ctrl+C while an external editor (Ctrl+G) is open no longer ends Typo and loses the unsent message.
- An agent stopped by `max_turns` says so instead of "Request aborted".
- read, edit and write open a file exactly as named when it exists, including names with no-break spaces or a leading `@`. Before, `write` could change a different file.
- `/import` keeps the newest messages of a long history, says how many older ones were left out, and accepts histories over 8 MB.
- After a crash, a call that did not finish shows "no result" and says it may have run.
- A `harnesses.json` with an error is reported, and external agents stay off until it is fixed. A `permissionMode` key in `permissions.json` is reported, and a restricting value is obeyed.
- A failed `/undo` names the file that blocked it. A local package whose folder is gone is named at start and in `typo list`.
- RPC mode, `typo acp` and `typo mcp serve` end on the first signal even when the client has stopped reading. `typo mcp serve --tools` names tools that do not exist, and `typo --describe` lists exit code 3.

## 0.1.32

- Claude now works in Typo on your Claude subscription. Install Claude Code, run `claude auth login` and choose a Claude Code model in `/model` (or `--model claude-code/opus`). Typo's prompt, tools, permissions, agents and `/undo` work as with any other model. Typo starts `claude` only when it is installed and you have chosen a Claude Code model and sent a message; it never picks Claude Code by itself.

## 0.1.31

- New `typo extension new NAME` writes a working starter extension with a tool, a slash command and a tool-call check.
- New `typo extension list` and `typo extension check` show what each extension registers, or why it fails to load. `/extensions` shows the same for a running session.
- Extensions now receive `tool_execution_update` events, so they can follow a running command.
- A `project_trust` handler that returns nothing no longer logs an error.
- When an extension fails to load, Typo can now say on which line of the file.
- Adding a provider with an http address on the internet now warns that the key and messages can be read on the way. Amazon Bedrock refuses such an address. Local and private addresses work as before.
- An answer from a provider that never ends is cut off at 512 MB instead of filling the memory.
- Updates unpack with the system's own tar and ignore tar options from the environment.
- Text drawn by an extension can no longer write to the clipboard, change the window title or move the cursor. Colours, links and images still work.
- Extensions can import `parseSkillBlock`, `copyToClipboard`, `UserMessageComponent` and `SkillInvocationMessageComponent`, as in Pi. The Honcho memory extension needs them.
- An extension can now call `pi.appendEntry`, `pi.setSessionName` and `pi.setLabel` after its handler has returned, for example when a request it did not wait for answers.
- FreePi: compacting an idle conversation now uses the cache lifetime the FreePi server reports for each model and reply, and does nothing when the lifetime is unknown.
- Text that a program started by an extension prints can no longer pass for an instruction to Typo.
- Deny rules and approvals now also cover a tool call whose input an extension changed.
- Error messages from extensions no longer carry control codes to the terminal.
- An extension's question no longer takes an Enter you typed ahead as "Yes" while the agent works.
- Esc or Ctrl+C now stops an extension's command or shortcut that does not finish. Before, Typo could not be used or closed.
- Errors, warnings and late messages from extensions now show in the terminal, marked `Error:` or `Warning:`.
- `typo extension check` warns about event names that do not exist, tools without `execute` and commands that can never run. `typo extension list` points out extensions in folders Typo does not read, and packages that bundle their own copy of Typo's modules.
- After a `/reload` that fails, Typo says that the previous extensions are still running.
- A message from `before_agent_start` without `customType` now reaches the model.
- A `context` handler that returns something other than messages is reported, and the conversation is kept instead of emptied.
- A slow `tool_execution_update` handler no longer delays Esc for long or replaces a finished command's result.
- `pi.appendEntry` throws when the data cannot be saved. A `tool_result` change that cannot be sent back is ignored instead of making the call look failed.
- An extension that ends or destroys `process.stdout` no longer hangs Typo.
- In RPC mode, `abort` now ends an extension command stuck in a loop.
- A tool with a description that is not a string, or a schema that cannot be turned into JSON, is refused.
- Shell commands that check an exit code (`$?`) or use `[ … ]` in Typo's own folder are no longer refused as if they were looking for saved keys.
- Extensions are now documented in docs/EXTENSIONS.md, `typo guide extensions` and `typo guide extensions-reference`, with examples in examples/extensions/.

## 0.1.30

- The agent can no longer read the old oauth.json or oauth.json.migrated sign-in files.
- The agent can no longer run the typo commands that print a saved key or token.
- Allowing all file changes no longer lets the agent change Typo's own settings and permission files without asking.
- A project's settings can no longer loosen your hot reload limits.
- Text-direction characters can no longer reorder tool approval prompts or tool call lines.
- Auto mode now judges tool calls against what you typed, not against reports from agents or extension-added messages.
- Read-only OpenCode, Gemini and other ACP agents now ask before fetching a web page when your session asks for approval.
- The spending limit now also stops image and classifier calls made inside a codemode script.
- Your relative deny and ask path rules now also hold in an agent started in another folder.
- An agent that could not be started no longer stays listed as running or keeps a slot.
- `edit` and `write` now refuse a path that was swapped for a link to a credential file after it was approved.
- `read` now refuses files larger than 100 MiB instead of loading them whole into memory.
- `edit` now changes only the text you name: a fuzzy match no longer rewrites quotes, dashes, symbols or trailing spaces elsewhere on the touched lines.
- `grep` with large context or matches in huge files no longer grows memory without limit, and Esc stops it while it formats results.
- A provider base URL that contains a password or key no longer shows up in the process list, and braces or brackets in it are no longer expanded into several requests.
- MCP servers started by a subagent no longer receive Typo's internal bus token or provider key.
- Streaming a very large tool call, such as writing a big file, no longer stalls the reply.
- Sending a message to a subagent that cannot receive it now reports an error instead of claiming it was sent.
- A subagent that stops responding can no longer freeze the session when a message or cancel is sent to it.
- On Windows, a hook or status-line command that times out or is cancelled now stops the programs it started too.
- On Windows, a pwsh.exe, powershell.exe or bash.exe inside the project folder is no longer picked up as your shell.
- Replies with a very large number of formulas no longer slow down the screen while they stream.
- Pressing Up or Down after a draft was replaced no longer crashes Typo.
- An export is now written to disk before it replaces an earlier export file.
- Extensions that reuse Typo's built-in bash, read and search tools no longer pass terminal escape codes from commands or files to your screen.
- Your terminal is restored to normal even if Typo cannot write to it while closing.
- A stuck extension no longer stops Typo from reading Ctrl+C while the working indicator is animating.
- Server notices shown by /whats-new and /update can no longer send control codes to your terminal.
- `typo --describe` now lists every RPC command.
- `typo --help` now lists /shells.
- `typo --help` and `--describe` now name TYPO_OFFLINE.
- The usage lists in `--help` and `--describe` now include every subcommand.
- An empty TYPO_AUTO_UPDATE no longer overrides your autoUpdate setting.
- `/plan off` (or `cancel`, `stop`, or a bare `/plan` while planning) now leaves plan mode without sending anything to the model.
- The `list_peers` result now shows each agent's handle instead of 'peer'.
- A `!command` with a lot of output no longer freezes the screen or uses gigabytes of memory: the live view keeps the last 2,000 lines or 50 KB, and Esc stops it promptly.
- The truncation notice now gives the right line size when a very long last line ends with a newline.
- `typo mcp serve` no longer starts background commands whose output could not be read or stopped.
- Quitting Typo now removes the temporary folder that holds your agents' conversations, also after a reload.
- A chain that stops part way now counts all its steps and says how many did not run.
- The message shown when agents are off now names what can turn them off and how to turn them back on.
- The subagents guide now says which agents can start agents of their own.
- Attaching a device such as /dev/zero or a file over 64 MiB with @ is now refused instead of using up memory.
- Ctrl+C, SIGTERM and SIGHUP now end -p and --mode json while an attached pipe is still waiting for data.
- A permissions.json that cannot be read is now reported at start, and the footer says tools are blocked.
- A broken mcp.json is now reported at start in print, JSON and terminal modes.
- A settings.json that is a list is now reported, and Typo asks before changes until it is fixed.
- Errors about trust.json, non-UTF-8 config files and a session folder that is a file now name the file and say what is wrong.
- /undo now restores a file that was replaced by an empty folder tree, and names any path it cannot restore while still restoring the others.
- A file with a backslash in its name no longer turns /undo off for the whole project.
- A symlink that points at itself no longer disables checkpoints and /undo.
- After Typo is killed or crashes before a reply is saved, your next message in the terminal no longer carries out the old request.
- /undo now restores a removed private file with its original permissions.
- RPC mode no longer loses a prompt when the next one arrives before the first has started; the second is refused or queued.
- When an RPC client closes Typo's output, running commands are now stopped instead of being left behind.
- `typo mcp serve` and `typo acp` now answer a request with no method with an error instead of staying silent.
- `typo --describe` no longer says the RPC clone command needs an entryId.
- `typo acp` and `typo mcp serve` now exit when the client stops reading their output.
- Dialogs such as /theme, /model and /settings now close on Esc and redraw on resize when stderr is redirected to a file.
- Typo no longer warns about an unknown theme at start after you choose the automatic light and dark themes.
- A custom theme file that cannot be read is now named in a warning at start.
- The welcome card now fits the screen instead of breaking apart when you narrow the terminal while Typo is working.
- A models.json that cannot be used is now named in -p, JSON and RPC runs, with the field that is wrong.
- Before Typo rewrites a models.json that has comments, it keeps the old file as models.json.bak and tells you.
- Loading an extension no longer prints a Node warning asking you to edit your package.json.
- A failed /import now names the file you chose, not a temporary copy.
- Exporting to a folder that does not exist now names the output file in the error.
- An ordinary `sed` or script text that ends in `/` no longer makes Typo refuse a command as reading the credential store.
- A tip that is cut on a narrow screen no longer ends in a stray quote mark.

## 0.1.29

- **A session may run 100 agents at once** (it was 6) and start 1000 in all (it was 24). One `tasks` call takes 100 tasks (it was 8), and they all run at once instead of four at a time. `maxSubagents` and `maxSubagentsTotal` still change that.
- **All sessions and agents share one line per provider.** When the provider says there are too many requests, Typo spaces them out, runs fewer at once and slowly tries more again. Sessions take turns and yours goes before its agents. `maxRequests` in `settings.json` sets a limit yourself.
- **One provider can have several API keys.** In `/provider`, choose a provider, then **Add another key**; **See or remove extra keys** lists them masked. They share the work when each key has its own request limit. When one is refused, Typo says so and tries the next.
- A missing `--prompt-template` or `--theme` path, an unknown `--use-theme` name and an empty `--api-key` are now errors. A missing `--skill` path is warned about in print mode.
- "Allow all file changes until you exit" now also covers agents started after you choose it, and `/permissions forget` names both `edit` and `write`.
- A skill whose front matter cannot be read says so, and where, instead of "description is required".
- `/provider` takes an address typed into its search, as `/login` does.
- Text that many agents write at once is sent in larger pieces, so `--mode json` and RPC output of a large group is much smaller.
- An agent that gave its answer but was slow to close, as on a busy computer, is no longer reported as failed.
- Agents of one group are numbered in the order of their tasks. An agent whose request waits for a free slot says so, and the count shows how many wait. One stopped by the spending limit counts as stopped, not failed.
- In Ask me first mode, waiting for your own agent no longer asks for approval; stopping one still does.
- A `git commit` without a message, run by the model, ends at once instead of opening an editor nobody can type in (`GIT_EDITOR=true` for the model's commands).
- A `maxRequests` setting that cannot be used is an error instead of being ignored, and provider names in it may be written in any case.
- `typo -p` with a provider hidden for a mistake in `models.json` names the mistake. `typo acp` lists open sessions with their first message as title.
- In regular mode, the notice that agents or a background command finished no longer leaves the top border of the Agents box in the conversation.
- Pasting the name of a variable such as `GROQ_API_KEY` as a key is refused, with the reason.
- In Look only mode, a refused call tells you how to change the mode. After a session is opened again, `/panel` says where the answers of its earlier agents are.
- When a `-p` or `--mode json` run ends while background agents still work, it says which ones it stopped, and the session remembers it.
- A tool call whose arguments break off is no longer run. Some providers report such a reply as complete, and Typo then saved half a file or ran half a command and called it a success. The model is now told that nothing ran.
- In `-p` runs and in agents, a model that starts a background command can read its output, wait for it and stop it.
- Messages are sent sooner: Typo makes the checkpoint for `/undo` while the request is on its way, and finishes it before anything can change a file.
- `/hotkeys` lists `Esc`.
- In the regular (not full-screen) mode the `/compact` summary shows at once.
- A group of agents with a `cwd` that is not allowed is refused before you are asked to allow it.
- Agent rows show more of each name on wide terminals.
- The session list says `Order: forks nested`, `newest first` or `best match`, and `Ctrl+S change order`.
- `/usage` says when a price is not known instead of showing `$0.000`.
- A message from one agent is no longer lost while the main agent waits for another one's reply.
- When you stop a group of agents, the model keeps the reports of those that had finished.
- `wait_subagent` without a name returns only the results the model does not have yet, long ones shortened. It repeated every report of the session, each time.
- While Typo works in a session, a second Typo opened on it says so and starts nothing there. That also holds while a `!command` or a background agent is still running. It used to repeat the running command, and the first one could not save its work.
- Over RPC, `new_session` and `switch_session` stop the agents of the session you leave, as `/new` does.
- When an extension hung and Typo had to end it, the message now says that `/reload` starts the extensions again.
- `/update`, `typo update --self` and automatic updates work for an npm install (`npm i -g free-typo-code`). They used to say that this installation cannot be updated. If the download fails, the version you have stays. This also holds for npm 12, which skips install scripts unless told otherwise.
- While agents work in the background, the main agent gets their results as they finish, says what they found and goes on waiting for the rest. A message you type is answered then, not after the last agent. `wait_subagent` with `action: "wait_all"` waits for all of them.
- Agents look around and blink each in its own time, and the eyes of neighbouring rows no longer run into each other. Numbers such as 1.1 are shown in full.
- A call that names `agent` beside a list of tasks is no longer refused: it is used for the tasks that name none. The same single task sent as `tasks`, `chain` and `workflow` at once runs as one task.
- A reply that breaks off in the middle of an event is asked for again instead of ending the run.
- `-p` runs name an MCP server that does not answer in time.
- Agents started at the same moment no longer get the same name, nor work in the same saved session.
- **TIMP starts by itself.** Choose the TIMP provider and Typo starts `timp up` with a free port and a new random token, and stops it when the last Typo that uses it ends. If `timp`, the wallet, money or a provider is missing, Typo says which.
- **The footer shows real TIMP costs:** the last answer, the session total and the wallet balance. An answer that broke off or was cancelled counts as `+ 1 unknown`.
- **TIMP requests are not paid twice.** A repeated request keeps its `Idempotency-Key`, and Typo does not repeat a request that the proxy marks as possibly paid. An answer that breaks off is repeated with its key; if it never completes, Typo says that it may already be paid.
- **Fixed: the agent's tools cannot read the TIMP wallet files** or run `typo timp withdraw`. That command now asks you to type `withdraw` in the terminal before it sends money.

## 0.1.28

- **A command that asks for a password or an answer straight from the terminal no longer hangs Typo.** It is stopped, with a sentence saying why; Esc and the timeout also end any other paused command.
- **`Ctrl+C` in an approval stops the whole reply.** Esc still denies only that one call, and so does either key in an agent's approval.
- In the regular (not full-screen) mode a message is no longer printed twice from the second turn on.
- What an extension command says with `ctx.ui.notify` now shows in full screen.
- **`/loop` and `cron_create` times are local time,** as in `typo cron`: `0 9 * * *` is 9:00 where you are, not 9:00 UTC.
- A `/clone` or `/fork` also has the results of agents the conversation had not read yet.
- A wrong `api` or an unset key variable in `models.json` is now named at start, in `--list-models` or in `/provider`.
- `/hooks` says when a folder's own hooks are not loaded because it is not trusted.
- After `/undo back` the model is told that the undo was taken back.
- Closing Typo, or leaving a conversation with `/new` or `/resume`, keeps the answer, or the failure, of a background agent whose result the conversation had not read yet.
- While planning, writing through a link named like a plan asks first.
- An agent file's `tools:` list now also limits which tools the model is told about.
- Adding a second server on the same host no longer takes over the first one's name. In provider setup, Esc after a declined address goes back to that address, and Esc in the options goes back to the list they were opened from.
- `runs without asking` stays in the footer at 40 columns, and the warning after `/quit` goes away when the reply ends.
- "Connect a provider to send your message" goes away once a provider is connected.
- `/model` with no match says how to add a model by its ID, and where the prices are shortened the title still says they are in/out.
- A provider added before its models load reads "Added acme. To load its models, type /provider and choose acme."
- `/help` says how to see the rest of it, and tells `/agent`, `/agents`, `/tasks` and `/panel` apart.
- `/resume` search counts only text that is really there (a session's own name may skip letters), and a `/plan` session is listed by what you typed.
- The trust question leaves out skills when `--no-skills` switches them off.
- After a resume the model is told which background commands closing Typo stopped.
- The "How should Typo work?" question says what Esc does in one place.
- A cost under $0.001 shows as `<$0.001`; `/cost` and `/usage` start with the cost, also when it is nothing.
- "Allow all file changes until you exit" covers both writing and editing files.
- Agent counts keep finished, stopped and failed apart, in the panel and in the closing message.
- Session Info no longer adds up a message total, and says when the assistant count includes tool steps.
- The key form for a known provider says "Typo checks the key before saving it. If nothing answers, it is saved unchecked."
- A provider added without a key reads "added, no key saved".
- **Each permission mode has one name,** also in editors: Run freely, Ask when risky, Ask me first and Look only, with the typed value beside it where you type or edit it. The footer says `runs without asking` at every width, or the mode's name.
- **Key hints use the same words everywhere:** Enter says choose, open, next, save or the action; Esc says back, cancel, close or deny; the order is arrows, Enter, other keys, Esc. Panel key letters are capitals.
- **The current item is marked with a check mark** in the Permissions list of `/panel` too.
- **Provider setup names the provider in every title,** and `Provider options` has one name and one key, `Tab options`.
- **`/undo` says what a checkpoint is,** approvals say `Bash`, `/help` says Exit, and `still running` replaces `still runs`.
- **Shorter lines** for the sound setting, the trust question and both key forms.
- `/resume` search no longer lists sessions that do not contain the typed text.
- A narrow footer keeps "runs without asking" and says "no model" when none is connected.
- The `/quit` warning and the compaction notice stay above the prompt until your next message, at any window size.
- `/hotkeys` no longer splits a key name across lines.
- Reasoning keeps its bar when the window gets narrower during a reply or an approval.
- Per-model thinking opens on the level in effect and marks it.
- A failed agent says why in plain words, not raw JSON.
- A cut approval preview counts the rest in rows.
- Esc in provider setup goes back one screen.
- `/tree` hides cost records and markdown marks in previews.
- `/export` prints the full path on its own line, and wrapped reply timings keep the margin.
- **The size `/compact` reports afterwards matches what the next request sends,** so shortened tool output no longer makes it look larger.
- **`typo acp` tells the editor about a changed mode, model or thinking level** with `current_mode_update` and `config_option_update`, after the response.
- **Compaction and branch summaries show in the conversation,** as one line that `Ctrl+O` expands.
- **An agent file that lists `grep`, `find` or `ls` under `tools:` now gets them,** unless you excluded them or chose the tools yourself.
- **`/tutorial` says what each command does** and names the guide files that exist, so it no longer guesses or searches for them.
- **An HTTP MCP server that never answers no longer holds up `/quit`, exit or `Esc`.** Typo ends the waiting request at once.
- **Approving a write no longer replaces what you changed while the question was open.** Nothing is written and the model is told to read the file again.
- **An agent cannot leave a project's permission settings behind by working in another folder,** also when `.pi/settings.json` sets the mode. A `scheduled_job` made in a session cannot either, and `cwd: "sub/.."` keeps the project's rules.
- **A stopped or cut-off request is still marked as such after `!cmd`, `/undo` or other entries.**
- **After a resume, the model is told which agents stopped when Typo closed,** with your next message, and the answers of those that had finished. A reply that closing ended is no longer called stopped by you.
- **While planning, Typo asks before writing a file like `EXPLANATION.md`.** Only a `.md` or `.txt` file with the word "plan" in its name counts as the plan itself.
- **Agents that may not work in the folder asked for are refused before you are asked to allow them.**
- **Images sent over ACP (`session/prompt`) reach the model,** also as embedded resources, and `session/load` shows them again. Before, every prompt with an image failed.
- **Two MCP servers whose names differ only by `-` and `_` can no longer take each other's place.** `typo acp` refuses the second, and `typo mcp add` refuses the name.
- **`typo acp` tells the editor about an inline MCP server it refused or could not connect,** and a slow one no longer holds up `session/new`.
- **A time limit for a classifier (`--timeout-ms`, `timeout_ms`) applies to hosted classifiers too,** and `retry.provider.timeoutMs` applies to every chat API.
- **Code Mode without Node.js says to install it or use `--exposure direct`,** and `typo mcp list` says so beside a codemode server.
- **`typo mcp add <name> http://...` saves the address as the server's URL,** without `--url`.
- **`typo_todo` with a `session_id` writes the list that conversation reads:** its agent now has the `todo` tool, and a saved conversation is opened as needed.
- **A damaged image given as `@file` is reported as unreadable,** also on stderr. A binary file that is not a supported image is refused instead of being pasted as text.
- **A local Ollama model with a small context says so** instead of answering without its instructions. Typo asks a server on your computer or network what it loaded, shows that size in the footer and uses it for compaction. A size you set in `models.json` wins.
- **`/export` and `/import` take one file name;** quote a name with spaces. An export no longer replaces a file that is not an export of the session, and `/journal html` keeps other files too.
- **`/quit`, `/exit` and `Ctrl+D` ask before they stop working agents,** as they do for background commands. During a reply everything keeps working until you enter `/quit` again. Closing the terminal or pressing `Ctrl+C` twice still exits at once.
- **A model that cannot use tools is named,** with `/model` as the way out, instead of the server's 404.
- **`/model` keeps the price column while you search,** and models listed by OpenRouter have prices.
- **Plainer messages:** `/undo` in a new untrusted session, `/usage` before the first reply, a removed provider when none is left, a failed agent's reason, the agent limit's settings file, and **Free Mode at startup** without a FreePi account.
- **`/undo` names each Git submodule as not covered,** in its list and questions, and no longer says "no changes" where only a submodule may have changed.
- **Closing Typo while a write waits for approval no longer ends planning.** The resumed conversation shows calls that never finished as not run, and your next message tells the model.
- **After `/tree` goes back to before you allowed a build, Typo asks again.**
- **Automatic compaction shows `Compacting context` and says how it ended,** also when you press `Esc`.
- **What earlier restores replaced stays reachable:** `/undo list` shows it, and `/undo back 2` goes back further.
- **A renamed or deleted session folder is no longer recreated.** `read`, `write`, `edit`, `ls`, `find`, `grep` and the media tools refuse, as `bash` does, and Typo says the folder is gone.
- **`/trust` turns undo on at once** for later messages. What the folder would load still waits for a restart. The trust question says that undo needs trust.
- **Agents run in the session's current permission mode,** also after `/permissions`, instead of the stricter of it and the saved one. Project files and permission rules can still tighten it.
- **`/undo list` names the request whose changes each checkpoint takes back,** also after requests that changed no files.
- **A reply cut off by a lost connection stays.** When every retry fails, the part you saw is still there after resuming, and your next message tells the model what it had said.
- **A request you stopped stays stopped.** Your next message tells the model that you stopped it.
- **"Could not reach ..." says how to send again:** press ↑.
- **"Summarize branch?" says what picking a point in `/tree` does,** and `/resume` and `/fork` say when they switch the model or working folder.
- **A damaged session file says how many lines could not be read.** Upgrading an old damaged session keeps a copy of it.
- **Approving a write over an existing file shows what is removed,** like an edit.
- **In a very short window, one step up from "Deny" is "Allow once".**
- **A full disk or a file size limit no longer ends the run when a large request cannot be saved to its temporary file.** The request is sent without the file, so the model sees the failed write and the run goes on.
- **A terminal command such as `/undo` or `/new` sent over RPC, ACP or `typo mcp serve` is refused** with an error, naming the RPC command for the job where there is one, instead of going to the model as a message.
- **RPC says why an accepted prompt failed** (for example the session could not be saved, or the extension host exited) with an assistant message before `agent_settled`.
- **ACP permission requests name the real tool call, and `session/load` replays the whole conversation with its tool calls,** also for a session that is already open.
- **`typo mcp serve` takes `session_id` or `sessionId` and refuses an id that is unknown or not a valid session id,** instead of starting a new conversation or writing outside the sessions folder.
- **A failing `tool_result` extension hook is sent to RPC clients** as `extension_error`.
- **Clearer errors:** `switch_session` names the file, a wrong `images` value on a prompt is refused, and a stopped MCP server is named with its last stderr line.
- **Enter on an empty message box no longer sends a blank message while Typo works,** and each one no longer costs a reply.
- **The transcript no longer disappears in fullscreen mode** after `Shift+Tab` or another shortcut, followed by a dialog such as `/undo`.
- **A group of agents started with `background: true` runs in the background,** one agent per task. `chain` and `workflow` run in the foreground and say so.
- **A resumed session says which agents stopped because Typo closed,** and lists them in `/panel agents`.
- **`Shift+Tab` during a reply changes the thinking level** from the next model call.
- **`/undo` and the resume hint show the `/plan` or skill command you typed.**
- **A notice during a reply no longer makes a line of it appear twice.**
- **A command too complex to check is no longer refused as credential access** just because it contains `...`.
- **Background commands stop when Typo exits,** also after `-p`, `--mode json`, `typo cron` runs and `typo mcp serve`, and on a signal. Typo names the stopped commands on stderr.
- **`typo mcp serve`, `typo acp` and `--mode rpc` stop the running command on Ctrl+C or a signal.**
- **A signal to `-p` or `--mode json` while input is still being piped in stops the MCP servers too.**
- **A named pipe or device given as a session or left in the workflows folder is refused** instead of hanging Typo.
- **A session file that starts with a byte order mark opens.** A session whose history loops is named, with what to do.
- **A cron job can no longer be named `all`** (so `typo cron rm all` cannot be mistaken for one job) or hold control characters. `typo cron next` shows at most 1000 runs.
- **A command whose output is piped into something that stops reading,** such as `typo cron list | head -1`, exits quietly.
- **A misspelt name in `--tools` or `--exclude-tools` gets a warning.**
- **With piped input, `--session` naming another folder's session fails and says to use `--fork`.** It no longer reads your input as the answer to its question.
- **Clearer errors:** file errors on sessions name the path, a deleted current folder is said to be gone, `--model=x` says to write `--model x`, and a key of only spaces is not `ready`. A failed save of a secret leaves no temporary file.
- **Run many more subagents.** `maxSubagents` and `maxSubagentsTotal` in `settings.json` raise the limits of 6 at once and 24 in all. When the provider says to slow down, agents and the session that started them wait their turn, up to 8 tries, instead of failing together.
- **`/model` with words no model holds opens the model list** with your words in the search. It used to switch to a look-alike model, which could be a paid one. `/provider` no longer runs a look-alike choice either.
- **A file name with control characters is no longer offered by `@` or Tab,** and nothing in the message box can send commands to your terminal.
- **`/resume`, `/new`, `/tree` and other commands that take no words say so** when you add some, instead of sending the line to the model.
- **Sending a very long message is several times faster.**
- **A provider name with no letters or numbers, such as `../..`, is refused.**
- **In a very small window the approval box shows the command before anything else,** and only Deny works when there is no room for it.
- **Narrowing the window in `--tui-mode regular` no longer leaves copies of the message box** when the box is away from the top of the screen.
- **Failed saves say which file and what to do,** and so does a session that another Typo changed.
- **A `settings.json` that cannot be read no longer turns `read-only` or `ask` into `unrestricted`.** The same goes for a `permissionMode` that is not text. Typo asks before every change until the file is fixed, and says which file. `--permission-mode` still decides for a run.
- **`/undo` puts files back byte for byte where Git converts them,** such as CRLF line endings. A file you may not read, or a folder that became a link, is left alone and named instead of stopping undo.
- **The question before a write or edit shows where a link leads:** `notes.txt → /real/path`.
- **`write` to a named pipe that nobody reads fails at once** instead of freezing Typo.
- **`edit` refuses files larger than 100 MiB** instead of reading them into memory.
- **`edit` changes the text you named, or nothing.** Exact matches in the file decide, overlapping ones included, and a letter with a combining mark no longer counts as the letter alone.
- **Read-only mode can search:** unless you chose the tools yourself, it adds `grep`, `find` and `ls`.
- **An ask-mode run that nobody can answer says on stderr what it refused** and how to allow it.
- **`/undo` and other built-in commands in `-p` and `--mode json` stop with exit code 1** instead of going to the model.
- **A subcommand written after a flag** (`typo --offline cron list`) is no longer sent to the model; Typo asks you to put it first.
- **`cron add` and `trigger add` leave a file of an unknown shape alone.**
- **An extension that does not load within 30 seconds, or ends the host, is named.** Its Node process no longer stays behind when Typo is killed.
- **Clearer errors** for missing Node.js, a broken theme file, `--export` of a folder and the spending limit.
- **`--mode json` exits with 1 when the run ends in an error,** after writing every event, and says why on stderr. It used to exit with 0. A run that recovers after a retry still exits with 0.
- **A model that spends its whole output limit on thinking is asked again with less thinking.** If it still gives no answer, Typo says so, and `-p` and `--mode json` exit with 1.
- **Typo notices a forgotten `$` in an API key.** `typo auth check` (`warning` with `--json`) and a refused key ask `Did you mean $NAME?`.
- **`--list-models <text>` lists the models that contain the text,** an exact provider or model name first. Looser matches show only when nothing contains it.
- **`typo guide models`** explains how to add your own provider and test its key.
- **After `/logout` of the provider you are using, Typo says what to do next,** and your next message opens the provider list instead of failing.
- **`/undo` works in a folder that is not a Git project.** Typo keeps private copies under its agent directory and adds nothing to your folder.
- **After `/undo` the model is told which files changed,** so it reads them again.
- **Web search with your own model:** once you sign in to Freepi with `/login`, models from any provider get `web_search` and `docs_lookup`. Only the query is sent to Freepi.
- **A new install asks once how Typo should work:** `Ask me first` or `Run freely`. Existing installs keep their mode and are not asked.
- **Starting Claude Code, Codex, OpenCode, Gemini or another ACP agent says in the question that it can edit files without asking you,** when your session asks before changes or has rules or hooks.
- **You can set a spending limit per session,** in `/settings`, with `sessionSpendLimit` or `--spend-limit 5`. Typo pauses and asks when it is reached; `-p` and JSON runs stop with exit code 3. There is no limit unless you set one.

## 0.1.27

- **`/panel` Cost shows one line for agents** instead of three.
- **`/plan` asks before the first write or edit unless you said to build,** in every permission mode. Until now only the model's instructions held it back.
- **`/model` says `default` at every width that has room for it,** before the model's name.
- **`/panel` keeps `1-7 section` at 80 columns,** and the trust question shows the end of a long path.
- **Changing a new provider's API format keeps the key you typed,** and the list opens on the format in use.
- **A misspelt provider name puts the provider first,** above `Not in the list?`.
- **A long question from an extension scrolls with PgUp and PgDn,** and says how much is out of sight.
- **Every denied call says `· denied` on its header,** a denied write included, live and after `/resume`.
- **A write is asked about as `Create a.txt? (12 lines)` or `Replace a.txt? (12 → 40 lines)`.**
- **The footer says `tools run without asking` where it fits.**
- **Where `/undo` cannot work, such as your home folder,** the first file change you are asked about there says why.
- **An agent has one name everywhere:** the one given, as it was written, otherwise `Agent N`. A stopped agent's row ends `no answer`.
- **A background shell is called `background command 1`** in the text you read; `/shells stop 1` works.
- **`/resume` says `Names: all` and `Ctrl+N only named`.**
- **`/sign` finds `/logout` and `/ask` finds `/permissions`.**
- **`/panel` says `Git changes  6 files not committed`,** since some may be older than the session.
- **`Esc` twice in an empty chat does nothing,** and the first trust question ends `Enter choose`.
- **Typo says after the first change that `/undo` cannot take it back** in a folder that is not trusted or where undo is not available. In fullscreen that notice, and others from the end of a turn, only appeared with your next command.
- **One write no longer looks like two.** When a result comes after another call, its header reads `● Write a.txt · result` and has no second preview.
- **Fixed: a price in a table no longer shows a stray `|`,** as in `$2|`.
- **After you deny a call, the model may make it again when you ask for it.** It used to read the denial as a lasting ban.
- **A server that needs no key says so in the connect list, and one you signed out of while using it says `no key saved`.**
- **A provider cannot be renamed to the name of another of your providers.**
- **A default that cannot be used is named as such** instead of promising that the next start still uses it.

- **`Checking with …` moves and counts the seconds,** and `Esc stop` returns to the key you typed.
- **The first session with a provider shows the thinking level a restart shows,** instead of `off` or `low` until you restart.

- **Fixed: connecting a provider no longer changes which model Typo starts with.** Adding a second provider, the first key for a saved one, or signing in keeps your default and says `Next start still uses <model> on <provider>; Ctrl+S in /model makes this one the default.` The first model you connect sets it.
- **`Esc` on `Remove <name>?` returns to that provider's menu,** and the provider list says `Removed <name>.` afterwards.
- **Replacing a key says what happens when the server does not answer:** you choose what to do (`Save the key anyway`), or, for providers with their own key screen, it is saved unchecked.
- **`Connect a provider` names what `Esc` does:** `Esc back` from `/model` and `/provider`, which it now returns to, and `Esc close` when opened from the message box.
- **`Ctrl+C` on `Leave without saving?` leaves,** without saving, instead of returning to the key.
- **Quotes and spaces around a model ID are dropped** when you type or paste one.
- **FreePi setup without a network says `Could not reach FreePi`** and to check the connection, instead of showing `curl` text.
- **Provider search forgives typing mistakes.** `deep-seek`, `mistrel`, `antropik` and `gemeni` find their provider: hyphens, dots and spaces are ignored, and one wrong letter is accepted in names of five letters or more, after real matches. With no match it says `No provider matches "…". Check the spelling, or add it by address.`
- **Fixed: a cleared goal stays cleared** after quitting or going back in the conversation, and a new `/goal` is not followed by the old one's cancellation.
- **Fixed: a Code Mode script cannot save a tool when the agent mode has no `write`,** and empty script output now counts toward the output limit.
- **A background command of several lines says how many more run** (`… +1 line`), and hidden direction marks are removed from it.
- **Fixed: typing `auto` in `/theme` finds the automatic row.**
- **Fixed: Enter no longer runs a look-alike command** because its row was picked with the arrows for something typed earlier.
- **Fixed: a resize after `/help` in a terminal without styling no longer crashes** the fullscreen view.
- **Fixed: a message ending in `/model`, `/provider` or `/login` is no longer cut** while a provider is being connected.
- **Fixed: `/import` keeps the imported conversation's stricter permission mode,** and a mode that cannot be saved no longer quits Typo.
- **Fixed: the edit tool that extensions import refuses repeated text** that ends in a space, instead of changing the first copy.
- **Fixed: a command-line prompt that starts with `!` is sent to the model, not run as a shell command,** and a reload's continuation text never runs as a `!` or `/` command.
- **Fixed: a long reason can no longer push `Binary:` or *Deny* off a reload approval.** The reason is one clipped line, a title that does not fit is cut, and the question then starts on *Deny*.
- **Fixed: colours are right in terminals without 24-bit colour.** With `COLORTERM` unset, Typo uses the 256-colour palette, with the same text contrast.
- **`/resume` keeps each session's age at 60 columns.**
- **The footer says `planning` while a `/plan` waits for you,** beside the permission mode. It goes when you say to build, or once a file is changed.
- **`/undo` says how many files each checkpoint would change.**
- **The thinking level you pick stays.** `off`, or any level chosen with `/thinking` or `Shift+Tab`, is remembered for that model instead of coming back as `medium` after a restart. `Ctrl+S` in `/thinking` still sets the default for other models.
- **Fixed: a leftover `Enter` no longer answers a yes/no question** such as removing a key or leaving without saving. In its first half second the question says to press `Enter` again, as approvals do.
- **Tests follow the `✓` in `/model` and the wrapped notices.**
- **The first theme screen says `c color-blind: on` or `off` at 60 columns too.**
- **The provider list and other menus fill the same box as `/model` and `/settings`,** so the keys stay in one place.
- **The footer shows the thinking level at 80 columns as at 60;** token counts make room for it.
- **`/undo` shows as much of each message as the window has room for.**
- **`/resume` shows the sort order at 60 columns,** and a second line of keys never holds just one.
- **`/panel` at 60 columns names every tab,** and says `Nothing is running` once.
- **`/model` marks the model in use with `✓`,** keeps a short price (`$0.05/$0.40`) and `←→ provider` at 60 and 70 columns, lists matches in the model ID before matches in the name, and says `no price` where none is known.
- **Every search line starts with `›`,** like the other text fields.
- **Menus and screens spell it `color` everywhere.**
- **The slash menu starts descriptions next to the names shown** instead of far to the right.
- **Notices and the `/resume` tip fit the window after a resize:** every wrapped row keeps the margin, and the tip is cut to one line.
- **Resizing while a question is open keeps the conversation, the message box and the footer** below it.
- **Fixed: the edit tool that extensions import no longer changes text inside a longer word** when the text to replace ends in a space, and edits a file whose last line is only whitespace.
- **`/undo` names everything it is missing at once,** for example a Git project and your trust in the folder.
- **An expanded tool result keeps its indent when it wraps,** and the note a background command leaves the model is no longer worded for you to repeat.
- **Fixed: after a resize or `/resume`, calls are listed in the order they ran,** each with its own result.
- **Fixed: a failure that recovery could not get past stays on screen after a resize.**
- **Fixed: an `/undo` that changes nothing keeps your previous `/undo back`.**
- **`/mcp remove` asks first** also for a server of a project you have not trusted.
- **`/quit` typed during a reply asks before it stops background commands.**
- **Fixed: nothing is cut from an approval.** Long tool arguments and written lines wrap, and a long reason scrolls with `PgDn` and starts on *Deny*.
- **An edit waiting for approval shows its `- ` and `+ ` rows in the diff colours.**
- **`/panel` no longer cuts the permission mode at 100 columns:** it reads `Run without asking`.
- **The two hint rows in `/resume` and `/tree` are the same grey.**
- **`/resume` marks the open session with `✓`.**
- **Deleting the open session says what to do:** type `/new`, then delete it.
- **`/panel` footers end `Esc close`.**
- **A finished agent is named as it was while it ran:** the same number and name, `done`, a `0:29` clock and `/panel`.
- **The two Anthropic setup screens use one name:** `Connect Anthropic`, then `API key · Anthropic`.
- **The first-start theme screen shows `c color-blind` at 60 columns too.**
- **With no model chosen, an unsent message shows once,** in the box, and Typo says `Ctrl+L` chooses a model.
- **A server you add by address that does not answer now offers `Add a key`,** also when it runs on this computer.
- **`/model` reads the same at every width.** The footer says `Enter use   Ctrl+S default` (and `Enter connect` on the connect tab), the title says prices are per million tokens, and at 60 columns ids drop the `anthropic/` prefix so the price still shows.
- **A failed request reads the same when you come back to it.** `/resume` and `/tree` say what happened in plain words instead of the raw `curl` text, and a request that was tried again shows its failure once.
- **`!command` and `!!command` run before you connect a provider.** They used to open the provider list instead.
- **`/tutorial` with nothing connected says the tour needs a model** and how to connect one, instead of switching silently. The first-run tip about the tour appears once a model is connected.
- **Changing the theme no longer wipes what was printed**, such as the `/help` list, from the fullscreen chat.
- **`/mcp` shows why a server failed and can remove it.** The server's screen has the whole error and a Remove row, Exposure says what each choice means and marks the current one, Esc goes back one screen, and `/mcp add` with the name left out asks for it.
- **A message that starts with something like a mistyped command can be sent.** It is held once with the suggestion; a second Enter sends it.
- **Small things for a first visit:** `/skills` appears in the `/` list and the empty Skills tab says where to write one; `/exti` and `/colour` get a suggestion; the theme search says when nothing matches; at 60 columns the retry line keeps `Esc to stop`; stopping a retry says `Stopped trying.`; the footer shows no context figure until there is a model.
- **`!command` output appears below what was already on screen.** After `/help` or a notice it was drawn above them, out of sight.
- **MCP changes say what happened.** Changing exposure or turning a server on or off is confirmed; adding a server that cannot start says why at once; a mistyped web address adds nothing; removing an unknown name is answered without asking.
- **A tour that cannot reach its model says so,** and how to try again or leave it.
- **An MCP server that is switched off reads as that.** Raw `curl` text no longer lands on the screen, the server says `Nothing answered at <host>`, and Sign in is offered only when it could help.
- **Wording:** `←→ change value` in settings; the empty Skills tab shows the `description:` lines a skill needs; a message kept while a server is saved without a model no longer says Enter will send it.
- **Entering or leaving the tour says where your chat went** (`/resume`).
- **Adding a provider is easier.**
  - The search knows other names: `gemini`, `grok`, `claude`, `chatgpt`, `kimi`. `/login deep-seek` opens DeepSeek too.
  - The key screen says where to make a key, and notices when you paste another provider's key.
  - Typo tries an unfamiliar address before it asks for a key. A web page or a typing mistake shows up at once and never receives your key.
  - You can name a server while you add it, and change its name, address or format later in `/provider`. Correcting an address keeps the format, and Typo asks before your saved key or custom headers would go to another server or lose `https`.
  - "Connected" now means the provider answered. Until then the list says `key saved, not checked`.
  - Choosing **Anthropic / Claude** offers an API key, to chat with Claude, or your Claude subscription (it runs Claude Code, not Typo's own chat).
- **Fixed: more local and company servers answer.** Some rejected every message because Typo sent plain text as a list of parts; servers you add now get text as a string (`compat.requiresStringContent`). A reply that stops half way now says so in plain words.
- **Fixed: Esc after an address comes back to that address,** and a server gets the same name whether or not you type `http://`.
- **Fixed: a failed message stays one line** when the screen is redrawn or a session is resumed, and still names the provider it was sent to.
- **Fixed: signing in from a small window** keeps the instructions and the waiting line; a long link is shortened and `Tab` still copies all of it.
- **Fixed: a save message says why a key is not checked** (the server could not be reached, or you are offline), and a server saved with no models says so and which model you are still on.
- **Fixed: a server you add cannot take the name of a provider Typo already knows.**
- **Fixed: the name you gave a server is the name you see** in errors and titles, and switching models says which provider the model is on.
- **Fixed: a mistyped `htp//` or `antropic` gets "Did you mean …?"** instead of becoming a new provider.
- **Fixed: the arrow keys, `Home` and `End` move the cursor** in address, name and key fields.
- **Fixed: changing a server's address asks before it saves one where nothing answers,** and pasting a new address no longer adds it to the end of the old one.
- **Fixed: `Esc` after a server does not answer goes back to the key you typed,** and leaving it asks before the key or name is dropped.
- **Fixed: the first question's footer says `Esc skip`,** and it names the setting that changes the answer.
- **Clearer with more than one server:** a `/model` switch says which model the next start uses, a narrow footer keeps the name of a server you added, the provider's menu shows its address, and a changed address says it is saved.
- **Fixed: changing a provider and picking a model no longer changes what Typo starts with,** and a server that needs a key never says you can leave it blank.
- **Fixed: after you remove the provider Typo starts with, it does not pick another by itself.** It asks you to choose a model.
- **Nothing connected yet? Press Enter anyway.** Typo opens the provider list and keeps your message in the box. `!` commands run without a provider.
- **Fixed: a tool's result stays under its own call.** With several calls at once, an edit's diff could appear under the command that ran beside it.
- **You can read a whole change before you allow it.** `PgUp` and `PgDn` scroll a long command or edit inside the question, and the line below says how much is left.
- **Reopening a conversation keeps its permission mode** when that mode asks more than your default, and Typo says so.
- **`/undo` is clearer.** Each checkpoint shows the message it was saved before, and the question names the files. In a folder that is not a Git project, Typo says after its first change that `/undo` cannot take it back.
- **Adding a server that does not answer** no longer moves your chat to it.
- **`runs without asking` shows at 80 columns too,** and the light theme's faint text is easier to read.
- **Esc goes back one screen** in provider setup, and what you typed there is still there.
- **Fixed: resizing the terminal while Typo asks for approval no longer blanks the conversation.** The latest messages are wrapped again for the new size and stay below the question.
- **Approval questions show the whole change.** Indentation is kept, a long command can be read with `PageUp` and `PageDown`, and making the window bigger shows more of it. A command that will run in the background says so. `PageDown` or a shortcut no longer counts as typing.
- **`/undo` names the files it will change** and warns that your own edits to them go too. `/undo back` brings back what the last undo replaced.
- **A command typed while Typo answers says it is queued** instead of vanishing until the reply ends.
- **`Ctrl+C` while Typo answers says what it does:** `Esc` stops the reply and a second `Ctrl+C` exits. After `Esc`, Typo says when a background command is still running.
- **Narrow windows keep `runs without asking` in the footer** and drop token counts instead.
- **A goal that ends with no task list says nothing was checked**, instead of `Goal complete`.
- **`/plan` stays as you typed it** in the conversation and in session lists, also after a resize or `/resume`.
- **Leaving Typo says what happens to background commands:** `/quit` asks first, the `Ctrl+C` hint counts them, and the goodbye names the ones it stopped.
- **The footer names background commands and `/shells` first,** without an age that stopped counting while Typo waited.
- **`/undo` can restore one file alone,** so your own edit to another file survives.
- **`/plan` says that it is planning and what to do next,** and a bare `/plan` asks what to plan without a model turn.
- **The agents panel keeps `X stop` in its footer on narrow terminals.**
- **An agent that asks for a tool the session does not have says so,** instead of `Permission denied`.
- **The `Ctrl+C` hint says to press it twice quickly,** so the line stays true while it is on screen.
- **After `Esc`, the goal notice says your next message continues it.**
- **`/logout` asks before it removes a key or signs you out.**
- **Screens line up and read in full.** At 60 columns the delete-session warning, the theme descriptions and the provider list are no longer cut. Long folder paths keep their end. Model prices line up in columns. The session tree shows a failed reply as a sentence instead of raw JSON. The first-run colour screen is now called Theme. The light theme's faint text and `!` commands are darker. Resizing no longer repeats a failed request's error, and long coloured messages wrap inside the margin.
- **Fixed for editors and other programs that drive Typo:** `typo acp` answers cancel and permission replies while it works, `typo mcp serve` can be cancelled and answers pings during a call, a failed extension reload keeps the session usable, and one invalid byte no longer ends the connection.
- **Fixed: sessions.** A failed write is undone, and renaming a session from another window no longer stops it from saving.
- **Fixed: on macOS, `typo secret set` no longer hangs after you press Enter.**
- **Fixed: `/panel` never runs a filter configured inside a submodule just by looking.**
- **Fixed: `/panel` commits the staged submodule you were shown**, not every other file, and commits nothing if the staged files changed while the dialog was open. A message rejected by a hook is kept.
- **Fixed: every `/panel` row can be selected**, also when a path or a skill file is listed twice.
- **Fixed: terminal control codes in replies, errors, session names, folder and branch names, shell output and tool images no longer reach your terminal.** Image data that is not base64 shows as text.
- **Fixed: long input is no longer typed as fragments of escape codes** when the terminal is busy.
- **Fixed: pasting into a searchable list no longer confirms a row**, and key names in `keybindings.json` may use capitals.
- **Fixed: leaving fullscreen restores your terminal's keyboard mode.**
- **Fixed: `Esc` and `Ctrl+C` cancel `/compact` and other commands that run between turns.**
- **Fixed: a reload keeps your draft and queued messages**, and `/share` keeps its link on screen in fullscreen.
- **Fixed: a saved proxy key is never sent to the vendor's own address** during the key check.
- **Fixed: maths no longer hides the text after it, overflows its width or crashes on very deep formulas**; narrow tables and code blocks keep their shape.
- **Fixed: `pi-debug.log` is readable only by you.**
- **Fixed: the llama.cpp download list and `/scoped-models` act on the row you selected.**
- **Fixed: dragging onto "Jump to latest message" no longer copies the hidden line behind it.**
- **Fixed: transcript search scrolls to a match hidden behind "Jump to latest message".**
- **Fixed: dialogs no longer pass terminal control codes from your history to the terminal**, for example when you label a tree entry or delete a named session.
- **Fixed: renaming a session in `/resume` keeps it selected when the list reorders.** `Enter` could open a different session.
- **Fixed: an open agent that leaves the filtered list in `/panel` returns you to the list.** The view no longer switches to another agent.
- **Fixed: `Enter` on a completed file path such as `/usr/bin` only inserts it.** It no longer also sends your message or runs a `!` command. The same holds for `@file` completions in a message that begins with `/`.
- **Fixed: moving the mouse no longer cancels a `Ctrl+]` jump or the `Esc`-again offer to stop agents.**
- **Fixed: `Tab` completing `/us` to `/usr/` on a later line no longer adds a second slash.**
- **Fixed: a crash when pressing `Alt+Y` after `Tab` completed a yanked file name.**
- **Fixed (FreePi): a sent message includes the file path of its pasted image.**
- **Fixed: taking queued messages back keeps the large pastes in your draft.**
- **Fixed: `Ctrl+Y` brings back a large paste with its content.** A cut `[paste #1 …]` label no longer comes back as plain text or picks up a later paste.
- **Every screen follows the same rules.** Footers name the keys and say whether `Esc` goes back, closes, cancels or denies. Removing, stopping and signing out ask first. Empty screens say what to do next. Switches read `on` and `off`.
- **Typing never answers an approval.** A question that opens while you type keeps your text in the message box, and `Enter` does nothing until you pick a choice.
- **`/favourites` replaces scoped models** (`/favorites` and `/scoped-models` still work). `/model` shows each model's price per million tokens, and searches every model when no favourite matches.
- **Easier to find things.** `/settings` has plain one-line descriptions, `/theme` has a search line, a mistyped theme suggests the nearest one, and lists forgive one wrong or swapped letter or a stray hyphen.
- **Commands do what you typed.** `Enter` never runs a guessed command; Typo asks `Did you mean …?`. New: `/context`, `/skills`, `/cost`, `/shortcuts`, and `exit`, `quit`, `:q` or `bye` to leave.
- **`!` commands stream their output** inside the conversation, and `Esc` stops them. An `@path` that names no file keeps your message in the box. Typo names skills that did not load.
- **Provider errors are plain sentences** that name the command to fix them. Retries share one line, and reasoning is set apart from the answer.
- **`/mcp add` and `/mcp remove`** work inside Typo, and a server that cannot start says why.
- **Readable colours in every theme.** `light` now brings its own background.
- **`/undo` works with every provider**, not only FreePi, and is faster. It never deletes or overwrites a file the checkpoint did not save, keeps file permissions, restores files and folders that swapped places, restores code that only mentions a token, and keeps working after 30 changed turns.
- **Safer permissions.**
  - A project's `.pi/settings.json` can only tighten your permission mode, and an unknown `permissionMode` refuses every tool call. A value there that is not text is ignored, so your own mode stays.
  - `deny` rules are honoured or reported, malformed `allow` rules are ignored, path rules cover numeric and media arguments, and wildcard `allow` rules no longer match `@../` or `file://` parent paths.
  - The hard safety floor catches `cd` behind wrappers, SSH keys through links, and more forms of pipe-to-shell and raw disk writes. `bash` rules and hooks also apply to background shells.
  - An agent's tool list and Freehand mode also apply to batched calls and calls from scripts, and `auto` asks when the classifier could not see the whole call.
  - A binary hot-reload asks on its own and shows the file.
- **Safer projects and packages.** Before you trust a folder, its `sessionDir` and Claude Code settings are not applied, and the trust question marks settings that run code. Oversized settings files and expanding YAML are refused. Passwords in package URLs are hidden in messages, and package git commands ignore `GIT_DIR`.
- **Secrets stay private.** Long values are kept whole at the hidden prompt, `Ctrl+C` works there, a pasted multi-line value is refused, a linked `secrets.json` is kept, and vault values are hidden in your `!` command output and in timeout errors.
- **Safer network use.** Headers from a fetched model catalog are never run or expanded, a `/connect` key is never sent to a custom address, and Radius sign-in opens only web addresses.
- **Fixed: provider replies.** A finished reply no longer hangs while the server holds the connection open, a Codex retry no longer repeats text or tool calls, a Bedrock stream cut mid-frame is retried, and one broken emoji no longer breaks later Codex turns.
- **Fixed: models and keys.** A newly found model gets default limits instead of another model's, models are no longer dropped because a local key is a short word, a `models.json` address override keeps its API format and comments, and the thinking level survives a model without thinking. A `llama.cpp` key stored as `$NAME` is resolved, and a bad `LLAMA_BASE_URL` no longer hides every provider.
- **Fixed: signing in.** Codex and ChatGPT sign-in finishes on macOS and Windows, and a sign-in or `/logout` during a token refresh no longer loses tokens.
- **Fixed: file tools.** `edit` refuses files that are not UTF-8, keeps unchanged line endings, keeps the old content when a write fails, and never stops a loose match mid-line. `read`, `edit` and `grep` refuse pipes and devices instead of hanging.
- **Fixed: shells and hooks.** Background shells run in your configured shell, keep running while their child processes hold the output, and survive output that is not UTF-8. `Esc` or `Ctrl+C` stops running hooks. A cut-off hook reply blocks. Code Mode limits script output and stops its worker when Typo is killed.
- **Fixed: subagents.** Fixed a deadlock and endless waits after a reload, background agents stop when their Typo quits, stopping an external agent ends all its processes, and a subagent can no longer use a folder that escapes the project's rules.
- **Fixed: goals, agents and workflows.** A goal is not reported complete while finished tasks are unverified, a cleared goal takes its task list with it, the assistant hears what you did to an agent, and an agent file keeps its limits despite a byte order mark or list-style frontmatter. Workflows no longer stay `running` forever or run a different workflow than the broken project one.
- **Fixed: `/panel`.** Committing staged files never adds everything, submodules are handled safely, `/shells` opens running commands, and a refused commit keeps your message.
- **Fixed: `typo cron` and `typo trigger`.** Restricted day-of-month and weekday fields, clock changes, `--max-runs`, skipped runs, logs, updates, interrupted runs, concurrent edits and token names all behave correctly.
- **Fixed: journals, `/dream` and `/import`.** They honour `sessionDir`, read the newest messages, report a failing `--model`, and `/import` finds Claude Code and all Codex histories.
- **Fixed: terminal output.** Text from tools, providers and the footer can no longer send control sequences to your terminal. A paste into a list no longer selects anything, `keybindings.json` key names ignore case, and math and tables render correctly.
- **Fixed: updates and reload.** A Cargo build is never replaced, a copy outside a managed install stays put, slow downloads finish, an `rg` or `fd` download stops when its checksum cannot be fetched, and a reload does not send your startup prompt again.
- **Fixed: extensions.** One bad request or an ignored abort no longer brings down the extension host, it exits with Typo, and the SDK writes sessions privately and atomically.
- **Fixed: videos.** Paid videos left behind by `/new`, `/resume` or a provider switch are named with their ID, and text limits count characters, not bytes.
- **Fixed: MCP.** Sign-in completes on macOS, `typo_prompt` rejects an unknown model or thinking level and applies `read_only` to that call only, reading a session never changes its file, and the bus bridge no longer returns an old message as a reply.

## 0.1.26

- **New: `/panel`, one screen to see and control everything.** Open it with `/panel`, `Ctrl+R` or `typo panel`, also while Typo is answering. It shows what needs you and what is running, your agents, git changes (read diffs, stage, commit), scheduled prompts, MCP servers, skills and permissions. Use the keys at the bottom or the mouse. `Esc` returns to the chat with your unsent message intact.
- **New: `/mcp enable <server>`, `/mcp disable <server>` and `/permissions forget <tool>`.**
- **Changed:** `/tasks` opens the Agents section of the panel. `F` filters the list; `Tab` now moves to the next section.
- **Changed: a shorter start.** Typo no longer lists your context files, skills and prompts when it opens. To bring the lists back, set `/settings` → Quiet startup to `false`, or start with `--verbose`.
- **New: the Freepi look.** `/theme freepi` (night) and `/theme freepi-day` (white) give each subagent its own bot, which moves while it works and sleeps while it waits. The top is one small header with the Freepi logo: the real image in terminals that show images (Ghostty, Kitty, WezTerm, Warp), blocks in other full-colour terminals, and `›π` in small windows or with limited colour. Each release opens with one full-colour card. `/card` shows the cards again.
- **Fixed: images stay on screen.** Pictures no longer disappear after you close `/model`, `/settings` or another dialog, or return from an external editor. An image with text beside it is now cropped as it scrolls instead of vanishing.

## 0.1.25

- **New: `/plan <what to build>`** plans with you first. Typo looks at the project, replies with a short plan, and builds it with subagents once you agree.
- **The cost includes your subagents.** The footer and `/session` left out what subagents spent. They now count it, including nested and background subagents, and the cost and context size update while Typo works.
- **Agents have clear names.** Agents started together show a short title, such as "Web page", instead of the start of their instructions.
- **Opening an agent in `/tasks` shows its work first.** A working agent opens at its newest output and a finished one at its answer. If it finishes while you watch, the view moves to its answer. The instructions come last.
- **You can see when a command may be stuck.** After 10 seconds the working line says "Running a command for 3m 05s". If you send a message then, Typo tells you how to stop the command and keep your message.
- **Subagents have 10 minutes by default**, up from 3, so they can finish writing code and running tests.
- **The folder trust question names shared skills** from a folder above, instead of saying there is nothing to load.
- **OpenCode and Gemini subagents ask before running a command** when your session asks for approval. OpenCode used to run commands without asking. If nobody can answer, the command is refused.
- **Fixed:** a project's own harness settings load only after you trust that project's files.

## 0.1.24

- **Typo shows no ads for now.** It no longer requests, shows or reports FreePi ads.
- **FreePi credits stay current.** Typo refreshes your FreePi account after every reply, like the FreePi CLI.
- **Removed: Claude subscription sign-in** (`/login claude` and `sk-ant-oat` tokens). A saved Claude sign-in is ignored until you replace it with an API key or run `/logout`. To use a Claude subscription, run `claude auth login` and ask Typo to spawn a claude subagent. To use Claude models directly, run `/login anthropic` with an API key.
- **Secret Shield hides passwords in database addresses**, such as `postgres://user:PASSWORD@host/db`, `user:PASSWORD@tcp(host)` and `Server=…;Password=…`. The model sees a placeholder, and Typo puts the exact password back when a tool runs. Later requests hide it again, wherever it appears.
- **The model knows what a Secret Shield placeholder is**: a hidden secret it can use but not read, and what to try when a login fails.
- **Fixed (Windows):** FreePi links that contain `&` open correctly.
- **Subagents have the same rights as the session that starts them.** Scouts, planners and reviewers are no longer always read-only, and Claude Code or Codex subagents run without extra limits when your session is unrestricted and has no rules or hooks that check tool calls. The agent can still restrict a subagent with `read_only` or a shorter tool list, and the limits in your own agent files also apply in groups and workflows.
- **Fixed:** adding a tool with `"defaultTools": ["+codemode"]` no longer turns off subagents.
- **Claude Code subagents explain a rejected API key.** When an `ANTHROPIC_API_KEY` in the terminal replaces your Claude subscription and fails, the error says so and how to fix it.

## 0.1.23

- **Quitting leaves a clean screen.** `/exit` clears the terminal and shows `Bye from Typo!` with the command to resume the session. Earlier terminal output stays in the scrollback. To leave the conversation on screen as before, set **Fullscreen exit output** to `transcript` in `/settings`.

## 0.1.22

- **Code Mode scripts become reusable tools.** When a script is worth keeping, the agent saves it with `saveTool`, and later sessions find it with `searchTools` and call it as `tools.<name>(args)`. Tools are saved in the project (`.pi/codemode/`). Saving one for every project asks you first. `/codemode` lists, shows, deletes, or makes a tool global.
- **Security:** a project that contains only saved workflows (`.pi/workflows/`) now asks for trust like other project resources.

## 0.1.21

- **Repeated tool calls share one row that counts up**, such as `Read 4 times` or `Bash 3 times`, with the latest file or command and any failure. **Ctrl+O** opens every call. Resumed sessions look the same.
- **Hidden thinking stays in the working line.** The spinner says `Thinking` instead of adding a `Thinking...` row at each step.
- **The footer shows the cost on paid models from the start.** A model you added without a price shows `cost unknown`. A long model ID gives up its path before the cost is dropped.
- **Finished subagents keep their conversation.** Messaging one, from the model or with **M** in `/tasks`, continues where it stopped instead of starting over.
- **Read-only subagents can see git changes** with `git_inspect`: status, diff, log, show and blame, without a shell.
- **Subagent groups accept `timeout_secs` and `max_turns`** for each agent. Shortened group results keep every agent and say how to read each full report.
- **`/tasks` scrolls the selected agent** with **PgUp**, **PgDn**, **Home**, **End** and the mouse wheel.
- **Fixed:** the prompt and footer no longer disappear after **Enter** when FreePi asks about credits.
- **Fixed:** a provider address that already ends in `/v1`, or in the full route, works with every API format. Before, requests could go to `/v1/v1/messages` and fail with a 404.

## 0.1.20

- **One look for every dialog.** Pickers, settings, sign-in, approvals and text fields now share one box in one place, with the keys always in the same row. `/tree` uses it too. Lists keep their height while you type, and moving between steps no longer blanks the screen.
- **Simpler sign-in.** `/login` is one searchable list with FreePi and popular providers first and a `✓ connected` mark. It asks how to connect only when there is a choice, and **Esc** goes back one step. Browser sign-in shows the link, code and elapsed time in a box. A key the provider rejects is caught before it is saved, for nearly every provider.
- **First launch leads to a connected model.** The startup choice opens the matching sign-in. **Esc** there no longer quits Typo. `fd` and `rg` install in the background instead of holding up the prompt.
- **`/model` searches every connected provider** on a new **All** tab, with each provider's default model first. Left and right still show one provider.
- **Any provider from the address in its documentation.** Paste `https://api.example.com`, `…/openai` or `…/anthropic` and Typo finds the model list and the API format. Known names and addresses open their own sign-in. Ollama and LM Studio are in the `/login` list, need no key, and tell you how to start them when they are not running.
- **Search finds what you typed.** In `/model` and `/login`, names that contain your words hide loose matches, so `claude opus` lists only Opus. A name that is not in the `/login` list offers to add the provider by its address.
- **Your first model is remembered.** The first model you choose becomes the default for the next launch. After that, use **Ctrl+S** in `/model` to change it.
- **FreePi sign-in** accepts an existing token and checks it before saving, works behind an HTTP proxy, and says so when you decline. `/tos` and `/privacy-policy` work in every mode.
- **`/provider` lists your providers.** Pick one to choose a model, reload its list, replace its key or remove it.
- **`/tasks` shows what each agent is doing**: one row per agent with its task, state, current step and time, a message box with read receipts, and a confirmation before stopping. Typo says when background agents finish. **Esc** stops the turn, and a second **Esc** stops background agents.
- **`/permissions`** opens a list of modes. Approvals keep the conversation in view and show long commands in full.
- **Security:** only the dialog on top takes keys, so an answer to one question can never approve a command in a dialog hidden behind it. Approvals wait while an external editor has the terminal. The question before starting an agent shows its harness, provider, model, folder, tools and session before the task.
- **More than 100 providers in `/login`.** FreePi and OpenRouter come first. Another 80 have their address and API format built in, including DeepInfra, Cohere, Perplexity, SambaNova, Nebius, SiliconFlow, Alibaba Cloud, Venice, Surplus Intelligence, Lyber, Cheaper Inference, vLLM, llama.cpp and Jan. Pick one, paste a key, and Typo reads its models. `/login deepinfra` goes straight to it. Models a provider marks as image, video or music only are left out.
- **Removing a provider** says what it forgets, keeps the comments and layout of `models.json` when nothing in it changes, and clears the provider as your default.
- **Easier to read.** Long command descriptions end with `…` in the `/` list, and `/setup` no longer appears beside its twin `/provider`. Text in every theme has a contrast of at least 4.5:1, dialogs clear the screen behind them, narrow terminals keep the model name in the footer, and model errors say what to do next.
- **Fixed:** a malformed tool call from a model no longer makes every later message fail. A message sent with no model connected goes back to the prompt. **Tab** on an empty prompt inserts nothing.
- **Fixed:** the end of a streamed reply no longer stays hidden while the model pauses. Typo limits how often it repaints, and the last words could wait for the next ones to arrive.
- **Fixed on Windows:** background commands use Git Bash like foreground ones, and the bundled skills load correctly. The guard against deleting your home folder also recognizes `C:/Users/…`.
- **Changed:** a `permissions.json` that cannot be read now blocks every tool and names the file. Before, its rules were silently ignored.
- [FreePi guides](docs/FREEPI.md#skill-guides) load on demand. Use `/skill:<id>` with an optional task, or let the model look up relevant guides. Typo remembers the guide version for each session branch and checks it again after compaction.
- [Provider setup](docs/GETTING_STARTED.md#adding-or-repairing-a-provider) loads models from a name or API URL. Replace a key with `/provider key`, reload models with `/provider models` and search inside the selected provider tab. Claude, Codex and ChatGPT sign-in links are selectable and copyable with Tab. ChatGPT can use another callback port and lets you correct a pasted redirect without restarting.
- [Terminal media](docs/GETTING_STARTED.md#in-terminal-media-preview) adds local previews for single images, comparisons, video storyboards, audio waveforms and interactive OBJ/STL meshes. FreePi image and video tools save project files and display them in the transcript. Video renders require a price confirmation and can be resumed by job ID.
- [FreePi session controls](docs/FREEPI.md) add history import, code-block selection, file checkpoints, saved-credit choices, Secret Shield, background jobs, connected agents, private models, Hive and Telegram. FreePi’s `/dream` review runs in the background. Use `/dream status`, `/dream apply` or `/dream discard` to manage proposals. The [parity checklist](docs/FREEPI_PARITY.md) records the comparison with published FreePi CLI 0.6.42.
- For Claude, Codex and ChatGPT, the browser tells you when Typo is waiting for a valid link. After returning from the provider, check Typo for the sign-in result. A redirect containing both an error and a code keeps the prompt open.
- The [subagent tool](docs/FREEPI.md#subagent-delegation) can run tasks in parallel, pass results between steps and ask a planner, workers and a reviewer to handle a goal. Workers inherit the active permission mode, tool exclusions and context-file preference. Stopping a group also cancels queued tasks, and a crashed worker stops its chain.
- Foreground and background shells no longer inherit the native subagent's API key, bus token, socket or recovery file settings.
- [Typo Chromatic](examples/chromatic/README.md) pairs a Game Boy Color ROM with an Apple silicon Mac app. It offers English dictation, review of each prompt and its possible credit cost, and FreePi sign-in by phone. Loading the cartridge alone gives you instructions and a phone sign-in link.
- Rust SDK callers can use `AgentBuilder::no_context_files()` to skip project instruction files independently of project approval.
- Choosing Free Mode no longer falls back to a paid provider. Model cycling stays in the current mode, and a restored session only looks for replacement models on its original provider.
- Periodic journals now require opt-in and stay with the active session and provider. The separate idle checkpoint is local and remains on by default.
- Typo now offers FreePi and personal accounts on first launch. A personal model runs without FreePi ads, hosted tools or background account refreshes. Change **Free Mode at startup** in `/settings`.
- **Idle compaction** saves a private Markdown work log and reduces large terminal sessions before a known cache deadline. This local operation is enabled by default and can be disabled in `/settings`.
- Terminal redraws keep the draft visible during updates and retry inline images after a failed write.

- **Fixed:** after `/login` to FreePi, Typo offers to switch to FreePi's default model (or the first FreePi model while the catalog refreshes; for FreePi Defense, its first model) when the active model belongs to another provider and was picked automatically, from a saved default or an env key. Before, a stale `ANTHROPIC_API_KEY` kept the session on Anthropic, and every message failed with `401 invalid x-api-key` after a successful FreePi sign-in. The switch asks the same privacy question as `/model` and `/free` (continue this conversation on FreePi, start a fresh session, or cancel), also when a resumed conversation has history but no active model; cancelling keeps the old model and saved defaults, and the login still succeeds. A model chosen with `--model`, `--provider` or `--models` is never replaced, and with an explicit `--models` scope only a FreePi model inside that scope is selected. At startup, a FreePi user whose cached catalog lacks the built-in default model also starts on a FreePi model instead of an env-key provider.
- **Fixed:** a subagent only inherits an API key (`--api-key`, or a parent's custom-provider key) when it uses the provider that key was given for. Before, after switching provider with `/model` or `/login`, a subagent could send the previous provider's `--api-key` to the new provider, for example FreePi.
- **Fixed:** the FreePi sign-in URL and code printed by `/login` can be selected and copied: they are shown on the normal screen with mouse reporting off (the fullscreen editor kept it on, so drags went to Typo), and the TUI comes back afterwards. A plain http(s) URL is also a clickable OSC 8 link and is opened in the browser. A server-supplied URL with control, whitespace or Unicode bidi/format characters, userinfo (`user@host`) or no host is never opened: it prints as sanitised plain text with a warning. The confirmation code is sanitised the same way. The consent prompt accepts `y`/`yes` and Enter, and Esc or Ctrl+C cancels the prompt or the wait for approval without ending Typo.
- **Fixed:** when handing the terminal to an external program, Typo attempts every terminal restore step even if one fails, so the editor is not left half-restored.
- **Fixed:** denying a tool approval (or a hot-reload approval) during `/goal` stops the automatic goal follow-ups, like Esc: the goal stays active, Typo says "Goal still active · /goal clear ends it", and the next message you send continues the goal (a subagent report or a `/loop` tick does not). Work that is already done and verified still completes the goal. Before, goal mode kept sending follow-up turns (8 in one walk) in which the model only asked what to do.
- **Fixed:** the trust prompt keeps its `!` warning lines and choices on a very short terminal (22x8): plain `·` lines are dropped first, and no newline after the hint scrolls the title away. When `.pi/settings.json` is not valid JSON the prompt says so (`! .pi/settings.json is not valid settings JSON — Typo will not load it; fix it or delete it`) instead of "Nothing in it that Typo would load or run". In the session picker, Rename and Ctrl+D delete name a `/goal` session as `◆ Goal: <objective>`, as the list row does, and the delete prompt is redrawn at the current width on open and on resize.

## 0.1.5

- **Fixed:** resizing the terminal while a long reply streams (for example 40 to 100 columns) no longer leaves rows wrapped at the old width, a cut-off row and missing items in the fullscreen view. The streamed reply is re-rendered at the new width and the old rows rewritten; the rewrite was capped at the terminal height, which a view that keeps every row (the fullscreen viewport) does not need. The cap now follows whether the editor has that view, not the fullscreen setting; without it the cap stays.
- **Changed:** the default system prompt adds three rules after Pi 1.0.0's: fix the same bug in related and sibling code, make user-facing messages actionable, and claim only what was verified in the final message. In the same-model comparisons with Claude Code, the first and third took the jmespath bug hunt from 0 of 2 passes to 3 of 3, and the second raised the error-message rubric score from 31.5 to 34.75 of 40 (`docs/ux-walker/run9-parity/SUMMARY.md`). This is a deliberate difference from Pi's prompt; `SYSTEM.md` still replaces the whole default.
- **Fixed:** a `/goal` that finishes and verifies its work on its last allowed follow-up turn says "Goal complete" instead of "stopped after N follow-up turns". `/goal clear` typed during a run ends the goal at once ("Goal cleared · the current turn finishes first") instead of waiting until the goal finished. `/goal clear` with no goal says "No active goal.", starting a goal while one is active says "Replaced the previous goal: …", and `/goal --max 0` is a usage error.
- **Fixed:** `/goal clear` ends goal mode (it used to start a goal named "clear"); hints and usage now name it, and `stop`/`off`/`cancel` still work. Esc or an error stops only the current turn: the goal stays active and Typo says "Goal still active · /goal clear ends it", instead of resuming silently on the next prompt.
- **Fixed:** `typo trigger rm` also deletes the bearer token `typo trigger add` generated (`TYPO_TRIGGER_<NAME>_TOKEN`) and says so; a secret named with `--token-secret` stays. `typo trigger add --token-secret NAME` (or `--hmac-secret`) refuses a secret that is not in the vault or the environment, instead of saving a trigger that rejects every request.
- **Fixed:** `typo cron add` (and the `scheduled_job` tool) refuses a job name already in use, naming the existing job's id, so `cron show <name>` always finds one job. An explicit `--name ""` is an error; leaving `--name` out names the job after the prompt's first four words.
- **Fixed:** `/update` and `typo update --self` say the update server could not be reached (with curl's error) instead of "response has no version", name a proxy or rate-limit answer, and skip a development build with a message saying so.
- **Fixed:** built-in skill and guide files under `builtin/` are written 0644 whatever the umask (one was seen at 0664), and older loose copies are tightened.

- **Security:** curl errors hide `user:password@` in a proxy given without `scheme://` too. (Known limit: a provider base URL that embeds credentials is still passed in curl's argv; keys in headers already go through stdin.)
- **Security:** the credential floor covers both `~/.typo/agent` and `~/.pi/agent` whichever is active (the built-in `grep` could return the other folder's `auth.json`), catches NTFS hard links to credential files on Windows, checks the file `read` actually opened (a symlink swapped in after approval is refused), and refuses a recursive shell tool on a folder above the agent folder (`grep -r x ~`, `tar czf x.tgz ..`). Glob expansion in the shell check reads a folder as a stream and charges its work limit per 256 entries, so a huge folder cannot exhaust memory.
- **Fixed:** a non-UTF-8 command-line argument no longer panics; `typo` prints `Error: argument N is not valid UTF-8` (by position, so part of an `--api-key` value or terminal control characters are never echoed) and exits 1.
- **Fixed:** `typo --list-models | head` no longer panics on a broken pipe; the listing is written once and a closed reader exits 0.
- **Fixed:** SIGINT in print (`-p`/`--mode json`) mode now aborts the turn like SIGTERM/SIGHUP — running tools are reaped, the aborted assistant message is persisted, and `typo` exits 130. Interactive Ctrl+C handling is unchanged.
- **Fixed:** a built-in value flag at the end of the command line (e.g. `typo --provider`) reports `Error: Option --provider requires a value` instead of `Unknown option`.
- **Security:** automation output is no longer world-readable: `automation/` and `automation/runs/<key>/` are created 0700 and run logs, `tick.log` and `trigger.log` 0600, and folders or logs left readable by older versions are tightened on next use.
- **Fixed:** `typo trigger add` on an existing name no longer silently rotates its bearer token. It keeps the stored credentials (and says so) unless `--token-secret` or `--hmac-secret` is passed.
- **Security:** the built-in `grep` never returns lines from `auth.json` or `secrets.json`, whatever folder it searches. Permission path rules follow dangling symlinks to the file a write would create, match the literal working directory (glob characters in it are escaped), require both the lexical and resolved path to match an `allow` rule, and check the spelling `read` actually opens. The shell credential check keeps quoted names whole, resolves `..` after a symlink the way the kernel does, and has a per-command work limit.
- **Fixed:** `ls *.json` from the home folder and `ls -r` inside the agent folder are no longer refused as credential access.
- **Fixed:** a SIGINT after SIGTERM/SIGHUP no longer force-exits print mode; only a second Ctrl+C does.
- **Fixed:** `/model` aligns descriptions in one column, ends overflowing rows with `…`, shows full model ids without descriptions on narrow terminals, and no longer draws its border against the welcome card's border.
- **Fixed:** `/mcp` with no servers now shows "No MCP servers configured…" in fullscreen instead of nothing.
- **Fixed:** in `--tui-mode regular`, a message typed while the model is answering (steering) now appears in the transcript when it is delivered.
- **Fixed:** Ctrl+O lists typo's own `/dream` prompt and `typo` skill under "built-in" instead of "path".
- **Fixed:** command output (`/session`, `/permissions`, notices) has the transcript's one-column margin in both modes, and long paths wrap under their label instead of running off the edge. In regular mode slash commands echo as a `❯` line instead of leaving the editor frame and cursor behind.
- **Fixed:** print mode no longer starts the next positional prompt after Ctrl+C/SIGTERM, an interrupted `session_start` hook still runs shutdown and exits 130, and two Ctrl+C presses force an exit even after SIGTERM.
- **Fixed:** `/compact` shows "Compacting context" on the working line while it summarizes, and says so when the summary did not make the context smaller. Command errors in fullscreen appear as a status line instead of inside the editor frame.
- **Fixed:** `/usage` says when FreePi credits are unavailable (not signed in, or the request failed) instead of silently showing only session usage. `/help` now lists `/goal`, `/loop`, `/todo`, `/permissions`, `/agent`, `/mode`, `/dream`, `/reload-app`, `/whats-new`, `/gift` and `/close-other-session`.
- **Changed:** selected rows use Pi's markers: `→` in `/model`, `/settings` and `/provider`, `›` in `/resume` (was `>`). `/fork` ends long messages with `…`.
- **Fixed:** a command run while a reply streams (`/name`, `/session`) no longer splits the reply mid-sentence; its output appears after the paragraph being written (or after two seconds if the reply stalls).
- **Fixed:** `/name` output has the transcript margin and no longer leaves a second editor frame in fullscreen.
- **Fixed:** `/export` errors name the path that failed; `/import` checks the file exists before asking to replace the session, and errors name the user's file instead of an internal temp file.
- **Fixed:** dialog questions wrap instead of being cut off on narrow terminals; long `/setup` and dialog rows end with `…`.
- **Changed:** `/new` and `/clear` both report "New session started", as Pi does.
- **Changed:** bare `/permissions` lists the four modes with what each does, and how to keep one; `/help` describes `/usage` as credits and session cost.
- **Fixed:** error, abort and truncation notes in the transcript use the theme's error colour after a blank row, as Pi does (they printed as plain text).
- **Fixed:** a request that cannot reach the provider (connection refused, DNS, proxy, TLS) reports curl's own error and is retried, instead of "Stream ended without finish_reason".
- **Changed:** the approval prompt in `ask` mode asks a plain question ("Allow write to notes.txt?"), shows the reason on its own line and previews the command or the first lines a write creates; dialog titles and the selected option use the accent colour, as in Pi.
- **Changed:** a blank row separates each user prompt from the turn before it, like Pi's padded user message.
- **Changed:** a collapsed bash result shows the last lines of output under an "… (N earlier lines · Ctrl+O to expand)" row, as Pi does, instead of the first lines.
- **Security:** the approval prompt shows control characters in a command or path as `\xNN`, so a carriage return or escape sequence cannot make the prompt display a different command from the one that runs.
- **Changed:** the write tool card previews the first 4 lines of the file it creates, with a "+N more lines, M total" row, as Pi does.
- **Security:** curl transport errors hide `user:password@` in proxy URLs; curl's stderr is drained while the request runs so a full pipe cannot stall it; the approval prompt falls back to the call's arguments for tools other than bash and write, escapes bidirectional-text controls, and sizes its preview to the terminal so the question stays on screen.
- **Changed:** `/session` shows bold section headings, dim labels and plain values, as Pi does; it was all dim.
- **Fixed:** command notices (for example "Permission mode set to ask") no longer disappear when the terminal is resized; they return to the turn they followed, including notices issued while a turn runs. `/new`, `/resume` and other session changes still clear them.
- **Fixed:** after `/new`, `/clear`, `/resume`, `/fork` or `/clone`, `ask` mode blocked every tool as "non-interactive" instead of showing the approval prompt. The new session now keeps the terminal's approval prompt, fullscreen setting and update fingerprint.
- **Fixed:** "1 earlier line" / "+1 more line" grammar in tool cards, and a double blank row after `/session`.
- **Changed:** the bash tool card is headed "● Bash" (or "● PowerShell") like the other cards; "● Ran" showed before the command ran and stayed when it was denied.
- **Fixed:** on a short terminal, dialogs shorten their message (an approval preview) to keep up to three options on screen, and the key hint is clipped with an ellipsis instead of being cut mid-word.
- **Changed:** the `/model` picker drops the `provider/` prefix from ids on a provider tab (the tab names it), so names and the "· default" marker fit at 80 columns. Picker and dialog modals clear their rows across the full width, so the editor's rules no longer show beside the box.
- **Changed:** `/resume` rows show the message count next to the age, and the folder in the All folders view; the current session's title is in the accent colour and named sessions in the warning colour, as in Pi. Empty lists use Pi's hints ("No sessions in current folder. Press Tab to view all."). Deleting a session removes its row in place instead of rescanning every session file.
- **Changed:** the `/tree` footer names the filter-cycle key ("Ctrl+O filter"), as Pi's tree help does. `/new` and `/clear` share one handler (no behaviour change; an extension can still override `/clear`).
- **Fixed:** in fullscreen mode, opening a dialog command such as `/model` or `/settings` no longer leaves the submitted command and a second cursor visible under the dialog; the editor is cleared first, as inline mode already did.
- **Fixed:** a possible freeze during a turn: the redraw check and an extension notification took two locks in opposite orders. They now take them in the same order.
- **Fixed:** the approval dialog shows the command or file preview before the reason. When the terminal is too short to show it, on open or after a resize, the dialog moves to "Deny", so Enter never approves something you could not see.
- **Fixed:** `/tree` labels each tool result with the call it answered, even when the provider reuses call IDs such as `call_0`; previously every result showed the last call's arguments.
- **Fixed:** under the system theme on a terminal that does not report its colours (tmux, many SSH sessions), code blocks, user prompts and tool cards had a background identical to the terminal's (pure black or white), so code looked like prose. The fallback themes now use the panel colours the system theme computes for a black or white terminal. Code blocks still have no fences, so copying gives only the code.
- **Fixed (security):** `/permissions reload` dropped a `--permission-mode` given on the command line and fell back to the settings mode (for example from `ask` to `unrestricted`). The flag now outranks settings on reload, as it does at startup.
- **Fixed:** an approval dialog opened right after parallel tool calls could stay hidden behind the last editor frame until a key was pressed. The dialog now repaints once shortly after it opens.
- **Changed:** an approval for a shell command whose preview hides some lines starts on "Deny", like a dialog cut by a short terminal. Tool results name the file by the path the model gave (`src/retry.rs`, not `retry.rs`), so results from parallel calls can be matched to their calls.
- **Fixed (security):** `/new`, `/clear`, `/resume` and `/fork` reset a mode chosen with `/permissions` (for example `ask`) to the configured mode, so tools then ran without approval. The mode now holds until typo exits.
- **Fixed:** `/hooks` warnings showed a raw colour code (`[38;2;…m`). `/goal --max 3` with no objective started a goal named "--max 3"; it now prints the usage. Shell tools find `typo` (for `/dream` and the typo skill) even when it is not installed on `PATH`: the running binary's folder is added at the end of `PATH`.
- **Added:** the footer starts with a badge (`ask mode`, `auto mode`, `read-only mode`) whenever the permission mode is not the default, and `/permissions save` writes the current mode to `settings.json` so future runs start in it.
- **Fixed:** `/tree` marks every entry on the active path with `• ` before its text, as Pi does. The old `*` after the leaf alone disappeared when the leaf was a hidden entry (for example a label). The todo panel no longer names a one-item list twice.
- **Fixed:** the `/resume` header keeps its `(k/N)` count on narrow terminals. Cycling `/tree` filters with Ctrl+O returns to the selected entry after a filter that hid it, instead of jumping to the first row.
- **Fixed (from the 2026-12-06 `/ux-visual` pass):**
  - An edit approval shows the change as `- old` / `+ new` lines instead of raw JSON, including a legacy top-level `oldText`/`newText` pair sent alongside `edits` (both run). An edit whose preview is cut starts on Deny, like a cut command.
  - The trust prompt lists `shellCommandPrefix`, `shellPath` and `npmCommand` among the things that run code.
  - After a Deny, the model is told the call did not run and to stop and ask how to proceed, instead of retrying it or working around it with another tool. `read-only` mode tells it the step needs a less restrictive mode.
  - The approval dialog's hint reads `↑↓ select   Enter choose   Esc deny`, and drops the arrow keys first when narrow so `Esc deny` stays visible. An edit with several replacements numbers them (`edit 1 of 2`).
  - After a resize, the rename and `/tree` label inputs re-clip their top rows with "…" at the new width, and `/shells` no longer leaves rows of the old drawer above the new one.
  - The rename and `/tree` label inputs scroll so the cursor stays visible in long text, the `/trust` folder path keeps its end after "…", and the `/thinking` and `/model` hints end in "…" when cut.
  - In fullscreen, notices printed by commands (`/permissions`, `/help`, `/hotkeys`) stay on screen after a dialog such as `/tasks`, `/thinking` or `/shells` closes. Commands that switch the session or branch (`/resume`, `/tree`, `/fork`, `/clone`, `/import`) and `/trust` still start from a fresh transcript.
  - Skipping the first-run colour picker with Esc saves the default (obsidian), so the picker no longer returns on every launch. Ctrl+C still saves nothing.
  - Goal mode says when a goal ends: `Goal complete: <objective>`, that it stopped at its follow-up turn limit, or that the turn was cancelled or hit an error. Before, it ended silently.
  - The approval preview uses the terminal's height instead of stopping at 8 rows, so a longer edit can be read in full in a tall terminal.
  - Bare `/permissions` no longer breaks lines mid-sentence and says correctly that destructive commands are blocked in every mode except `unrestricted`. `/permissions ` completes its arguments.
  - On a short terminal the approval keeps one row for the command by clipping its title.
  - The trust prompt lists a project's plain settings (it said "Nothing in it that Typo would load" while asking for trust). It keeps its explanation at 40x15 by dropping the blank rows first, and its hint no longer wraps mid-word.
  - Selector hints fit narrow terminals: the arrow-key part goes first, so the confirm and cancel keys stay. Selector hints are dim.
  - The `/resume` delete confirmation reads like Pi's ("Delete session? Enter confirm · Esc cancel", in the error colour, shortened when narrow) instead of printing a clipped file path. Its key notation is consistent (Ctrl+D and Ctrl+R, not ^D and ^R), and message counts no longer include typo's system-prompt record.
  - `/copy` from the editor no longer leaves a stale editor frame.
  - `/todo add` prints only the added item.
  - Tool headers show lists as a count (`items=[2]`) instead of JSON.
  - `/hotkeys` output now survives a terminal resize, like other command output.
  - Dialogs fit small terminals: `/theme` sizes its list to the screen, `/shells` drops its output box before its hint, a `/model` dialog no longer leaves a ghost corner after a resize, and titles with a `(k/N)` count shorten the title and keep the count.
  - `/tasks` with no subagent tasks and the peer bus off prints one line instead of three empty panes (with the peer bus on it still opens, since peers appear live).
  - `/help` on a terminal under 60 columns stacks each command above its description instead of interleaving two columns.
  - The slash popup lists Pi's own commands before FreePi account commands on equal matches (`/re` → rename, resume, reload before referrals).
  - The custom-provider wizard shows a cursor and an "e.g." placeholder, says "Enter next" until the last step, and no longer saves the made-up `https://api.example.com/v1` when the URL is left blank.
  - `/goal` shows one `◆ Goal: <objective>` line instead of the nine-line instruction block (the model still receives the full text); the start notice is shorter.
  - The `system` theme in a terminal that does not report its background (tmux, SSH) uses the terminal's own palette for links, code and diffs, like Pi, instead of fixed navy, green and maroon, and draws no code band.
  - The obsidian, ember, nord and paper scrollbars have readable contrast.
  - Session views follow Pi's look: `/resume` shows `◉ Current Folder | ○ All  Name: All  Sort: Threaded` (dropping whole parts when narrow, never the active scope or the count) and keeps a named or current session's colour on the selected row; `/fork` has Pi's description line, rules and colours, with a compact layout for short terminals; the rename input shows which session it renames; the `/tree` label input keeps the tree header and shows the target entry; `/tree` rows use Pi's role colours (`user:` accent, `assistant:` success, tools muted, settings dim) with the label before the text.
  - Goal sessions are listed as `◆ Goal: <objective>` in `/resume`, `/fork` and `/tree`.
  - The first-run color-mode picker shows each mode as a chip in that mode's own background and accent (they were all white), keeps its hint items whole in priority order (Enter save, Esc skip, ↑↓ preview, color-blind toggle), wraps its intro, and uses a one-row title on short terminals.

## 0.1.4

- **Added:** a built-in `typo` skill that shows the agent how to use, configure and extend Typo (changing settings, choosing between a setting, MCP server, skill, hook, schedule or extension, the secrets rule). Its guide topics, including the new `settings` topic, are written beside it so the agent reads text for the running version.
- **Added:** `/dream` and `typo dream`: a digest of recorded sessions (failing tools, repeated commands and reads, the largest outputs, user corrections) and a prompt that turns it into suggested prompt, skill and script changes without reading raw traces.
- **Added:** config hooks. Shell commands at `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Stop`, `Notification` and `SessionEnd`, configured under `hooks` in settings.json in Claude Code's format. They can block, ask, rewrite tool input or add context, and project hooks only run in trusted projects. `/hooks` lists them and `typo guide hooks` documents them.
- **Added:** `typo cron`, durable scheduled jobs that run headless on a schedule even when no Typo is open (`add`, `list`, `show`, `run`, `pause`, `resume`, `rm`, `logs`, `next`, `install`), with per-job working directory, model, permission mode and timeout, overlap protection, run logs, and launchd/cron integration. The agent gets a matching `scheduled_job` tool whose jobs can never be more permissive than its own session.
- **Added:** `typo trigger`, a local HTTP endpoint other apps can call (`POST /trigger/<name>`) to start a run, authenticated by a bearer token or an HMAC-SHA256 signature, with a prompt template filled from the request.
- **Added:** `typo trigger install` / `uninstall` / `status` keep the trigger listener running as a launchd agent (macOS) or systemd user unit (Linux), restarted if it stops.
- **Added:** `--permission-mode` to override `permissionMode` for one run.
- **Added:** a customizable status line. `statusLine` in settings.json runs a command in the background and shows up to three lines of its output under the footer, fed a JSON object with the session, model, git branch, token totals, cost and context use.
- **Changed:** the default system prompt is shorter and clearer, tells the agent when to search for tools (`tool_search`, or `searchTools` in codemode) before saying a capability is unavailable, and no longer points at documentation folders that do not exist.
- **Changed:** rarely used tools (`scheduled_job`, `cron_*`, `classify`, `save_capability`, `reload_harness`) are no longer declared on every request. A new `load_tools` tool loads them on demand when the agent describes what it needs, which cuts the tool schemas of an interactive session from 18 tools (~4,600 tokens) to 11 (~2,800). Naming a tool in `--tools` still declares it directly.
- **Added:** `colorBlindFriendly` (also in `/settings` and with `c` in the first-run picker), which shows success and added lines in blue instead of green so they differ from errors for red-green color blindness.
- **Fixed:** `wait_subagent` could return a subagent that was still marked running, with no output. The completion signal now fires after the final status and output are recorded.
- **Fixed:** the folder-trust prompt is painted in your configured theme (obsidian by default) instead of unstyled terminal colors.
- **Changed:** the folder-trust prompt lists what the folder would load and run (hook commands, MCP servers, extensions, skills, and so on), starts on "Don't trust this time" instead of "Trust", and offers "Trust this session only" and "Always trust this folder" separately.
- **Changed:** the first-run color mode picker and `/theme` show a sample of the interface in the previewed theme, when the terminal is tall enough.
- **Security:** direct access to `auth.json` and `secrets.json` is refused in every permission mode, `unrestricted` included, for `read`, `write`, `edit` and `grep` (by real path, so symlinks and a custom `TYPO_AGENT_DIR` do not hide them) and for shell commands that name them or a glob for them. Vault values that appear in any tool's output are replaced by `[secret NAME]` before the model sees them.
- **Security:** the shell check that protects `auth.json` and `secrets.json` now resolves what a command would open instead of looking for the agent folder's name: relative paths (`cat ../agent/secrets.json`), paths after `cd`, symlinks to the files, globs and `{a,b}` lists, recursive tools on the agent folder, and names built from variables next to it (`cat agent/${f}.json`) are refused in every mode. The shell check remains best effort and is documented as such.
- **Security:** `path` rules in `permissions.json` match the resolved path. A `deny` or `ask` rule now also covers `./x`, `d/../x`, `//`-doubled paths and symlinks, resolved against the session's working folder; an `allow` rule no longer covers paths containing `..` or symlinks that lead outside it. `command` rules are documented as plain globs that are not a security boundary.
- **Security:** a session can no longer rewrite, resume or run a scheduled job that runs with more freedom than the session itself.
- **Fixed:** `PostToolUse` hooks did not run when the model made two or more tool calls in one turn. A hook that started a background process no longer hangs the session or the status line, and absurdly large hook timeouts no longer panic.
- **Fixed:** the trigger server could be held open by clients that send a request slowly; each request now has an overall deadline, and a panic can no longer leak a connection slot.
- **Fixed:** `typo cron` no longer overwrites a job list or crontab it could not read; a long job no longer delays other jobs under launchd; and 9:00 jobs stay at 9:00 across daylight saving changes.
- **Fixed:** an unrecognized `autoUpdate` value now means "notify" instead of "install".

## 0.1.3

- **Changed:** code blocks no longer show a language label or a side bar. They sit on a tinted band, so copying one gives exactly the code.
- **Added:** auto-update. An interactive Typo checks for a newer release at most every 12 hours and installs it where it owns the installation (the install script's layout, or a plain copy of the program); Homebrew, npm and Cargo installs get a notice with the upgrade command. `/reload` switches an open session to the new program. Control it with `autoUpdate` in settings.json or `TYPO_AUTO_UPDATE` (`off`, `notify`, `install`). `typo update --self` now also updates a plain copy.
- **Added:** `typo secret`, a private vault for tokens and passwords (`set` with a hidden prompt, `--stdin` or `--clipboard`; `list`, `rm`, `get`, `run`). `${NAME}` in `mcp.json`, `models.json` and `auth.json` templates falls back to the vault, the agent cannot read the vault, and the system prompt tells it never to ask for a secret in chat.
- **Added:** `typo guide [topic]`, Typo's own documentation built into the binary, and a pointer to it in the system prompt.
- **Added:** development hot-reload. With `TYPO_DEV_RELOAD=1`, a rebuilt executable is switched to automatically once the prompt is empty and no turn is running, keeping the session.

## 0.1.2

- **Changed:** `/reload` now also switches to a newer typo build, keeping the session and running subagents: a rebuilt or reinstalled file at the running path, a newer managed release, or a newer `typo` on `PATH`. Development builds and older releases are never switched to. `/reload-app` still forces a restart.
- **Changed:** cleaner terminal rendering. Code blocks show a language label and a side bar instead of raw backticks, headings drop their `#` marks, and table borders use the theme's border color. Tools without a dedicated renderer (MCP and extension tools) show one header line and a one-line result; Ctrl+O expands the output. Commands run with `!` get their own block with the output indented, collapsed to the last 10 lines. The editor border and text change color while the prompt starts with `!`.
- **Changed:** the website is now a two-column documentation site with a measured memory, startup and size comparison against Pi and OpenCode, and pages on running many agents and the project vision.

## 0.1.1

- **Changed:** ACP sessions now start in `ask` permission mode unless you configured one, so editors are asked before writes and shell commands. Set `"permissionMode": "unrestricted"` to keep the earlier behavior.
- **Install:** `typo-code` packaging for npm and crates.io. The npm package installs the native release build. See `packaging/registries.md`.
- **Added:** project website and documentation pages (`site/`), published with GitHub Pages.

## 0.1.0

- **Fix:** print mode exits successfully again when an extension replaces a failed turn with its own message.
- **Install:** prebuilt archives on GitHub Releases, `install.sh` / `install.ps1`, and `brew install TheFreeIntelligenceCompany/tap/typo-code`. The package is named `typo-code`; the command is `typo`.

Typo is an independent, `tokio`-free, memory-safe (`#![forbid(unsafe_code)]`) Rust coding-agent harness targeting Pi 1.0.0 parity plus native multi-harness, decision-model, permission, and server capabilities.

- **Core harness & Pi 1.0.0 parity:** Terminal TUI (regular & fullscreen with responsive padding), `--mode text|json|rpc`, Pi v3 branching JSONL sessions, HTML export, and full JS/TS extension + Code Mode compatibility.
- **Permissions & System-1 decision models:** 3-layer tool permission engine (`unrestricted`, `ask`, `auto`, `read-only`) with deterministic rules + fail-closed System-1 classifier auto-approve; first-class `classify` tool and `typo classify` batch JSONL CLI.
- **Autonomous workflows:** Session `todo` checklist (`/todo`), verified `/goal [--max N]` completion loop, `/loop` + `cron_create`/`cron_list`/`cron_update`/`cron_delete` scheduler, live authenticated `/model refresh` (`typo update --models`), and per-response `tok/s · duration · local datetime` stats.
- **Inbound ACP & MCP servers:** `typo acp` / `--mode acp` (ACP `protocolVersion: 1` with `configOptions`, `resource_link`, streaming `session/update`, inline `mcpServers`, and bidirectional `session/request_permission`) and `typo mcp serve` (general-purpose stdio MCP `2025-11-25` server with `typo_prompt`, `typo_classify`, `typo_todo`, `typo_sessions`, `typo_models`, workspace tools, resources/templates, prompts, logging, and completions).
- **Model-aware context budgets & transport reliability:** Unified `contextBudget` resolver scaling safely for 16K–32K local endpoints, complete outbound request measurement & task-aware tool preview budgeting, summarization fit checks, `exceed_context_size_error` bounded recovery, `shellToolTimeoutSeconds`, and private temp-file request bodies for large `curl` 7.x payloads.
- **Reproducible CI worker-density evaluation:** 5-harness historical repair benchmark (`benchmarks/ci_repairs/`, `docs/evaluation/`).

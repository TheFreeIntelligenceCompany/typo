# Typo (`pi-port`) Changelog

## Unreleased

- **A full disk or a file size limit no longer ends the run when a large request cannot be saved to its temporary file.** The request is sent without the file, so the model sees the failed write and the run goes on.
- **A terminal command such as `/undo` or `/new` sent over RPC, ACP or `typo mcp serve` is refused** with an error, naming the RPC command for the job where there is one, instead of going to the model as a message.
- **RPC says why an accepted prompt failed** (for example the session could not be saved, or the extension host exited) with an assistant message before `agent_settled`.
- **ACP permission requests name the real tool call, and `session/load` replays the whole conversation with its tool calls,** also for a session that is already open.
- **`typo mcp serve` takes `session_id` or `sessionId` and refuses an id that is unknown or not a valid session id,** instead of starting a new conversation or writing outside the sessions folder.
- **A failing `tool_result` extension hook is sent to RPC clients** as `extension_error`.
- **Clearer errors:** `switch_session` names the file, a wrong `images` value on a prompt is refused, and a stopped MCP server is named with its last stderr line.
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

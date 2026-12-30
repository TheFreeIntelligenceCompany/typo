# Permissions

A new install asks once in the terminal: `Ask me first` (`ask`) or `Run freely` (`unrestricted`). Esc asks before changes for that run and asks the question again next start.

Modes (`permissionMode` in `settings.json`, or `mode` in `~/.typo/agent/permissions.json`):
- `unrestricted` (Run freely): run everything that no `deny` rule covers; `ask` rules do not apply
- `ask` (Ask me first): ask before writes, shell commands and other changes; Typo may answer routine questions from its own agents for you (`typo guide subagents`)
- `auto` (Ask when risky): allow what a classifier calls safe, ask otherwise; with no classifier connected (`typo classify --list`), it asks each time
- `read-only` (Look only): refuse anything that changes state; adds `grep`, `find` and `ls` to look around, unless you chose the tools

If `settings.json` cannot be read, is not a JSON object, or its `permissionMode` is not text, Typo asks before every change until it is fixed, unless `--permission-mode` was given. If `permissions.json` cannot be understood, every tool is refused until it is fixed; Typo says so at start. A misspelled key blocks nothing, but Typo names the rule or list it ignored, or that covers more than it says, at start, on `/permissions reload` and in `/permissions status`.

In a session, `/panel permissions` changes the mode, lists the rules, and takes back a tool you allowed for the session (`/permissions forget <tool>`). "Allow all file changes until you exit" also covers agents started after you choose it; agents already running keep asking. That choice does not cover Typo's own `settings.json`, `permissions.json`, `mcp.json` and `trust.json`, or the project's `.pi` copies: changing those is still asked about.

`permissions.json` can hold `allow`, `ask` and `deny` rules. A project's `.pi/permissions.json` can only tighten what the global file allows. `ask` and `deny` rules match a tool's name in any case (`Bash` is `bash`); `allow` rules need the exact name. When an `ask` rule raises the question, it offers only `Allow once` and `Deny`, because the rule asks again next time.

A rule's `path` is matched after the path is resolved (relative to the working folder, `..` collapsed, symlinks followed), so `deny` covers `./x`, `d/../x`, symlinks to `x` (dangling ones too) and the alternate spellings `read` falls back to. An `allow` path rule (even a bare `*`) never covers a path containing `..`, a symlink that leads outside it, or a symlinked folder's target by its direct path. `command` rules are plain text globs and are easy to get around (`/bin/rm` instead of `rm`); they are not a security boundary.

A `deny` or `ask` rule for `read` covers every Typo tool that opens the file and passes on its content: `share_document`, `look_at_image`, `image_to_svg`, `preview_media`, `preview_3d_model`, `capture_screenshot`, `create_video`, `agent_drive_save`, `mobile_device` and the files `create_website` would publish. With a `path` it also covers `edit` and `grep`; a `grep` over a folder leaves such files out of its results. An `allow` rule for `read` allows only `read`. A `read` rule does not stop shell commands such as `cat`: add a rule for `bash`, or use a mode that asks.

A `deny` rule for `read` also stops files you name yourself: `typo @file` names the rule and sends nothing, and `/doc` shows the file only to you (the model cannot read it, and comments on it are not sent). With an `ask` rule, naming the file with `@file` or commenting on it is your yes for that time; when the model reads the open document by itself, you are asked.

A `deny` or `ask` rule for `write` or `edit` with a `path` covers every Typo tool that saves a file there: `agent_drive_get`, `create_artifact`, `generate_image`, `image_to_svg`, `create_video`, `resume_video`, `capture_screenshot`, `mobile_device`, `save_capability` and `workflow` (`save`). Pictures, videos and screenshots get a random name ending, so name their folder (`images/**`). Without a `path`, a `write` rule covers `write`, `agent_drive_get`, `create_artifact`, `save_capability` and `workflow` (`save`).

In `ask`, `auto` and `read-only` a hard safety floor always applies: no destructive `rm` on root or home, no piping a download into a shell, no raw disk writes, and no access to credential files (`auth.json`, `secrets.json`), `typo secret get`, or `typo auth print-api-key`, `print-bearer-token` and `check --credentials`. Those commands, and access to `auth.json` and `secrets.json` (and their symlink targets and hard links), are refused in `unrestricted` mode too. `grep` leaves those two files out of its results. SSH private keys (`.ssh/id_*`) are refused only to Typo's file tools such as `read` and `edit`: a shell command that you allow, such as `cat ~/.ssh/id_ed25519`, can read them, so add a `deny` rule for `bash` or allow commands one at a time. For shell commands the check is best effort: it follows quoting, relative paths, `cd`, symlinks, globs and brace lists, but a command that builds the path at run time (a script, `eval`, an interpreter, a variable set earlier) can get past it, and a very large command is refused only if it mentions credentials.

Sessions started by an editor over ACP begin in `ask` unless you configured a mode.

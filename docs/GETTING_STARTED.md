# Getting Started with Typo

Typo is a standalone Rust coding-agent CLI and RPC harness originally ported from [Pi 1.0.0](https://github.com/earendil-works/pi/tree/v1.0.0).

## 1. Install or Build

### Prebuilt Installers (Recommended)

- **macOS & Linux** (installs managed `releases-v1` layout with built-in `typo update --self`):
  ```sh
  curl -fsSL https://raw.githubusercontent.com/TheFreeIntelligenceCompany/typo/main/install.sh | sh
  ```
- **Windows (PowerShell)**:
  ```powershell
  irm https://raw.githubusercontent.com/TheFreeIntelligenceCompany/typo/main/install.ps1 | iex
  ```
- **Homebrew**:
  ```sh
  brew install TheFreeIntelligenceCompany/tap/free-typo-code
  ```
- **npm** (downloads the prebuilt program): `npm i -g free-typo-code`
- **Cargo** (from a source checkout): `cargo install --locked --path .`

The package is named `free-typo-code`; the command is `typo`. There is no prebuilt Intel macOS binary yet. The `find` tool needs a recent `fd`: Ubuntu 22.04 ships 8.3, which is too old, so install a newer release or remove the distro package and let Typo download one.

### Build from Source

Requires **Rust 1.89+** and **`curl`** on `PATH`.

```sh
# Build an optimized release binary at target/release/typo
cargo build --locked --release

# Or install onto your PATH
cargo install --locked --path .
```

Verify the install:

```sh
typo --version
typo --help
```

## 2. Choose an account and theme

On the first ordinary interactive launch, Typo asks how to start. Choose **Free models with FreePi** or **My own account or API key**. FreePi may use conversations for training. After you pick a theme, Typo opens the sign-in for your choice. **Esc** skips the question and Typo asks again next time. **Ctrl+C** on any of the first-start questions leaves Typo and saves no answer to it.

**My own account or API key** skips automatic FreePi selection and opens the provider list. Use `/login` later to connect another provider or `/model` to choose one you already have. To find a provider, type its name: hyphens, dots, spaces and one wrong letter do not matter. An existing personal default works with Free Mode at startup enabled. You can change the preference in `/settings` and use `/free` to switch just the current session. Signing in to Freepi with `/login` also [adds web search to any model](FREEPI.md#web-search-with-any-model).

On your first interactive fullscreen launch, Typo displays a live-preview theme picker (defaulting to **Obsidian**: full-screen pure black `#000000` with crisp warm off-white text and cyan accents):

- **Obsidian** *(default)* — Pure black canvas with off-white text & electric cyan accents
- **Ember** — Deep espresso dark canvas with warm cream text & amber accents
- **Nord** — Cool polar night slate with frost white text & glacier blue accents
- **Paper** — Clean warm off-white daylight canvas with charcoal ink & cobalt accents
- **Dark** and **Light** (`dark`, `light`) — The classic palettes
- **System** — Inherit your terminal's native background and color palette
- **Freepi** and **Freepi day** (`freepi`, `freepi-day`) — Night or white with blue accents, and a bot for each subagent

Switch themes anytime inside the TUI with `/theme` (or `/theme obsidian`, `/theme ember`, `/theme nord`, `/theme paper`, `/theme freepi`, `/theme freepi-day`, `/theme dark`, `/theme light`, `/theme system`). The automatic choice saves a light/dark pair such as `"paper/obsidian"`. A custom theme file that does not load is named in a warning at start.

### Adding or repairing a provider

Open `/login` and pick a provider. FreePi and OpenRouter come first, then other popular providers, then more than 100 others in alphabetical order. Typing searches by name, address or another name people use (`gemini`, `grok`, `claude`, `chatgpt`, `kimi`). A provider reads `connected` once it has answered, and `key saved, not checked` until then. **Ollama**, **LM Studio**, **vLLM**, **llama.cpp** and **Jan** are in the list too, marked `this computer`. Choose **+ Add a provider by address** for anything else. **Esc** always goes back one screen, and your search is still there. If you send a message before anything is connected, Typo opens this list and keeps your message in the box.

1. Paste the address as the provider's documentation gives it, or type a name such as Groq or Ollama. Typo finds the `/v1` model list by itself and uses the Anthropic format for addresses such as `https://api.example.com/anthropic` or `…/v1/messages`. The address of a provider Typo already supports opens that provider's own sign-in. After a misspelled name or address, **Enter** takes the correction Typo suggests.
   Typo tries an unfamiliar address before it asks for a key, so a typing mistake or a web page shows up at once and never receives your key.
2. Paste your API key. For well-known providers the screen says where to make one, and Typo notices a key that belongs to another provider. Typo masks it and accepts plain keys, Bearer headers and environment assignments. Servers on your computer or network are asked for a key only if they require one. **Tab** opens the address, name and API format options.
3. Pick a model to use it now. The first provider you connect also becomes your default; connecting another never changes what Typo starts with (press Ctrl+S in `/model` to change that). If the provider does not list its models, choose **Add a model by its ID**. If a local server is not running, Typo says how to start it and tries again when you are ready.

Typo tries every key with the provider before saving it, and a rejected key brings you back to the same field. When the server does not answer, you choose whether to save the key unchecked (providers with their own key screen save it and say it is unchecked). You can also paste an address straight into the `/login` search.

`/provider` shows what you connected and how much is left on each subscription, and the balance of OpenRouter and DeepSeek, laid out like `/panel`. **C** connects another. Pick one to choose a model, reload its model list, replace its key, add more keys, open **Provider options** (name, address, API format), or remove it. A corrected address keeps the provider's API format unless the address names another one, such as `…/v1/messages`. If the new address is another server, or changes from `https` to `http`, Typo asks before it sends your saved key, or the custom `headers` set for it in `models.json`, there. `/provider key fireworks`, `/provider models fireworks` and `/provider remove fireworks` go straight there. In `/model`, type to search the selected provider and use the left and right arrows to switch providers.

For Claude, `/login claude` asks whether to use an Anthropic API key or your [Claude subscription](#chat-with-claude-on-your-subscription).

Pasting into a searchable list adds the text to its search with line breaks removed. A paste never selects or changes anything by itself.

For account sign-in, use `/login codex` or `/login chatgpt`. **Tab** copies the full browser link. Leave Typo open while you finish in the browser. For ChatGPT, if the browser cannot return to Typo, paste the entire address from the browser's final redirect and press **Enter**. A blank or invalid entry keeps the prompt open. **Esc** cancels it.

See [Provider setup and credential storage](CONFIGURATION.md#provider-setup-and-credential-storage) for API formats, offline setup and key storage.

### Chat with Claude on your subscription

Install [Claude Code](https://code.claude.com) and sign in once:

```sh
npm i -g @anthropic-ai/claude-code
```

```sh
claude auth login
```

Then choose a Claude Code model in `/model` (`Shift+Tab` there sets its thinking level), or start with it:

```sh
typo --model claude-code/opus
```

Claude works in Typo like any other model: Typo's prompt, tools, permissions, skills, agents and `/undo` stay the same, and the footer reads `Claude subscription` instead of an amount, with how much of your 5-hour and weekly limits is left (`Claude API key` or `Claude cloud account` when Claude Code is signed in that way). Typo starts `claude` only when it is installed and you have chosen a Claude Code model: to send your message, or, while `/provider` is open, to read how much of your limits is left; it never picks Claude Code by itself. See [Claude Code as a model](CONFIGURATION.md#claude-code-as-a-model).

To add a second Claude account, such as a work one, open Claude on `/provider` and choose **Add another account**. Pick a Claude Code folder you already have (`~/.claude-work`), or **Sign in to a new one**: Typo opens `claude auth login` for it. Each account then has its own row, and **Use this account** switches from your next message. Codex accounts (`/login openai-codex`) work the same way; **Sign in to ChatGPT** holds one account. See [Several accounts](CONFIGURATION.md#several-accounts).

## 3. Configure a Model Provider via CLI / Environment

Typo supports API keys, OAuth subscriptions, and custom endpoints:

| Provider | Environment Variable | Example Model Flag |
|---|---|---|
| OpenRouter | `OPENROUTER_API_KEY` | `--provider openrouter --model openai/gpt-4o-mini` |
| OpenAI | `OPENAI_API_KEY` | `--model openai/gpt-5.5` |
| Anthropic | `ANTHROPIC_API_KEY` | `--model anthropic/claude-opus-4-8` |
| Google Gemini | `GEMINI_API_KEY` | `--model google/gemini-3.1-pro-preview` |
| Mistral | `MISTRAL_API_KEY` | `--model mistral/devstral-medium-latest` |
| Azure OpenAI | `AZURE_OPENAI_API_KEY` + `AZURE_OPENAI_RESOURCE_NAME` | `--model azure-openai-responses/gpt-5.4` |
| Amazon Bedrock | `AWS_REGION` + `AWS_BEARER_TOKEN_BEDROCK` or AWS creds | `--model amazon-bedrock/us.anthropic.claude-opus-4-6-v1` |
| Cloudflare | `CLOUDFLARE_API_KEY` + `CLOUDFLARE_ACCOUNT_ID` | `--list-models cloudflare` |

Check which models are ready for your current credentials:

```sh
typo --list-models
typo auth check --provider openai --json
```

For interactive subscription/OAuth sign-in (OpenAI ChatGPT/Codex, GitHub Copilot, Kimi, OpenRouter, Meta, xAI, Radius), start `typo` and run `/login`. Anthropic takes an API key (`/login anthropic`). Claude subscriptions work through [Claude Code](#chat-with-claude-on-your-subscription): run `claude auth login`, then choose a Claude Code model with `/model`.

In Typo, `/login` → FreePi shows the sign-in link, the code to confirm and how long it has waited. **Tab** copies the link, which is also clickable, and you can select it with the mouse. Esc or Ctrl+C cancels the wait. After signing in, if the active model belongs to another provider and was picked automatically (a saved default or an env key such as a stale `ANTHROPIC_API_KEY`), Typo asks the same privacy question as `/model` (continue on FreePi, start fresh, or cancel) and then switches to FreePi's default model. A default you already have stays; FreePi becomes `defaultProvider`/`defaultModel` only when you had none. A model chosen with `--model`, `--provider` or `--models` is kept. Signing into a personal provider while FreePi is active selects its available default model unless the command line pinned a model.

For custom OpenAI-compatible servers (vLLM, llama.cpp, Ollama, Morph, LiteLLM, etc.), see [Configuration Reference](CONFIGURATION.md#custom-providers-modelsjson).

## 4. Running Typo

### Interactive TUI (default)

```sh
typo
```

- Uses fullscreen alternate-screen mode by default (`--tui-mode regular` stays inline in your shell).
- **Mid-turn controls:** Keep typing while the model streams — press `Enter` to steer mid-turn (read after the current step, so after any agents it is waiting for; the reply then covers their results too), `Alt+Enter` to queue a follow-up, `Esc` to abort the active turn (while agents run, press it twice; what you queued comes back or is named, and none of it runs, also while Typo is retrying), or `Ctrl+C` twice to exit. After a failed reply nothing that waited is sent or run either: messages go back in the box; commands, `!` lines and further prompts from the command line are named, and `↑` finds them. A message entered after a waiting command or `!` line waits behind it: everything goes in the order you entered it. In FreePi mode, Typo checks queued messages for credit use before sending. Declined messages return to the editor when the turn ends.
- **Cancelling a command:** `Esc` or `Ctrl+C` stops a running `/compact`, automatic or idle compaction, `/workflow run` or `resume`, or `/journal now`. A stopped `/journal now` saves nothing. While Typo compacts on its own, the working line says `Compacting context · Esc to stop`, and a notice says how it ended. During `/compact` and `/workflow run` or `resume` the message box works as during a reply: what you type is shown, a message you enter waits until the command ends, and `/panel` opens. A slash command or `!` line entered during a reply or a command waits above the message box and `Alt+Up` brings the last one back. Stopping puts waiting messages back in the box, unsent, and no waiting command or `!` line runs: a single one goes back to an empty box, otherwise they are named and `↑` finds them. While a workflow's agents run, press `Esc` or `Ctrl+C` twice. During any other command, what you type appears when it ends; if you stop it, nothing you typed is sent. `/journal now`, `/reload` and changing sessions (`/new`, `/resume`, `/fork`, `/clone`, `/import`) show a working line when they take a while. `Esc` ends the wait. The session then changes without waiting for hooks, extensions or MCP servers, and `/reload` leaves everything as it was, or, when all is loaded, goes on without waiting for your extensions to start. Typo says what did not run or load. Long lists of waiting messages show the first few and how many more wait.
- **While a turn runs:** a working line shows the elapsed time and the stop key from the moment you send a message. With no model connected, your message stays in the editor. `Tab` on an empty prompt does nothing, and `.git` is completed only if you type it.
- **Editor shortcuts:** `Ctrl+J` or `Shift+Enter` or `\`+`Enter` for newline, `Ctrl+G` for external `$EDITOR`, `Ctrl+L` model picker, `Ctrl+P` cycle models, `Shift+Tab` cycle thinking level (remembered for the model), `Ctrl+O` toggle expanded tool output (closed, repeated calls of one tool share a row such as `Read 4 times`), `Ctrl+U`/`Ctrl+K`/`Ctrl+Y`/`Alt+Y` kill ring, `Ctrl+-` undo.
- **Quick shell commands:** Prefix with `!` to run a shell command and include its output in context, or `!!` to run it without adding it to context. Its output streams inside the conversation and Esc stops it. Nobody can type into the command: one that asks for a password, or opens a full-screen editor or viewer, is stopped and says why (for `git commit`, give the message with `-m`; an editor with its own window, such as `code --wait`, works). Progress that rewrites its line shows as one line and does not count towards the limits below. Entered during a reply, the command waits above the message box, runs when the reply ends, after what you entered before it, and is never sent to the model as a message. `Alt+Up` brings it back to an empty message box; `Esc` stops the reply and the command does not run. The conversation keeps the last 2,000 lines or 50 KB of long output; when Typo cuts it, it names a file with all of it. Neither needs a connected provider. Only a line typed into Typo runs as a shell command: a prompt given on the command line (`typo '!ls'`) is sent to the model as text.
- **Undo:** Typo saves a checkpoint of your files before each message you send, with every provider. It is made while the request is on its way and finished before a tool, hook or `!` command runs. The folder does not have to be a Git project. Undo needs your trust in the folder. After `/trust` it works from your next message, with no restart. If the folder is renamed or deleted while Typo is open, file tools and checkpoints refuse instead of recreating it. `/undo list` shows them, each with the number of files restoring it would change, and `/undo N` lets you review a restore. The question names every file it will restore or remove, including files you edited yourself since. You can restore all of them or, with a few, restore or remove one file alone. `/undo back` takes the last restore back. While it reads and restores files, the working line says how many are done. Esc stops it; files already restored are put back, so nothing has changed. A file you or another program edited meanwhile keeps that edit, and Typo names it. Keys pressed meanwhile do nothing else. What earlier restores replaced stays in the list too: `/undo back 2` goes back before the restore before that. If Typo is killed or the power fails during a restore, the next start in that folder and the next `/undo` say so, and `/undo back` puts every file and folder back as it was before that restore, also from a new session. If something stands in the way of a file, Typo names it and offers `/undo back` again until all are back. A copy that a restore could not remove, because another program has it open, is named and removed at a later start or `/undo`. On a disk that cannot lock files, Typo keeps the lock that allows one restore at a time on your own computer; Typo on another computer does not see it. You can also choose to keep the files as they are. Checkpoints stay on your computer. In a Git project they are in the repository's Git data under `refs/freepi/checkpoints`; start Typo in the project's top folder. In any other folder Typo keeps private copies under `checkpoints/` in its agent directory and adds nothing to your folder. There it also leaves out `node_modules`, `target`, `.venv`, `venv`, `__pycache__`, `.cache`, `.next` and `dist`, does not look inside Git projects further down, keeps checkpoints for 30 days, and does not save your home folder or anything above it. `/undo` names what it does not cover. In a Git project it saves nothing inside submodules, checked out or not, and `/undo` names each one. Undo needs Git installed either way. After an undo, Typo tells the model which files changed, so it reads them again. `/undo` puts every file it can restore back, or changes nothing. Where a folder that holds something, or a file, now stands in a saved file's place, `/undo` leaves it, names it and restores the rest; only empty folders are removed. A removed file that not everyone could read gets its permissions back. Files are put back byte for byte, also where Git converts line endings. Where Git converts a great many files, reading them takes more than one message; until then `/undo` names the ones it has not saved. A file you may not read, a file with a backslash in its name, a link that points at itself, and anything inside a folder that has since become a link, is left alone and named. Checkpoints do not save ignored files, files whose names mark them as credentials (such as `.env` or `*.pem`), links, or changed files that look like they hold a secret. In source files an unquoted value such as `token = self.next_token()` is not treated as a secret. `/undo` never deletes or overwrites what it did not save, and names those files before you confirm. For a checkpoint made by an older Typo it cannot tell which files are new, so it deletes none. Files that your own Git settings ignore (`core.excludesFile`) are ignored here too. When a restore changes a `.gitignore`, new files that only the old rules ignored are left in place and named. A session keeps its newest 30 checkpoints and 30 recovery snapshots. A project is too large to save above 10,000 files, 512 MiB, or 256 MiB in one file. Typo says so once and does not try again until that file shrinks, you commit, or fewer files are changed. It treats a snapshot that twice takes over 2 seconds the same way.
- **What you are working on:** the line above the message box shows the conversation's name, or else your first message. `/name <name>` changes it.
- **Common slash commands:** `/model`, `/thinking`, `/settings`, `/session`, `/name`, `/tree`, `/fork`, `/clone`, `/compact`, `/export`, `/import`, `/resume`, `/mcp`, `/reload`, `/plan`, `/dream`, `/hotkeys`, `/copy`, `/quit`.
- In `/resume`, press `Ctrl+R` to rename the selected session. If the search would hide its new name, Typo clears the search so Enter still opens that session. To remove the name, clear the field and press Enter.
- **One session, one window at a time:** while Typo works in a session (a reply, a `!command` or a background agent), a second Typo opened on it says so and starts nothing there. Wait until the first is done, use `/new`, or start with `--fork` to go on in a copy. `/resume` also refuses to delete it until that work is done.
- **Stopped or cut-off replies:** when you stop a request, or a lost connection ends it after every retry, your next message tells the model so. A part reply you saw stays in the conversation when you resume it. If Typo was killed or crashed before the reply was saved, your next message in the terminal tells the model not to continue that request unless you ask.
- **Words that also work:** `/skills` opens the panel's Skills section, `/cost` and `/price` open `/usage`, `/shortcuts` and `/keys` show `/hotkeys`, and `/context` says how full the conversation is.
- **Spending limit:** none by default. **Spending limit per session** in `/settings` makes Typo pause and ask once a session has spent that much.
- **Mistyped commands:** Enter runs a completion only when you typed the start of its name or moved onto it with the arrows. Otherwise Typo asks `Did you mean /theme?` and runs nothing. If there is more on the line than the name (a message that starts with a path such as `/home is full`), the line stays in the box and a second **Enter** sends it as it is.
- **Exporting:** `/export` takes one file name, in quotes if it has spaces. It does not replace a file that is not an export of this session.
- **Attachments:** if an `@path` names no file, the message stays in the box; press Enter again to send it as plain text.
- **Quitting:** a message that is exactly `exit`, `quit`, `:q` or `bye` also leaves. With agents or background commands working, or with an edit in the document panel that `/doc save` has not written, leaving asks once, also with `Ctrl+D`; during a reply, nothing stops until you enter `/quit` a second time. Pressing `Ctrl+C` twice quickly exits at once, unless such an edit would be lost: then it asks too, and `Ctrl+C` again leaves. Closing the terminal never asks. `/exit` or `/quit` clears the screen and shows the command that resumes the session. Earlier terminal output stays in the scrollback. Set `fullscreenExitOutput` to `transcript` to leave the conversation on screen instead.

In a FreePi session, ask for help with a specialized task or enter a [guide ID](FREEPI.md#skill-guides) directly. For example, `/skill:3d-cad check the dimensions of bracket.stl` loads the guide and passes along your request. A local skill with the same name takes priority. Both `/help` and `typo --help` show the command. In a terminal under 80 columns wide, the command-line help puts FreePi command descriptions on separate indented lines.

In a trusted FreePi session, use [`/dream`](FREEPI.md#reviewing-past-sessions) to review past work in the background. Check progress with `/dream status` and choose whether to apply or discard a proposal.

### Print Mode (`-p`)

Runs one or more prompts to completion, executes tool calls, and prints the final assistant reply:

```sh
typo -p --no-session "Count the Rust files in src/"

# Attach files directly with @file or pipe stdin
# (piped input is read to its end first; in a script without any, add < /dev/null)
git diff | typo -p --no-session @Cargo.toml "Review this diff"
```

`@file` takes text files and PNG, JPEG, GIF, WebP or BMP images. Any other binary file is refused, as is anything over 64 MiB, and a damaged image is reported instead of attached. A file that a `deny` rule for `read` covers is not sent; Typo names the rule.

### JSON Event Mode (`--mode json`)

Streams newline-delimited JSON events (`session`, `agent_start`, `turn_start`, `message_start`, `message_update`, `tool_execution_start`, `tool_execution_update`, `tool_execution_end`, `turn_end`, `agent_end`, `agent_settled`):

```sh
typo --mode json --no-session "Inspect Cargo.toml"
```

### Duplex RPC Mode (`--mode rpc`)

Keeps a persistent process open over stdin/stdout JSONL for programmatic control. See the [RPC & Embedding Guide](RPC_AND_EMBEDDING.md).

### In-Terminal Media Preview

Run a preview from the project directory. Local files stay on your machine. You can use this command without signing in or starting a chat.

```sh
typo preview docs/brand/icon-512.png
```

Inside Typo, use `/preview` with a project file. Quote names that contain spaces. These examples use filenames you can replace with your own.

| What you want to see | Interactive command |
| --- | --- |
| An image | `/preview "cover photo.png"` |
| A comparison of two to four images | `/preview before.png after.png` |
| Four frames from a video | `/preview clip.mp4` |
| A waveform and playback time | `/preview take.wav` |
| A shaded 3D model, its size and triangle count | `/preview part.obj` or `/preview part.stl` |

In fullscreen, drag a model to rotate it. From the keyboard, choose one direction, for example `/preview --left part.obj`. The other directions are `--right`, `--up` and `--down`. Run `/preview --play take.wav` to start or stop playback. Use `/preview --stop` to stop any active audio. Run `/preview --open clip.mp4` to watch the full video in your local player. SSH sessions can show previews but cannot launch a viewer or play sound.

Kitty and iTerm2 can display native images. Other truecolor terminals draw colored half blocks. Plain output includes a text summary. For video details, frames and compressed audio waveforms, put FFmpeg and FFprobe on your `PATH`. Typo decodes PCM and floating-point WAV files itself. See [media settings](CONFIGURATION.md#terminal-media-terminal-images) and [terminal rendering](terminal-image.md#local-media-cards).

In a FreePi chat, ask the agent to preview a file or create media. [FreePi in Typo](FREEPI.md#creating-and-inspecting-media) explains what gets saved, what uses an account and how to resume a video job.

## 5. Sessions & Branching

Sessions are saved as Pi v3-compatible JSONL trees under `~/.typo/agent/sessions/` (override with `--session-dir` or `TYPO_SESSION_DIR`).

```sh
# Continue the most recent session for this directory
typo -c

# Print the last assistant message without making a model request
typo -c -p

# Create or resume a named session
typo --session-id refactor-auth "Inspect src/auth_command.rs"

# Fork an existing session into a new branch
typo --fork refactor-auth "Try an alternative design"

# Export a session tree to a self-contained HTML viewer
typo --export path/to/session.jsonl report.html
```

## 6. Selecting Built-In Tools

Default tools: `read,bash,edit,write` (`powershell` on Windows).

```sh
# Add filesystem search tools (grep, find, ls)
typo -t read,write,edit,bash,grep,find,ls

# Read-only analysis mode
typo -t read,grep,find,ls -p "Trace how sessions are saved"

# Text-only (no tools)
typo --no-tools -p "Explain Rust lifetimes in 3 bullets"
```

### Delegate work within Typo

To plan before anything changes, type `/plan` and what you want to build. Typo looks at the project, replies with a short plan and builds it once you agree. If the model starts to write or edit a file before you said to build, Typo asks you first, in every permission mode. Only the plan itself, a `.md` or `.txt` file with the word "plan" in its name, needs no question. Shell commands and subagents follow the usual permission mode. The footer says `planning` until you say to build (for example `build it`, `build as planned` or just `build`), Typo itself edits or writes a file, or you leave with `/plan off` (`/plan cancel`, `/plan stop` or a bare `/plan` do the same). A file changed by a shell command or a subagent does not end it. Leaving sends nothing to the model and builds nothing. A change that was denied, failed or never ran, for example because Typo closed while it waited for your answer, does not count.

Ask Typo to run independent tasks in parallel or have one agent check another's answer. For a goal that needs both planning and review, run `/workflow run build goal="..."`, or ask for the [`build` workflow](FREEPI.md#subagent-delegation). Open `/panel agents` (or `/tasks`) to follow each agent: **Enter** shows its output, **PgUp** and **PgDn** or the mouse wheel scroll it, **M** sends it a message (a finished agent continues from where it stopped), **X** stops it and **Shift+X** stops all of them (both ask first). Press **Esc** twice to stop the turn and the group, including queued tasks.

### See and control everything in one place

Press **Ctrl+R** or type `/panel`. It works while Typo is answering, and your unsent message stays where it was. From a shell, `typo panel` starts a session with it open.

| Section | What it is for |
|---|---|
| **1 Now** | What needs you (a waiting question, an MCP server to sign in to), what is running (agents, background commands, a goal, the task list) and this session's changes, permission mode and cost |
| **2 Agents** | Follow, message or stop each agent. With none yet, **Enter** puts an example request in your prompt |
| **3 Changes** | The git branch, changed files with their diffs, and recent commits. **Space** stages a file and **C** commits what is staged, or everything if nothing is. If the commit fails, the message is still there next time |
| **4 Schedule** | `/loop` prompts of this session and `typo cron` jobs of this computer: pause, resume, delete, read the last run |
| **5 MCP** | Each server's state, tools and errors; sign in or out, reconnect, turn on or off |
| **6 Skills** | Read a skill (those named alike are grouped), put it in front of your message with **U**, and see why one was not loaded |
| **7 Permissions** | Choose what Typo may do without asking, read the rules, and take back a tool you allowed |
| **8 Usage** | Cost by model, tokens, messages, the session file, how much of your Claude and Codex subscription limits is used, and FreePi credits when you use FreePi. `/usage` opens it |

**/** searches the section you are in: type words in any order, move with the arrows, and press **Esc** to see everything again.

**N** asks Typo to do something new. In Schedule, for example, type `check the build every 30 minutes`; in MCP, say what to connect; in Skills or Agents, say what the new one should do. Typo does it in the chat, or as soon as the current reply ends.

**1**–**8** or **←** **→** change the section, **↑** **↓** move, **Enter** opens, and **Esc** goes back to the chat. The keys that work on the selected row are at the bottom. The mouse works too: click a tab, a row or a key, and scroll with the wheel. When Typo or an agent asks for approval while the panel is open, the question waits and the top right says so; press **A** to answer it. Changes to MCP servers or permissions made during a turn apply when it ends. `/panel mcp` opens a section directly.

### Write an extension

An extension adds tools, slash commands and checks on tool calls. It needs Node.js 24 or newer.

```sh
typo extension new hello
typo extension check hello
```

Start `typo` and type `/hello-hello`. [EXTENSIONS.md](EXTENSIONS.md) walks through the rest.

## 7. Use External Official Harnesses & Multi-Model Reviews

Typo can orchestrate locally installed official CLIs—**Claude Code**, **OpenAI Codex**, **OpenCode**, **Gemini CLI** (recommended with `GEMINI_API_KEY` / Vertex AI), and custom ACP agents—directly as subagents, bridged over Typo's authenticated Tree Bus (`typo mcp bus-bridge`) so different models collaborate and critique each other's work:

```sh
# Inspect installed official CLIs and auth status
typo harnesses list

# Inside Typo interactive mode: sign in or enable harnesses
/provider harnesses
```

Claude Code uses your Claude subscription when you have signed in with `claude auth login`. If the terminal has an `ANTHROPIC_API_KEY`, Claude Code uses that key instead. To use the subscription, run `unset ANTHROPIC_API_KEY` before you start Typo.

These agents get the same rights as your Typo session. Say "read-only" in your request to limit them.

You can combine them in `.pi/agents/*.md` personas (`harness: claude`, `harness: codex`, `harness: opencode`) or ask Typo directly:

```text
Spawn claude and codex subagents in parallel to do an adversarial review of src/bus.rs and coordinate their findings over typo_bus.
```

See [docs/architecture/multi-harness-bus-bridge.md](architecture/multi-harness-bus-bridge.md) for full setup, examples, and Terms of Service compliance boundaries (including why Google Antigravity `agy acp` is intentionally omitted).

## 8. Refresh Models, Track Goals/Loops, Classify Data & Set Permissions

- **Refresh entitled models live:** `/model refresh` (or `/model refresh chatgpt` / `typo update --models`) syncs your account's actual model list.
- **Idle compaction** saves a Markdown work log and shortens large conversations near a known cache expiry. To disable it, open `/settings` and turn off **Idle compaction**. [See how timing and retention work](CONFIGURATION.md#idle-compaction).
- **Response speed, live feedback & timestamps:** Completed responses show `✓ duration · tok/s · finish date/time` (truncated output-limit replies omit `✓`; toggle via `/settings` → `Show response stats`). During long waits, Typo shows the model's reasoning as it arrives (in regular mode up to 3 rolling lines above the message box; in full screen the whole text in the chat), shows live token counts (`↓tok`) per running subagent in `╭─ Agents`, displays rotating tips, and shows plain-English `bash` descriptions alongside the executed command.
- **Verified autonomous goals & recurring loops:** Start a checklist-verified run with `/goal <objective>`, inspect tasks with `/todo`, or schedule recurring in-session checks with `/loop 5m check git status and CI`.
- **Scripted System-1 decision models:** Pipe bulk lines or JSONL through `typo classify --questions '<json>'` or call the `classify` tool directly.
- **Tool safety layers:** On a new install Typo asks once how to work, `Ask me first` or `Run freely`. The other two modes are `Ask when risky` and `Look only`. Later, run `/permissions` to choose a mode from a list, or name it: `/permissions auto` (rules + System-1 classifier auto-approve), `/permissions ask`, `/permissions read-only`, or `/permissions unrestricted`.

## 9. Try the Offline Examples

You can test every major mode immediately without any API key using the bundled mock provider:

```sh
python3 examples/run_all.py
```

See [examples/README.md](../examples/README.md) for details on each example.

## 10. Try Typo on Game Boy Color

On an Apple silicon Mac, open the separately built [Typo Chromatic app](../examples/chromatic/README.md). Press **Start** to sign in with your phone. Press **A** to speak or **B** to type. Review the text and press **A** to read the credit notice. **Start** on **Send once** submits the prompt. Chat and dictation require the Mac app.

## Secrets

Store tokens and passwords with `typo secret set NAME` (hidden prompt, `--clipboard` or `--stdin`) instead of pasting them into a chat or a config file. See [CONFIGURATION.md](CONFIGURATION.md#secrets-typo-secret-and-typo-guide). `typo guide` prints Typo's built-in guide.

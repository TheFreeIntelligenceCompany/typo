# Extensions

An extension is a JavaScript or TypeScript file that adds to Typo: tools for the model, slash commands, checks on tool calls and more. It exports one function that receives the `pi` object. The API is the one from Pi 1.0.0, so Pi extensions run in Typo.

Extensions need [Node.js](https://nodejs.org) 24 or newer on `PATH`. Typo starts Node only when there is an extension to load.

## What an extension can do

| I want to... | Use |
|---|---|
| give the model a new tool | `pi.registerTool` |
| add a slash command | `pi.registerCommand` |
| add a keyboard shortcut | `pi.registerShortcut` |
| add a command line flag | `pi.registerFlag`, `pi.getFlag` |
| block or change a tool call | `pi.on("tool_call")` |
| change what a tool returned | `pi.on("tool_result")` |
| change or handle what the user typed | `pi.on("input")` |
| add text for the model before a turn | `pi.on("before_agent_start")` |
| change the messages sent to the model | `pi.on("context")` |
| ask the user something | `ctx.ui.select`, `confirm`, `input`, `editor` |
| show status, widgets, a header or a footer | `ctx.ui.setStatus`, `setWidget`, `setHeader`, `setFooter` |
| keep data with the session | `pi.appendEntry`, `ctx.sessionManager` |
| send a message to the agent | `pi.sendMessage`, `pi.sendUserMessage` |
| run a program | `pi.exec` |
| choose the model, thinking level or active tools | `pi.setModel`, `pi.setThinkingLevel`, `pi.setActiveTools` |
| add a model provider or an MCP server | `pi.registerProvider`, `pi.registerMcpServer` |
| replace compaction | `pi.on("session_before_compact")` |

## When to use something else

An extension is code you have to maintain. Use the smallest thing that does the job.

| You need | Use | Why |
|---|---|---|
| Instructions the agent follows for a kind of task | a skill: `SKILL.md` | Plain Markdown, no code. |
| A prompt you type often, such as `/standup` | a prompt template: a Markdown file in `~/.typo/agent/prompts/` or `.pi/prompts/` | Plain Markdown, no code. |
| A shell command that checks, logs or blocks at tool calls, prompts or the end of a run | a [hook](CONFIGURATION.md#hooks-hooks) | Any language, a few lines of settings. |
| Tools from a service that already has an MCP server | [`typo mcp add`](CONFIGURATION.md#mcp-servers-mcpjson) | Nothing to write. |
| A function that combines tools you already have | a [saved code-mode tool](CONFIGURATION.md#saved-code-mode-tools) | The agent can write it during a session, and it follows your permissions. |
| A tool with its own code, a command, a dialog, a change to the conversation, or a provider | an extension | Nothing else reaches these. |

## Your first extension in five minutes

1. Create it:

   ```sh
   typo extension new hello
   ```

   This writes `~/.typo/agent/extensions/hello/index.ts` with a tool named `hello_hello`, a command `/hello-hello` and a `tool_call` handler that blocks `git push --force`.

2. Check that it loads:

   ```sh
   typo extension check hello
   ```

   ```
   hello (user)
     /home/you/.typo/agent/extensions/hello/index.ts
     tools: hello_hello
     commands: /hello-hello
     events: tool_call
   ```

3. Start `typo` and type `/hello-hello`. It shows `Hello from hello`. Then ask `Use the hello_hello tool to greet Ada`.

4. Edit the file: change the text the command shows. Run `/reload`, then `/hello-hello` again.

`--project` puts the extension in `<project>/.pi/extensions/` so that it can be committed. An untrusted folder does not load it: check it with `typo extension check hello --approve`, and see [Project extensions and trust](#project-extensions-and-trust). The name takes ASCII letters, digits, `-` and `_`, up to 64 characters. `new` never overwrites.

## Where files live and what loads

| Where | Scope | Loads |
|---|---|---|
| `-e PATH` (repeatable) | this run | always |
| `<project>/.pi/extensions/` | project | in trusted projects |
| `extensions` in `<project>/.pi/settings.json` | project | in trusted projects |
| `~/.typo/agent/extensions/` | user | always |
| `extensions` in `~/.typo/agent/settings.json` | user | always |
| installed [packages](#sharing-an-extension) | package | user packages always, project packages in trusted projects |

`TYPO_AGENT_DIR` replaces `~/.typo/agent`.

In an `extensions/` folder Typo loads:

- each `.ts` or `.js` file,
- each folder with an `index.ts` or `index.js`,
- each folder whose `package.json` lists files in `pi.extensions`.

Other endings, such as `.mjs`, are not found in the folder. Load those with `-e` or name the file in settings.

The `extensions` setting is a list of files and folders. A relative path starts at the folder that holds that `settings.json`. Entries that start with `!`, `+` or `-` filter what was found; `typo config` turns resources on and off for you.

```json
{ "extensions": ["~/code/my-extension", "tools/check.mjs"] }
```

`-ne` (`--no-extensions`) skips the folders, the settings and packages. Files given with `-e` still load.

`/reload` reads the files again in a running session.

### Project extensions and trust

A project's extensions run code from that repository, so Typo asks before it trusts the folder. `/trust` saves a decision; restart Typo for it to take effect. `-a` (`--approve`) trusts the folder for one run and `-na` skips its files. With no one to ask, as in `-p`, an undecided folder is not trusted unless `defaultProjectTrust` says so. `typo extension list` says when it leaves project extensions out.

### Load order and name conflicts

Files load in this order: `-e`, then project settings and the project folder, then user settings and the user folder, then packages. Within a folder, names sort alphabetically.

| Two extensions register the same | Result |
|---|---|
| tool name | the first one wins, and the conflict is reported |
| flag name | the first one wins, and the conflict is reported |
| command name | both stay, as `/name:1` and `/name:2` |
| shortcut key | the last one wins |
| message or entry renderer | the first one wins |

A tool with the name of a built-in tool, such as `read`, replaces the built-in one.

## The API

The file's default export is a function. It may be `async`; Typo waits for it.

```ts
export default function (pi) { /* register things here */ }
```

You can import Node's built-ins (`node:fs`), relative files, packages in your extension's own `node_modules`, and these without installing anything: `typebox`, `@sinclair/typebox`, `@earendil-works/pi-coding-agent`, `@earendil-works/pi-tui`, `@earendil-works/pi-ai`, `@earendil-works/pi-agent-core` (and the older `@mariozechner/` names). TypeScript types are removed when the file loads; nothing checks them. `enum` works too, but Node prints a warning about it.

While the file is loading you can register things. Calls that act on the session, such as `sendMessage`, `appendEntry` or `setThinkingLevel`, work only inside handlers.

### `pi.registerTool(definition)`

| Field | Meaning |
|---|---|
| `name`, `label`, `description` | what the model calls it, its title on screen, what it does |
| `parameters` | required: a TypeBox or JSON Schema object. Arguments are validated first. |
| `execute(toolCallId, params, signal, onUpdate, ctx)` | returns the result |
| `promptSnippet`, `promptGuidelines` | a line for the system prompt's tool list, and rules to add |
| `exposure` | `"direct"` (default), `"codemode"` (only in code-mode scripts), `"deferred"` (found through tool search) or `"model-only"` |
| `defaultActive` | `false` registers the tool without turning it on |
| `executionMode` | `"sequential"` stops two calls from running at once |
| `renderCall`, `renderResult` | draw the call and result in the terminal |
| `prepareArguments`, `outputSchema` | adjust arguments before validation; describe the structured result |

`execute` returns `{ content: [...], details }`. `content` is required and holds `{type:"text", text}` or image blocks. `details` is kept in the session for your renderer; the model does not see it. `isError: true` marks a failure, and so does throwing. `structuredContent` and `usage` are optional.

`signal` is aborted when the user stops the turn; pass it on to what you start. `onUpdate(partialResult)` shows progress.

A tool whose `description` is not a string, or whose `parameters` cannot be turned into JSON (a `BigInt`, a circle), is refused.

### `pi.registerCommand(name, definition)`

`{ description, handler: async (args, ctx) => {}, getArgumentCompletions?(prefix) }`. `args` is the text after the name. `getArgumentCompletions` returns `[{ value, label, description }]` or nothing. Do not take the name of a built-in command.

### Shortcuts, flags and renderers

| Method | Meaning |
|---|---|
| `pi.registerShortcut(key, {description, handler(ctx)})` | run `handler` when the key is pressed in the terminal |
| `pi.registerFlag(name, {type, description, default})` | `type` is `"boolean"` or `"string"`; adds `--name` |
| `pi.getFlag(name)` | the value of a flag this extension registered |
| `pi.registerMessageRenderer(customType, (message, {expanded, outputPad}, theme) => component)` | draw your custom messages |
| `pi.registerEntryRenderer(customType, (entry, {expanded}, theme) => component)` | draw your custom entries |
| `pi.registerMarkdownTransformer((markdown, context) => markdown)` | change Markdown before it is shown |

### Session and agent

| Method | Meaning |
|---|---|
| `pi.sendMessage({customType, content, display, details}, {deliverAs, triggerTurn})` | add a custom message the model sees. `deliverAs`: `"steer"`, `"followUp"` or `"nextTurn"`. `triggerTurn: true` starts a turn. |
| `pi.sendUserMessage(content, {deliverAs, expandPromptTemplates})` | send a prompt as the user. While the agent works, `deliverAs` must be `"steer"` or `"followUp"`; without it the message is dropped. |
| `pi.appendEntry(customType, data)` | save data in the session; the model does not see it. Throws if the data cannot be turned into JSON. |
| `pi.setSessionName(name)`, `pi.getSessionName()` | the session's title |
| `pi.setLabel(entryId, label)` | label an entry, as shown in `/tree` |
| `pi.exec(command, args, {cwd, signal, timeout})` | run a program without a shell; returns `{stdout, stderr, code, killed}`. `timeout` is in milliseconds; there is none by default. A program still running when Typo quits is ended. |
| `pi.getActiveTools()`, `pi.setActiveTools(names)`, `pi.getAllTools()` | tool selection |
| `pi.getCommands()` | extension commands, prompt templates and skills |
| `pi.setModel(model)` | returns `false` when the model cannot be used |
| `pi.getThinkingLevel()`, `pi.setThinkingLevel(level)` | thinking level |
| `pi.getSettings()` | a copy of the settings |
| `pi.events.emit(channel, data)`, `pi.events.on(channel, handler)` | messages between extensions |

### Providers and MCP servers

| Method | Meaning |
|---|---|
| `pi.registerProvider(name, config)` or `pi.registerProvider(provider)` | add or change a model provider. `config` has `baseUrl`, `apiKey`, `api` (such as `"openai-completions"`), `headers` and `models`; a model has `id`, `name`, `contextWindow`, `maxTokens`, `input`, `reasoning` and `cost`, as in `models.json` |
| `pi.unregisterProvider(name)` | remove it |
| `pi.registerVirtualModel(definition)`, `pi.unregisterVirtualModel(provider, id)` | a model whose `route` picks the real model for each request. `definition` is `{provider, id, name, contextWindow, maxTokens, route(request, ctx)}`; `route` returns `{model: {provider, id}, thinkingLevel}` |
| `pi.registerMcpServer(name, config)` | `config` has `command` (stdio) or `url` (HTTP), as in `mcp.json` |
| `pi.unregisterMcpServer(name)`, `pi.getMcpServers()` | remove or list extension servers |

### Events

`pi.on(name, async (event, ctx) => result)` returns a function that removes the handler. Handlers run in load order, one after another. Returning nothing changes nothing.

#### Tools

| Event | When | Fields | Return |
|---|---|---|---|
| `tool_call` | before a tool runs | `toolName`, `toolCallId`, `input`, `parentToolCallId` for nested calls | `{block: true, reason, terminate}` stops the call. Changing `event.input` changes the arguments; the permission rules are applied again to the new ones. |
| `tool_result` | after a tool ran | those, plus `content`, `details`, `structuredContent`, `isError`, `usage` | any of `content`, `details`, `structuredContent`, `isError`, `usage` to replace it |
| `tool_execution_start` | a call starts | `toolName`, `toolCallId`, `args` | none |
| `tool_execution_update` | a tool reports progress | `toolName`, `toolCallId`, `args`, `partialResult` | none |
| `tool_execution_end` | a call ends | `toolName`, `toolCallId`, `result`, `isError` | none |
| `user_bash` | the user runs a `!` command | `command`, `cwd`, `excludeFromContext` | `{result: {output, exitCode, cancelled, truncated}}` or `{operations: {exec}}` to run it yourself |

The first handler that blocks a `tool_call` ends it. If a `tool_call` handler throws, the call fails. A command that runs in a shell can arrive as `bash`, `powershell` or `background_shell`.

A `tool_result` change that cannot be turned into JSON is ignored and reported, and the tool's own result stands.

`tool_execution_update` is progress only. While a handler is busy, waiting updates are combined and only the newest `partialResult` is delivered (updates from an MCP tool that runs on its own are not combined). After the turn is stopped no more are delivered, and a slow or failing handler never changes the tool's result.

#### Prompts and requests

| Event | When | Fields | Return |
|---|---|---|---|
| `input` | a prompt arrives, before templates and skills expand | `text`, `images`, `source`, `streamingBehavior` | `{action: "transform", text, images}` or `{action: "handled"}` |
| `before_agent_start` | before the agent starts on your prompt | `prompt`, `images`, `systemPrompt`, `systemPromptOptions` | `{message: {customType, content, display, details}, systemPrompt}` |
| `context` | before each model request | `messages` without system messages | `{messages}` |
| `context_with_system` | after `context` | `messages` with system messages; keep the first one | `{messages}` |
| `before_provider_request` | the request body is ready | `payload` | a new payload |
| `before_provider_headers` | the headers are ready | `headers` | change `event.headers` in place |
| `after_provider_response` | the provider answered | `status`, `headers` | none |
| `provider_stream_event` | each raw stream event | `provider`, `api`, `model`, `data` | none |
| `cache_warming_decision` | Typo decides whether to keep a prompt cache warm | `warmCost`, `missCost`, `continuationProbability`, `action` | `{action: "warm"}` or `{action: "stop"}` |

`context` and `context_with_system` messages must be an array of objects with a string `role`. Anything else is reported and the previous messages are kept. An empty array is allowed.

#### Agent run

| Event | When | Fields | Return |
|---|---|---|---|
| `agent_start` | a run starts | none | none |
| `turn_start` | before each model turn | `turnIndex`, `timestamp` | none |
| `message_start`, `message_update` | a message begins or grows; not for one `pi.sendMessage` adds without starting a turn | `message`; updates add `assistantMessageEvent` | none |
| `message_end` | a message is complete; same exception | `message` | `{message}` with the same role |
| `turn_end` | a turn and its tools finished | `turnIndex`, `message`, `toolResults`, `messageEntryId`, `toolResultEntryIds`, `outcome`, `context`, `entries`, `continue` | `{entries, continue}` |
| `agent_end` | the run's turns are over | `messages` | none |
| `agent_before_settle` | just before Typo stops | `outcome`, `context`, `entries`, `continue` | `{entries, continue}`; `continue: true` runs another turn |
| `agent_settled` | nothing more will run | none | none |

`entries` is a list of drafts to add to the session, each with a `type`:

- `{type: "custom", customType, data}` saves data the model does not see.
- `{type: "custom_message", customType, content, display, details}` adds a message the model sees.
- `{type: "context_edit", targetId, replacement: {content}}` changes what the model sees of an earlier entry.
- `{type: "compaction", summary, firstKeptEntryId}` replaces everything before that entry with the summary.

#### Session

| Event | When | Fields | Return |
|---|---|---|---|
| `session_start` | a session starts or is replaced, and on reload | `reason`, `previousSessionFile` | none |
| `session_shutdown` | a session ends or is replaced, and on reload | `reason`, `targetSessionFile` | none |
| `session_info_changed` | the session is renamed | `name` | none |
| `session_before_switch` | before `/new` or resume | `reason`, `targetSessionFile` | `{cancel: true}` |
| `session_before_fork` | before a fork or clone | `entryId`, `position` | `{cancel: true}` |
| `session_before_tree` | before moving in `/tree` | `preparation`, `signal` | `{cancel, summary, customInstructions, replaceInstructions, label}` |
| `session_tree` | after moving | `oldLeafId`, `newLeafId`, `summaryEntry`, `fromExtension` | none |
| `session_before_compact` | before compaction | `preparation`, `branchEntries`, `reason`, `willRetry`, `customInstructions`, `signal` | `{cancel: true}` or `{compaction: {summary, firstKeptEntryId, tokensBefore, details, usage}}` |
| `session_compact` | after compaction | `compactionEntry`, `reason`, `willRetry`, `fromExtension` | none |
| `session_compact_failed` | compaction failed or was stopped | `reason`, `aborted`, `willRetry`, `errorMessage`, `fromExtension` | none |

#### Other

| Event | When | Fields | Return |
|---|---|---|---|
| `project_trust` | Typo decides whether to trust a folder | `cwd` | `{trusted: "yes" \| "no" \| "undecided", remember}` |
| `resources_discover` | after `session_start` | `cwd`, `reason` | `{skillPaths, promptPaths, themePaths}` |
| `model_select` | the model changed | `model`, `previousModel`, `source` | none |
| `thinking_level_select` | the thinking level changed | `level`, `previousLevel` | none |
| `mcp_servers_change` | extension MCP servers changed | `servers` | none |
| `ui_prompt_start`, `ui_prompt_end` | an extension dialog opens or closes | `reason`, `kind`, `title` | none |

A `project_trust` handler must come from a user extension or `-e`, since project files are not loaded yet. It gets a small `ctx`: `cwd`, `mode`, `hasUI` and `ui.select`, `confirm`, `input`, `notify`.

### `ctx`

Every handler receives `ctx`.

| Member | Meaning |
|---|---|
| `cwd`, `mode`, `hasUI` | working folder; `"tui"`, `"rpc"`, `"json"` or `"print"`; whether dialogs can be shown (`tui` and `rpc`) |
| `model`, `thinkingLevel`, `scopedModels`, `modelRegistry` | the model in use and the model list. The registry can also read provider keys. |
| `signal` | aborted when the user stops the turn; undefined when idle |
| `isIdle()`, `hasPendingMessages()`, `isProjectTrusted()` | state |
| `abort()`, `shutdown()` | stop the turn; quit Typo |
| `getSystemPrompt()`, `getContextUsage()` | the current prompt and context size |
| `compact({customInstructions, onComplete, onError})` | start compaction |
| `sessionManager` | read the session: `getBranch`, `getEntries`, `getEntry`, `getLeafId`, `getLeafEntry`, `getTree`, `getLabel`, `getHeader`, `getSessionId`, `getSessionFile`, `getSessionDir`, `getSessionName`, `getCwd`, `buildContextEntries`, `buildSessionContext`, `buildSessionProjection` |
| `ui` | see below |

Command handlers also get `waitForIdle()`, `getSystemPromptOptions()`, `newSession()`, `fork(entryId)`, `navigateTree(id)`, `switchSession(path)` and `reload()`. After a session is replaced, the old `ctx` is stale: do further work in the `withSession` option of `newSession`, `fork` or `switchSession`.

A tool's `ctx` also has `tools` and `executeTool(name, args, {signal, onUpdate})`. `executeTool` runs a tool through permissions and `tool_call` handlers and resolves to `{toolCall, result, isError}`.

### `ctx.ui`

| Member | Meaning |
|---|---|
| `notify(message, "info" \| "warning" \| "error")` | show a message |
| `select(title, options, opts)` | returns the chosen string, or `undefined` |
| `confirm(title, message, opts)` | returns `true` or `false` |
| `input(title, placeholder, opts)`, `editor(title, prefill)` | returns the text, or `undefined` |
| `setStatus(key, text)`, `setWidget(key, lines, {placement})`, `setTitle(title)` | status line, block of lines, window title |
| `setEditorText(text)`, `pasteToEditor(text)`, `getEditorText()` | the message box |
| `custom(factory, options)` | your own full component (terminal only) |
| `theme`, `getAllThemes()`, `getTheme(name)`, `setTheme(name)` | colors |
| `setHeader`, `setFooter`, `setWorkingMessage`, `setWorkingVisible`, `setWorkingIndicator`, `setHiddenThinkingLabel`, `setToolsExpanded`, `getToolsExpanded` | parts of the screen (terminal only) |
| `addAutocompleteProvider`, `setEditorComponent`, `getEditorComponent`, `onTerminalInput` | the editor and key input (terminal only) |

`opts` is `{signal, timeout}`; `timeout` is in milliseconds, and a dialog that times out returns as if cancelled. In `print` and `json` modes there is nobody to ask: dialogs return at once (`confirm` gives `false`) and `notify` does nothing. In RPC mode, dialogs arrive as `extension_ui_request` lines and the client answers them; see [RPC](RPC_AND_EMBEDDING.md).

## Recipes

Each file is in [`examples/extensions/`](../examples/extensions/). Try one with `typo -e`, or copy it into `~/.typo/agent/extensions/`.

### A tool

[`tool.ts`](../examples/extensions/tool.ts):

```ts
// A tool the model can call.
//   typo -e examples/extensions/tool.ts
// Then ask: "How many lines does README.md have?"
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { Type } from "typebox";

export default function (pi) {
  pi.registerTool({
    name: "line_count",
    label: "Line Count",
    description: "Count the lines of a text file.",
    // The arguments are checked against this schema before execute() runs.
    parameters: Type.Object({
      path: Type.String({ description: "File path, relative to the working folder" }),
    }),
    async execute(toolCallId, params, signal, onUpdate, ctx) {
      // Throwing here reports a failed tool call to the model.
      const text = await readFile(resolve(ctx.cwd, params.path), { encoding: "utf8", signal });
      const lines = text === "" ? 0 : text.replace(/\n$/, "").split("\n").length;
      return {
        content: [{ type: "text", text: `${params.path} has ${lines} lines` }],
        details: { lines },
      };
    },
  });
}
```

### A command that asks you something

[`command.ts`](../examples/extensions/command.ts):

```ts
// A slash command that asks you something through ctx.ui.
//   typo -e examples/extensions/command.ts
// Then type: /greet
export default function (pi) {
  pi.registerCommand("greet", {
    description: "Ask for a name and say hello",
    handler: async (args, ctx) => {
      // There is nobody to ask in print (-p) and JSON modes.
      if (!ctx.hasUI) return;
      // input() returns undefined when the user cancels.
      const name = args.trim() || (await ctx.ui.input("Your name", "Ada"));
      if (!name) return;
      const tone = await ctx.ui.select("How should I say it?", ["quietly", "loudly"]);
      if (!tone) return;
      const hello = `Hello, ${name}`;
      ctx.ui.notify(tone === "loudly" ? `${hello.toUpperCase()}!` : hello, "info");
    },
  });
}
```

### A guard that blocks a tool call

[`guard.ts`](../examples/extensions/guard.ts):

```ts
// Stop a tool call before it runs.
//   typo -e examples/extensions/guard.ts
// Then ask the model to run: git push --force
export default function (pi) {
  // The tools that run a shell command.
  const shells = ["bash", "powershell", "background_shell"];

  pi.on("tool_call", async (event, ctx) => {
    if (!shells.includes(event.toolName)) return;
    const command = String(event.input.command ?? "");
    if (!/\bgit\s+push\b.*(\s--force\b|\s-f\b)/.test(command)) return;
    // confirm() is false without a UI, so a script run is blocked.
    if (ctx.hasUI && (await ctx.ui.confirm("Force push?", command))) return;
    return { block: true, reason: "Force push was not approved. Ask the user." };
  });
}
```

This is a check against accidents, not a sandbox: a shell has many ways to write the same command.

### Context before a turn

[`context.ts`](../examples/extensions/context.ts):

```ts
// Add a message for the model before each turn that your prompt starts.
//   typo -e examples/extensions/context.ts
export default function (pi) {
  pi.on("before_agent_start", async (_event, ctx) => {
    const branch = await pi.exec("git", ["branch", "--show-current"], {
      cwd: ctx.cwd,
      timeout: 5000,
    });
    // Outside a git repository there is nothing to add.
    if (branch.code !== 0 || !branch.stdout.trim()) return;
    return {
      message: {
        customType: "git-branch",
        content: `The current git branch is ${branch.stdout.trim()}.`,
        display: false, // the model sees it, the screen does not
      },
    };
  });
}
```

### A widget and a status

[`widget.ts`](../examples/extensions/widget.ts):

```ts
// Lines above the message box and a word in the status line, kept up to date.
//   typo -e examples/extensions/widget.ts
export default function (pi) {
  async function show(ctx) {
    const git = await pi.exec("git", ["status", "--porcelain"], { cwd: ctx.cwd });
    if (git.code !== 0) return; // Not a git folder.
    const files = git.stdout.split("\n").filter(Boolean);
    const { theme } = ctx.ui;
    ctx.ui.setStatus("changes", files.length ? theme.fg("warning", `${files.length} changed`) : theme.fg("success", "clean"));
    // `undefined` instead of lines takes the block away.
    ctx.ui.setWidget("changes", files.length ? files.slice(0, 3).map((file) => theme.fg("muted", file)) : undefined, {
      placement: "belowEditor", // or "aboveEditor", the default
    });
  }
  pi.on("session_start", async (event, ctx) => show(ctx));
  pi.on("agent_end", async (event, ctx) => show(ctx));
}
```

`theme.fg(color, text)` colors text for the theme in use. The colors you will want most: `accent`, `success`, `warning`, `error`, `muted`, `dim`, `text`. Also: `theme.bold(text)`.

### State in the session

[`state.ts`](../examples/extensions/state.ts):

```ts
// Keep data in the session file, so it survives /reload and resume.
//   typo -e examples/extensions/state.ts
// Then type: /note buy milk   and   /notes
export default function (pi) {
  // Read the notes from the session each time. A variable would be lost on reload,
  // and would not follow /tree or /fork to another branch.
  const notes = (ctx) =>
    ctx.sessionManager
      .getBranch()
      .filter((entry) => entry.type === "custom" && entry.customType === "note")
      .map((entry) => entry.data.text);

  pi.registerCommand("note", {
    description: "Save a note in this session",
    handler: async (args, ctx) => {
      if (!args.trim()) return ctx.ui.notify("Usage: /note TEXT", "warning");
      // Custom entries are saved with the session and are not sent to the model.
      pi.appendEntry("note", { text: args.trim() });
      ctx.ui.notify(`Saved note ${notes(ctx).length}`, "info");
    },
  });

  pi.registerCommand("notes", {
    description: "List the notes saved in this session",
    handler: async (_args, ctx) => {
      ctx.ui.notify(notes(ctx).join("\n") || "No notes yet. Add one with /note TEXT.", "info");
    },
  });
}
```

Typo writes the session file once the model has replied. Notes saved in a session that never got a reply are gone after you quit.

[`word_count.mjs`](../examples/extensions/word_count.mjs) has a tool and a guard in one file.

## Security

- **An extension runs with your rights.** It can read and write any file you can, including Typo's `auth.json` and `secrets.json`, start programs and use the network. It sees Typo's environment variables, and through `ctx.modelRegistry` your provider keys. Permission modes and the credential file guard apply to the agent's tool calls, not to your extension's own code, including `pi.exec`. Read an extension before you load it, and install packages only from sources you trust.
- **Project extensions load only in trusted folders.** Do not use `-a` on a repository you have not read.
- **Secrets:** do not write a token into the file. Read it from `process.env` and start Typo with `typo secret run NAME -- typo`, or run the one program that needs it with `pi.exec("typo", ["secret", "run", "NAME", "--", "program"])`.
- **Which sessions load extensions:** interactive, `-p`, `--mode json` and `--mode rpc` sessions do, unless `-ne` is given. The Rust SDK leaves them off unless you call `.extensions(true)`.
- **Subagents do not.** Typo starts them with extensions off, so they have no extension tools and your `tool_call` handlers do not see their calls. To restrict subagents, use [permissions](CONFIGURATION.md#tool-permissions--system-1-auto-approve-permissionsjson) or hooks.

## Finding faults

| Command | Shows |
|---|---|
| `typo extension check NAME` or `check PATH` | one extension: what it registers, or why it fails |
| `typo extension list` | every extension Typo would load in this folder |
| `/extensions` | what this session loaded, with errors |

`check PATH` runs the file you name, as `-e PATH` does; write `./name` for a folder in the current one, since a plain word is always an extension's name. Each entry has a scope: `user`, `project`, `package` or `temporary` (a path you gave). Name conflicts show as warnings. A load error carries the line when Node gives one, as in `error: line 3: ...`; a syntax error in a `.js` or `.mjs` file has none.

Add `--json` to `check` or `list` for scripts, and `-a` or `-na` to include or leave out project extensions. Both commands exit with 1 when an extension fails to load. One that ends or stalls the whole process stops the others from being listed too. `typo extensions` is the same command and lists when given nothing.

- **A file fails to load** (syntax error, missing import, no default function): Typo does not start, and prints the file and the reason. Fix it or start with `typo -ne`.
- **A file takes longer than 30 seconds to load:** Typo stops it and names it.
- **A handler throws:** Typo reports the file and the message and carries on; in the terminal it is a notice starting with `Error:`. A `tool_call` handler that throws fails that call. When a `tool_result` handler throws, the model gets the result without that handler's change, as in Pi. In RPC mode the report is an `extension_error` line.
- **A handler does nothing:** `typo extension check` warns about an event name that does not exist, a tool without `execute` and a command name that cannot be typed. A `tool_call` handler that returns something without `block` is reported the first time.
- **Work after the handler returned** (a timer, a promise you did not wait for): `notify`, `setStatus`, `setWidget`, `pi.appendEntry`, `pi.setSessionName` and `pi.setLabel` still work in the terminal. Dialogs do not open and return as if cancelled, and `setEditorText` does nothing. Keep the handler running for those. An error thrown there is reported the same way, in the terminal with the file and line, and `/extensions` lists it.
- **Two dialogs at once:** the second cancels the first. `await` one before opening the next.
- **A handler or tool never returns:** a `session_start` handler has 30 seconds and a `session_shutdown` handler 10, not counting time a dialog waits for you; after that Typo reports the extension and goes on. Elsewhere there is no time limit. Esc stops the turn, command, shortcut or `/reload`, and the wait when sessions change; a handler that ignores the abort signal is left behind after 1 second. A handler stuck in a loop blocks Node, so Typo ends the extension process; in RPC mode `abort` does this too. Run `/reload` in the terminal to start it again. `/reload` is for the terminal only: an RPC or ACP client restarts Typo. If a file no longer loads, `/reload` says so and the extensions from before keep running.
- **The extension process has ended** (a stuck handler, or `process.exit`): Typo goes on without your extensions and says so once. What an extension could stop or change is not done unchecked: with a `tool_call` or `tool_result` handler no tool runs, and with an `input`, `before_agent_start`, `context`, `context_with_system`, `before_provider_request`, `before_provider_headers` or `message_end` handler a message is not sent and stays in the message box. `/reload` starts the extensions again.
- **Node.js is missing or older than 24:** `typo extension list` and `check` say that 24 or newer is needed, as does a session that finds no `node` at all. Install it, or use `typo -ne`. If a session fails to load extensions in some other way, check `node --version`.
- **`console.log`** and `console.error` write to standard error. So does `process.stdout`: ending or destroying it leaves Typo's connection open. Use `ctx.ui.notify` for messages to the user.

## Sharing an extension

A package is a folder, npm package or git repository. List the files in `package.json`, or put them in an `extensions/` folder:

```json
{ "name": "my-extensions", "pi": { "extensions": ["extensions/notes.ts"] } }
```

```sh
typo install ./my-extensions
typo install npm:@you/my-extensions
typo install git:github.com/you/my-extensions
typo list
typo remove ./my-extensions
```

`typo install` adds it for your user; `-l` adds it to the project's `.pi/settings.json`, which Typo reads once the folder is trusted (`/trust`). `typo remove` takes the path you installed or the entry as `typo list` shows it. A package can carry skills, prompt templates and themes too. Do not list `typebox` or the `pi` packages under `dependencies`; Typo provides them, and `typo extension list` warns about the copy.

## Differences from Pi

- The `pi` API, event names and payloads are kept compatible with Pi 1.0.0. The tested areas and the known gaps are in [the API comparison](extension-api-surface.md). The main gap: the `setup` callback of `newSession` gets a read-only session manager.
- Extensions run in a separate Node.js process that Typo starts, so you need Node.js installed.
- Built-in tools in `ctx.tools` have no `execute`; call them with `ctx.executeTool`.
- Typo's own folder is `~/.typo/agent`. Project files stay in `.pi/`.
- `typo extension new`, `list`, `check` and `/extensions` are Typo commands.

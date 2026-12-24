# Extensions

An extension is a JavaScript or TypeScript file that adds tools, slash commands, checks on tool calls, dialogs or providers. Its API is Pi 1.0.0's. It needs Node.js 24 or newer.

Use something smaller when it does the job: a skill for instructions, a hook for a shell command around tools and prompts, `typo mcp add` for a service with an MCP server, a saved code-mode tool for a function over tools you already have.

## Make one

```sh
typo extension new NAME            # ~/.typo/agent/extensions/NAME/index.ts
typo extension new NAME --project  # .pi/extensions/NAME/index.ts (trusted projects)
# edit the file
typo extension check NAME          # exit 1 and the error if it does not load
```

Try a command without a model with `typo --offline -p "/my-command"` (add `--approve` for a project extension; print what it finds with `console.log` when `ctx.hasUI` is false). Try a tool by asking for it: `typo -p "Use my_tool on README.md"`.

Then the user runs `/reload`, or starts Typo. `typo extension list` shows every extension and `/extensions` what the session loaded.

## The shape

```ts
import { Type } from "typebox"; // built in, no npm install

export default function (pi) {
  pi.registerTool({
    name: "my_tool",
    label: "My Tool",
    description: "What it does and when to use it",
    parameters: Type.Object({ path: Type.String() }),
    async execute(toolCallId, params, signal, onUpdate, ctx) {
      return { content: [{ type: "text", text: "done" }], details: {} };
    },
  });

  pi.registerCommand("my-command", {
    description: "Shown in the slash menu",
    handler: async (args, ctx) => ctx.ui.notify("hi", "info"),
  });

  pi.on("tool_call", async (event, ctx) => {
    // event.toolName, event.input
    // return { block: true, reason: "why" } to stop the call
  });
}
```

## Most used

- `pi.on(event, handler)`: `tool_call`, `tool_result`, `input`, `before_agent_start` (return `{message: {customType, content, display}}` or `{systemPrompt}`), `context`, `session_start`, `agent_end`
- `pi.exec(command, args, {cwd, signal, timeout})`: returns `{stdout, stderr, code, killed}`
- `pi.appendEntry(type, data)` saves state; read it back from `ctx.sessionManager.getBranch()`
- `pi.sendUserMessage(text)`, `pi.sendMessage(message, options)`
- `ctx.ui.notify`, `select`, `confirm`, `input`; check `ctx.hasUI` first (`-p` and JSON modes have no one to ask)

## Rules

- A shell command can arrive as `bash`, `powershell` or `background_shell`.
- Return `content` from `execute`; throw to report a failure.
- Never write a secret into the file. Read `process.env` and start with `typo secret run`.
- An extension runs with the user's rights. Permissions do not limit what its own code does.
- Subagents run without extensions.

Every method, event and `ctx` member, with recipes: `typo guide extensions-reference`.

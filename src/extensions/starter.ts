// __NAME__: a Typo extension. Edit this file, then run `typo extension check __NAME__`.
// It runs with your user rights. Reference: `typo guide extensions`.
// "typebox" and the type below are built in; you do not need npm install.
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";

export default function (pi: ExtensionAPI) {
  // A tool the model can call.
  pi.registerTool({
    name: "__TOOL___hello",
    label: "Hello",
    description: "Greet someone by name",
    parameters: Type.Object({ who: Type.String({ description: "Who to greet" }) }),
    async execute(_toolCallId, params) {
      return { content: [{ type: "text", text: `Hello, ${params.who}!` }], details: {} };
    },
  });

  // A slash command you type: /__NAME__-hello
  pi.registerCommand("__NAME__-hello", {
    description: "Say hello from __NAME__",
    handler: async (args, ctx) => {
      ctx.ui.notify(`Hello from __NAME__ ${args}`.trim(), "info");
    },
  });

  // Runs before every tool call. Return { block: true, reason } to stop the call.
  pi.on("tool_call", async (event) => {
    const shell = ["bash", "powershell", "background_shell"].includes(event.toolName);
    if (shell && String(event.input.command).includes("git push --force")) {
      return { block: true, reason: "__NAME__ blocks git push --force" };
    }
  });
}

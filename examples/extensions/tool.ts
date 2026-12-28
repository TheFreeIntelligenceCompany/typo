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

// Example JS extension for Typo (Pi 1.0.0 extension API compatibility).
// Registers a `word_count` tool and blocks destructive `rm -rf` bash calls.

import { Type } from "@sinclair/typebox";

export default function (pi) {
  pi.registerTool({
    name: "word_count",
    label: "Word Count",
    description: "Count words and characters in a text snippet.",
    parameters: Type.Object({
      text: Type.String({ description: "Input text to count" }),
    }),
    async execute(_toolCallId, params) {
      const words = params.text.trim() ? params.text.trim().split(/\s+/).length : 0;
      const chars = params.text.length;
      return {
        content: [{ type: "text", text: `words=${words} chars=${chars}` }],
        details: { words, chars },
      };
    },
  });

  pi.on("tool_call", (event) => {
    if (event.toolName === "bash" && String(event.input?.command ?? "").includes("rm -rf")) {
      return { block: true, reason: "Blocked destructive rm -rf command by extension policy" };
    }
  });
}

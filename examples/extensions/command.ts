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

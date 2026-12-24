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

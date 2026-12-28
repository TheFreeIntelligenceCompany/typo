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

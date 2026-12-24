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

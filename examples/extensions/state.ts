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

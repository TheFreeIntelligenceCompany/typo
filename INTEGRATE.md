# Bring the finished branches together

Nobody will answer questions. This may be the first or the second integration run, so start from what exists.

1. `git fetch origin`. Work on `claude/typo-integrate`: continue it if it exists on origin, else create it from
   `origin/ux/clear-everywhere`. Merge `origin/ux/clear-everywhere` if it moved.
2. Merge every `origin/claude/review-*` and `origin/claude/ux-*` branch with new commits, except
   `claude/review-brief` and `claude/ux-kit`, which are notes and must never be merged. Resolve conflicts by keeping
   both behaviours; read both commits first. Where wording differs, docs/UX_RULES.md decides.
3. Build and run `cargo test --locked` (all suites). Rerun a failure alone before calling it real, then fix it.
4. Let one subagent review the result as an adversary: lost data, leaked keys, hangs, fixes that undo each other.
   Fix what is proven. Rules in BRIEF.md under "Rules" apply (no mocks, no unsafe, no new dependencies, no cargo fmt).
5. Push. Open a pull request from `claude/typo-integrate` to `main` if none is open, else update its description:
   what users will notice, the bugs fixed, test results, what is still open. End it with
   `🤖 Generated with [Claude Code](https://claude.com/claude-code)`.
   **Do not merge it, do not push to main, do not publish or tag a release, do not delete branches.**
Final message: head commit, pull request link, branches merged, exact test results, open problems.

## After the merge: small findings still open (first integration run)

Found by first-time users on a real model. All are on top of `ux/clear-everywhere` 951b38c, which already holds the
fixes for results landing under another call, long approvals (PgUp/PgDn), early arrow keys, `/undo` wording and
keeping ask mode on reopening. Do not undo those. Check each item still exists before you change it; skip any a
`claude/ux-*` branch already fixed. Commit each fix alone, with a test where there is logic, and a CHANGELOG line.
The second run only does what the first left.

1. `/model`: the wording changes with the width (`Enter select   Ctrl+S use and set default` / `Enter use   Ctrl+S default`).
   Use the short one everywhere. Say once that prices are per million tokens. At 60 columns show the price by dropping
   the `anthropic/` prefix first. On the `+ Connect a provider` tab the footer is `←→ provider   Enter connect   Esc cancel`.
2. Adding a server by address that did not answer: also offer "Add a key" there.
3. With no model chosen, an unsent question shows in the chat as if it was sent, and stays in the box. Show it once.
4. Theme screen at 60 columns: keep `c color-blind` in the footer, since the key works.
5. The screens after "Anthropic / Claude" are titled "Connect Claude" and "API key · Anthropic". Use one name.
6. Two agents that ran together are named differently while running (`sleeper 1`, `done`, `0:29`, `/panel`) and when
   finished (`1 · worker`, `2/2 completed`, `29.5s`, `/tasks`). Use the first form in both.
7. `/panel` footers end `Esc chat`; docs/UX_RULES.md allows back, close, cancel or deny. Use `Esc close`.
8. `Cannot delete the currently active session.` Say what to do: `This session is open. Type /new, then delete it.`
9. `/resume` marks the open session with `✓`, as other lists mark the current choice.
10. `/panel` Now cuts `Run everything without ask…` at 100 columns: use a shorter value.
11. Two greys for two hint rows in `/resume` and `/tree`: draw both in `muted`.
12. The edit preview in an approval is plain text: colour its `- ` and `+ ` rows as the chat's diff does. Colour must be
    added after control characters are made visible, never from the argument text itself.
13. After a resize or `/resume`, a message's grouped calls (bash, read) are listed before its edits and writes, even when
    they ran after (`history_text` in src/interactive.rs). Keep call order, and keep each result under its own call.
14. A result line of `background_shell` wraps to column 0, and its text tells the model to `call background_shell(action: …)`,
    which models repeat to the user. Keep the indent; word the hint so it is only for the model.
15. In a folder that is neither trusted nor a Git project, Typo says `!git init` makes later changes undoable, but `/undo`
    also needs trust (`tell_no_undo` and `checkpoint_session` in src/interactive/freepi.rs). Name everything missing at once.
16. Check on screen that a conversation left in ask mode reopens in ask mode, with its notice (`keep_mode` in
    src/interactive.rs), for `--session`, `--continue` and `/resume`, and that `--permission-mode` still wins. Add a test.

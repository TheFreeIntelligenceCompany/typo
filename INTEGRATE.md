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

## Second and third run

The first run did all earlier findings; pull request #52 is open. Merge the branches named in `FINAL.md`
(`claude/ux-final-*`) and `ux/clear-everywhere`. If one of them is unfinished, merge what is pushed and tested, and do its
open items yourself. Then do any findings listed under "From the last first-time users" below that no branch has fixed.
Keep the decisions listed in the pull request. If nothing is new since the last run, change nothing and say so.

## From the last first-time users
1. After the user denies a call, the model refuses a later, new request ("I'm instructed not to retry denied tool calls").
   Reword what the model is told: "The user denied this call. Do not retry it or work around it on your own. If the user
   asks for it again, make the call; they will be asked again."
2. A denied write reads `● Write b.txt`, a denied command `● Bash ls · denied`. Mark every denied call `· denied`.
3. `/ask` finds `tasks` but not `/permissions`. Make "ask" find it, described by what it does: choose when Typo asks first.
4. The trust question's footer says `Enter save` on "Don't trust this time". Use `Enter choose`.
5. "Allow write to nums.txt?" does not say whether the file is new or replaced. Say it, with the number of lines.
6. In the regular and the fullscreen view: approve a write and deny an `ls` from the same step. The header
   `● Write nums.txt` shows twice, the second above its result, which reads as two writes. The repeat is on purpose, so a
   result never lands under another call. Make it clear it is the same call, for example `● Write nums.txt · result`,
   the same way everywhere it happens. Keep the test `a_result_never_lands_under_another_call`.
7. The status line says `runs without asking`; a new user cannot tell what runs. Use `tools run without asking` where it
   fits, and keep the short form only where it does not.

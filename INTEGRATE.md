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
(Added when their reports are in.)

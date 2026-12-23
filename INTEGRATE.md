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
**Status, Dec 23, 7 PM ET.** The branches `ux-final-providers`, `ux-final-adversary`, `ux-final-control` and
`ux-final-pixels` are merged into the pull request branch up to 90b6eb4, and items 1, 3, 4, 6, 8, 10 to 20, 23, 25 and 26
are done. Items 2, 5, 7, 9, 21, 22, 24 and 27 are being done on a laptop right now: do not start them. Merge only commits
that are newer than those, run the full tests, and stop.

(Items 12 to 19 belong to the `claude/ux-final-pixels` run. Do them only if that branch did not.)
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
8. Item 6 is confirmed on the newest build, and people read it as two writes: the file is written once, but the call shows
   twice with its preview. In the repeat, leave the preview out and mark it as the result. In fullscreen, where the screen
   is redrawn anyway, put the result under its first header instead if that is a small change.
9. `/undo` in a folder that is not a Git project prints two messages that say the same thing, one of them red. Print one.
   Also check that `tell_no_undo` (src/interactive/freepi.rs) really shows after the first turn that writes a file there,
   in fullscreen too: a user saw it only when they ran `/undo`.
10. `/sign` finds nothing. Make "sign out" find `/logout`.
11. Esc twice in an empty chat says `No messages yet. Send one, then /tree shows its branches.` Say nothing there.
12. `/model`: mark the model in use with `✓`, as rule 11 of docs/UX_RULES.md says (it only shows `default`).
13. Search fields: some start with `›`, some do not (theme and model lists). Follow rule 14 everywhere.
14. `/panel` at 60 columns drops the names of tabs 2-7 without a sign. Keep short names or show which tab is open and how
    to reach the others. `Nothing is running` is printed twice on one screen: once is enough.
15. The provider list sits at the top of the screen while other dialogs keep their footer at the bottom. Use one place.
16. Spelling: use American `color` in all product text.
17. `/model` at 60 and 70 columns shows no prices, and at 60 the title note and the `←→ provider` hint are gone too. Keep a
    short price (`$0.05/$0.40`) and cut the model ID with `…` instead.
18. `/model`, type `nano`: image models come first with nothing showing why, some with a blank price. Rank matches in the
    model ID first, and show `no price` where the price is unknown.
19. First-start theme screen at 60x18: pressing `c` changes nothing you can see. Show `c color-blind: on` / `off`.
20. `/panel` Now, "This session": `Changes  6 files changed` counts files that were there before the session (a new Git project
    without a commit). Do not call them this session's. Count what this session changed, and give the Git total its own
    label, for example `Not committed  6 files`. Check what `C commit all` includes and say it before committing.
21. One agent shows as `helper-a`, `Helper A`, `Agent 1` and `sa-1`. Show one name, the one the person or model gave, with
    its number, in chat, `/agents`, `/panel` and results.
22. A stopped agent's row is cut at 100x30: `stopped  before it ans…`. Use `stopped  no answer`.
23. `/panel` Cost keeps `agents still to be added $0.001` after every agent finished. Fold it into the agents row.
24. A background command is called `background command`, `shell`, `sh-1` and `/shells`. In text for people say
    "background command 1"; keep the command name `/shells`.
25. **Undo without Git is a surprise** (seen twice): nothing tells the person before or just after the first write; they learn
    it from `/undo`, when it is too late. `tell_no_undo` should have said it after the turn: find out why it does not show,
    and fix that. Also say it once in the first approval of a file change in such a folder:
    `Undo is off here: this folder is not a Git project. !git init turns it on.` Only once per session.
26. A table cell that starts with `$` in the last column shows a stray pipe: `|tea|$2|` over `|pie|$3|` draws `$2|`. The `$` is
    probably read as the start of math across the cell border. Prices in tables are common: fix it, with a test.
27. `/resume`: `Name: All` and `Ctrl+N named` are not understood. Use `Names: all` and `Ctrl+N only named`.

More may be appended below. The voice plan (`claude/voice-plan`) is separate work: never merge it here.

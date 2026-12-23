# Last round before the merge

`BRIEF.md` in this branch has the setup, method and rules; they all apply. Start your branch from
`origin/ux/clear-everywhere`, which holds everything merged so far. Do only your part below, check that each item
still exists first, refute it before you fix it, one commit per item with a CHANGELOG line and a test where there is
logic. Push after every fix: another run at 01:00 UTC on Dec 24 merges what is on your branch. Nobody answers questions.

## providers -> branch `claude/ux-final-providers`
1. Adding a second provider, or the first key for a saved one, changes which model the next start uses, without saying
   so. Connecting a provider must not silently change the default model. Say what is used now and how to change it.
2. `Checking with ...` shows no progress. Show that it is working, and that Esc stops it.
3. A model ID typed or pasted in quotes keeps the quotes. Drop surrounding quotes and spaces.
4. FreePi setup without a network shows raw `curl` text. Use the plain words other failures use (`plain_error`).
5. `Ctrl+C` on "Leave without saving?" returns to the key question. It must leave, without saving.
6. A malformed reply from an MCP server over HTTP might hang a `GET`. Prove or refute it; bound it if real.
7. **Most important.** Provider search misses common typing mistakes: `deep-seek`, `mistrel`, `antropik` and `gemeni` find
   nothing, so people think the provider is missing. Ignore hyphens, dots and spaces on both sides, and accept one wrong
   letter in names of five letters or more, ranked after real matches. With no match say
   `No provider matches "...". Check the spelling, or add it by address.`
8. "Connect a provider" ends `Esc cancel` in some places and `Esc back` in others. Use `Esc back` wherever Esc goes back.
9. "Replace the key" of a server that does not answer promises `Typo checks it before saving`. Say what really happens.
10. Esc on "Remove <name>?" goes back two levels instead of to that provider's menu; after removing, say `Removed <name>.`
11. The first session shows `thinking off`, after a restart the same model shows `medium`. Show and use one level in both.
    (The control part has the related case of a user choosing `off`; you own the first-connection case.)
Then walk: add a provider from the list, by address, with a refused key, search with typing mistakes, rename, remove; then replace a
key and sign out; then all of it at 60x18.

## control -> branch `claude/ux-final-control`
1. `confirm()` in src/session_picker.rs now ignores an Enter in its first 500 ms and says so, as approvals do. Run every
   suite. Where a test fixture presses Enter at once, make it wait like the approval fixtures do; never weaken the guard.
2. Thinking level `off` comes back as `medium` after a restart. Keep the user's choice.
3. `/undo` rows say little beyond a time and the message. Add how many files each would change if it is cheap to know.
4. While planning is on, the footer does not say so. Show it as the permission mode is shown.
5. At 60 columns `/resume` drops count, age and sort. Keep at least the age.
6. Colours are 24-bit even when `COLORTERM` is unset. Fall back to the 256-colour palette there, keep contrast 4.5.
Then walk: approvals, undo, resume and `/panel` at 80x24 and 60x18.

## adversary -> branch `claude/ux-final-adversary`
No walking. Review `git diff origin/main...HEAD` in the files the last review only sampled: src/interactive.rs,
src/interactive/transcript.rs, src/editor*.rs, src/agent.rs, src/extensions/, src/codemode*, markdown, themes and
settings screens. Give each group to its own subagent, and let another subagent try to refute every finding. Look for:
a tool call that runs without the promised question or is not fully shown; keys sent, printed or saved where they should
not be; lost messages, sessions or files; hangs, panics, slicing inside a character; broken resume; fixes that undo each
other; code lost or doubled in merges; private data (this repository is public). Fix what you prove, with a failing test
first. A project's `harnesses.<id>.permissionMode` was checked already and is fine.

## pixels -> branch `claude/ux-final-pixels`
Do items 12 to 19 of "From the last first-time users" in INTEGRATE.md, and these, measured on dark and light themes:
1. **Resize while an approval is open:** the chat behind it is not redrawn, lines break into column 1, and the message box
   and footer vanish. Repaint both on a size change while any dialog is open.
2. The home hint `Type /resume to continue "..."` wraps into column 1 after a resize. Build it from the current width.
3. Notices (`Can't undo: ...`) start in column 2 and wrap into column 1. Wrap every notice with one indent on all lines.
4. Slash menu: descriptions start at column 34 although the names shown have at most 8 letters, and are cut at 60. Size
   the name column to the rows shown.
5. `/resume`: at 60 the sort order vanishes while `Ctrl+S sort` stays; at 80 one key stands alone on a second hint line.
6. `/undo` rows cut the message at 40 letters even at 100 columns. Cut at the width there is.
7. The thinking level shows in the footer at 60 columns but not at 80 in the same session. Same rule at every width.
Repair the shared component, not each screen, and check every screen that uses it. Then measure all screens again at
120x36, 100x30, 80x24 and 60x18, also resizing while each dialog is open. The control part owns `/resume` age and `/undo`
file counts: keep your edits there small.

Final message: branch, head commit, each item done or not and why, exact test results.

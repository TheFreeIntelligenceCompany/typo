# J4: A cautious user who wants control over what the agent runs

Stories: STORY-054, STORY-055 (`docs/ux-paths/topics/10-changes-since-2026-11-28.md:11,44`), topic 11
STORY-093, 094, 095, 096 (`docs/ux-paths/topics/11-changes-since-2026-12-05.md`), STORY-057 and STORY-058.
Code read at `HEAD` of `/Users/dennison/develop/typo-wt-r4`. Not run: the captures in
`/private/tmp/claude-501/s/838772252675/scratchpad/vis/va/` and `.../vis/rv/` predate the current hint and edit
diff (they show `↑↓ select   Enter select   Esc cancel` and a JSON edit preview), so every claim about the
current dialog comes from code. Marker: **measured** = seen in a capture or read directly in code, **suspected**
= inferred, needs a live run. No live model turn was possible (expired keys), so step counts for a real
task are **suspected**.

Accepted and rejected items of the earlier round (`docs/ux-auto-improve/approval-flow/verdict.md`) are not
repeated: Deny text, `Esc deny` hint, `edit k of N`, `/permissions` line breaks and completion, "k of N" in the
title, Ctrl+C-as-abort, hiding the classifier line, dropping the mode-change notice, picker for `/permissions`,
and the D1/D2 owner decisions.

## Friction Scorecard

Task: "fix the failing test", in `ask` mode, default options. Read-only tools (`read`, `grep`, `find`, `ls`,
and the other tools in `is_read_only_tool`) never prompt (`src/permissions.rs:415-431`, **measured**). A typical
run (**suspected**, model behaviour): 3 reads/greps (0 prompts), 2 `edit` calls, 1 `write` for a new test,
3 `bash` calls (`cargo test` twice, `git diff` once).

| Step | Decisions | Keypresses | Notes |
| --- | --- | --- | --- |
| Pick the mode | 1 | 1 command | Default is `unrestricted` (`docs/CONFIGURATION.md:305`). The welcome screen hint row lists `/provider /model /theme /help @ !` and not `/permissions` (`vis/rv/bash_401_100x30.ans`, **measured**). The cautious user must already know about `/permissions`, `--permission-mode` or `/settings`. Three routes, plus `save`, `reload`, three lifetimes (`catalog.md:441`). |
| Dialog 1: `edit` | 1 | 1 (Enter) | Title, diff, a reason line, 3 options. |
| Dialog 2: `edit` | 1 | 1 | Same, there is no "allow edit for this session" benefit unless chosen. |
| Dialog 3: `write` | 1 | 1 | `edit` and `write` are separate session grants (`session_allowed_tools` is keyed by tool name, `src/agent.rs:5916-5919`). |
| Dialogs 4-6: `bash` | 3 | 3, or 2 plus 0 | One `Allow bash for this session` (Down, Enter) saves the later two. |
| **Total** | **6-7 decisions** | **6-8 keys** | Ideal for this user: review 2 edits + 1 write (3 decisions), trust test runs (1 grant, 2 keys). Actual minus ideal: about 2 to 3 extra decisions if the user does not find the session option, 0 to 1 if they do. |

Hesitations and dead ends:

1. **Edits with more than 8 diff rows start on Deny and cannot be fully read.** Preview rows are capped
   at `clamp(1, 8)` (`src/permissions.rs:1628`) however tall the terminal is. A diff is `old` lines plus
   `new` lines, so a 4-line change replaced by 5 lines is already 9 rows. Then `hidden_command` is true for
   `edit` (`:1723`), the dialog opens on `Deny`, and a reflex Enter denies (`STORY-058`, `STORY-095`).
   There is no key to view the hidden rows (`STORY-054` edge case, "no show full key exists"). The user's
   choices are deny a change they could not read, or approve it blind by moving to `Allow once`. The
   safe default is right; the 8-row cap on a 30-row terminal is arbitrary. **Measured** (code); how often it
   happens in practice is **suspected**.
2. **Loosening mid-task by pressing Deny is a trap.** A user tired of prompts who presses Esc to "stop it" sends
   the model "Do not retry it ... stop and ask the user how to proceed" (`src/agent.rs:5924-5926`). The turn
   ends, the user types `/permissions auto`, then types "go ahead". Three actions to reach what the second
   dialog option does in two keys. The dialog never says that option 2 is the way to stop being asked.
   **Measured** (code), user behaviour **suspected**.
3. **"Allow bash for this session" is read as "this program".** The option names the tool, `bash`, and the
   user reads it as a program or this one command. It means every future shell command in the session.
   **Suspected** (needs a user walk); the code fact is **measured** (`src/agent.rs:5916`, `STORY-054` step 3).
4. **The reason line says nothing the title did not.** Every ask-mode dialog ends with
   "bash requires approval in ask permission mode." (`src/permissions.rs:1440`, shown in
   `vis/va/appr-100x30.ans`). It repeats the question above it, costs one row plus a blank row
   (`:1727`), and on a short terminal that row is among the first to be cut, which then forces the dialog
   to open on Deny. **Measured.**

## Take-away Pass

| Screen | Element | Used by a story step? | Verdict |
| --- | --- | --- | --- |
| Approval dialog | Title (`Allow bash to run this command?`, `Allow edit to notes.txt?`) | Yes, it is the question | Keep. |
| | Preview | Yes | Keep. Raise the 8-row cap when the terminal is taller (see Simpler Version). |
| | Reason line in ask mode | No: restates the title | **Remove** in plain ask mode. Keep it for informative reasons: a hook, an `ask` rule, a classifier escalation (`src/permissions.rs:1563,1586`, `src/agent.rs:5863`). |
| | `Allow once` / `Allow <tool> for this session` / `Deny` | Yes | Keep all three; rename the session option (Clarity). |
| | Hint row | Yes, since it names Esc | Keep. |
| Footer badge `ask mode` | The badge | Yes: it is the only standing sign that prompts are on (`src/footer.rs:534-536`) | Keep. See Clarity for the word "mode" and no lifetime. |
| `/permissions` notice | 3-line summary, manual, classifier line | Partly | Already judged in the earlier round (kept on purpose). Not repeated. |
| `/permissions` completion list | Seven rows | Yes | Keep. |
| `/help` row `/permissions [mode]` | Text "unrestricted, ask, auto, read-only, reload" | Yes | Wrong list, see Clarity. |

## The Simpler Version

Ideal flow for the cautious user, with no change that makes approval easier to bypass:

1. Start typo. The user types `/permissions ask` (Tab completes it), or finds it from help. (Unchanged.)
2. The model proposes an `edit`. The dialog shows the title, the whole diff when the terminal has room, the
   three options and the hint. No reason line in plain ask mode.
3. The user reads the diff and presses Enter on `Allow once`.
4. The model proposes `bash`. The user chooses the session option, whose label says what it covers.
5. Later shell commands run without a dialog; edits still ask.

Concrete changes, each keeping every approval at least as hard to bypass as today:

1. **Show more of the diff before cutting.** In `approval_preview` (`src/permissions.rs:1628`) replace the fixed
   `clamp(1, 8)` with a cap derived from the terminal height, for example `height - 10` bounded to 1..=20, after
   confirming how many rows the dialog renderer needs (title 1, blank, reason 0 or 2, options 3, hint 1).
   A taller terminal then shows a 9 to 15 row edit completely and opens on `Allow once` only when nothing is
   hidden. Short terminals keep today's behaviour, including start on `Deny`. This can only show more of what
   will run. Add a regression test beside the `approval_preview_*` tests with a 12-row diff at height 30.
2. **Drop the generic ask-mode reason line.** In `prompt_user_approval` (`:1711-1735`) skip appending the
   reason when it is the plain `requires approval in ask permission mode` text; keep it for other reasons.
   Saves two rows, which is the same as a larger preview on a short terminal. Needs a way to tell the
   generic reason apart from a rule reason, for example an enum variant instead of comparing text.
3. **Reword the session option** (Clarity item 1). No behaviour change.
4. **Make Deny-then-loosen cheap by name, not by a new key.** Do not add a fourth option. Instead, keep the
   existing options and rely on item 3 so the user finds the session option before pressing Esc.

Not recommended (considered and dropped): a "show full" key for hidden rows, a persistent "deny for this
session" option, and merging the `edit` and `write` session grants. A show-full key adds a screen state to the
dialog; the larger cap removes most of the need. A merged `edit`+`write` grant widens what one click approves.

### Evidence on the open question: should "Allow bash for this session" narrow to a command prefix?

Not a decision, evidence only.

- What a session grant approves today: every later `bash` command, including ones the user never saw,
  until `/new` or exit. Deny rules, the credential block and the destructive floor still apply
  (`src/permissions.rs:1385-1389`, `docs/CONFIGURATION.md:306`). Measured.
- The dialog is the user's only look at a command. After the grant the command appears only afterwards, in
  the transcript card `● Bash <cmd>` (`vis/va/bash-long-100x30.ans`, **measured**).
- For a test-and-edit task the commands a model runs are mostly few and repetitive (`cargo test ...`,
  `git diff`). Prefix narrowing would save the most decisions there. How often a real model varies the
  command (`cargo test` then `cargo test -p x --lib`, then `RUST_LOG=debug cargo test`) is **suspected**;
  no run was available to count it. A prefix rule would re-prompt on the env-prefixed form.
- The verdict's strongest objection, that `echo`, `env`, `xargs`, `find -exec`, `bash -c` and `$(...)` run
  other programs, applies equally to a prefix such as `cargo` (`cargo run`, `cargo install`, `build.rs` and
  proc macros execute arbitrary code). A prefix grant for `cargo test` still runs project code. So even a
  narrow rule is not a safety statement about the command's effects. **Measured** by reading the verdict;
  the Cargo claim is general knowledge and should be checked against the dialog text proposed below.
- The cheaper lever the evidence supports: say what the grant covers in the label (Clarity item 1), and
  show which tools hold a grant in `/permissions status` (the verdict already lists this as unaddressed).

## Clarity Issues

1. **Session option label.** `Allow bash for this session` (`src/permissions.rs:1721`) reads as a program name.
   Proposed: `Allow every bash command this session`, and for `edit`/`write` `Allow every edit this session` /
   `Allow every file write this session`. Keeps the option order and `/new` clearing. Longer by about 12
   columns; at 30 columns the option wraps or clips, so check the 30x10 layout (the earlier captures show it
   already does not fit at 30 columns: `vis/va/appr-30x10.ans`). **Suspected** misreading, **measured** length.
2. **Jargon in the dialog reason.** In `auto` mode a failed classifier shows `No System-1 classifier
   available (...)` or `System-1 classifier error (fail-closed): ...` to the user (`src/permissions.rs:1563,1586`),
   and the `permissionMode` setting says `auto (rules + System-1 classifier)` (`src/interactive/settings.rs:386`).
   Pi and the rest of the UI call this a "classifier" (`/permissions` text) or "decision model". Use "the safety
   classifier is unavailable, so asking you" and drop "System-1 ... (fail-closed)" from user-facing text.
   **Measured.**
3. **`/help` lists the wrong set.** `/permissions [mode]` is described as `unrestricted, ask, auto, read-only,
   reload` (`src/interactive.rs:2700`): `reload` is not a mode and `save` and `status` are missing, while the
   error text (`:1842`) and `PERMISSION_ARGS` (`:48`) list seven. Use one string built from `PERMISSION_ARGS`.
   **Measured.**
4. **Settings text names only writes and bash.** The `permissionMode` description says `ask (prompt
   writes/bash)` (`src/interactive/settings.rs:386`). In code `ask` prompts for every tool that is not in the
   read-only list, including MCP and extension tools and `edit` (`src/permissions.rs:1429-1440`). Say
   "any tool that changes something". The manual already says it properly: `ask before any tool that isn't
   read-only`. **Measured.**
5. **"ask mode" in the footer.** In other coding tools "ask mode" is a question-and-answer mode that cannot
   change files; here it means "asks before each change". Alternatives: `asks first` or `confirm mode`
   (the parser already accepts `confirm`, `prompt` as aliases, `src/permissions.rs:81`). The badge also does not
   say it is temporary or saved (the mode-change notice does, and was kept). **Suspected**; low cost to test with
   a naive walk. This is a wording question for the owner, not a bypass risk.
6. **One concept, several names.** The mode's aliases (`off`/`bypass` for unrestricted, `prompt`/`confirm`
   for ask, `classifier`/`smart` for auto, `readonly`/`read_only`) are accepted by `parse`
   (`src/permissions.rs:79-86`) but the footer, completions and help show only one name each. Harmless
   today; if the aliases are not documented they are dead surface. **Measured**, low value.
7. **Welcome screen never mentions permissions.** The first screen's hint row omits `/permissions`
   (`vis/rv/bash_401_100x30.ans`), and `unrestricted` is the default outside ACP. Whether to surface this
   at first run or change the default is a product decision for the owner. A safer default would only make
   approval harder to bypass, so it is not a bypass risk.

## Verdict: acceptable

The dialog itself is close to minimal: three options, one key to deny, previews before reasons, and the
previous round fixed the main wording. What remains is small: a redundant reason line, an arbitrary 8-row
preview cap that sends ordinary edits to Deny with no way to read the rest, and a session-grant label that
understates its reach. No structural simplification found.

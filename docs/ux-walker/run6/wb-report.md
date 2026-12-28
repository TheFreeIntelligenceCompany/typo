# Walker wb report (STORY-067 to 074, 076, 077)

Binary: typo 0.1.4 debug build in the sandbox, fullscreen mode, 100x30 plus 30x10 to 60x20 narrow checks. Captures are in /private/tmp/claude-501/s/838772252675/scratchpad/walk/wb. Model turns used: about 15 plus about 8 unintended goal-loop turns (see F-04).

| Story | Status |
|---|---|
| STORY-067 CLI hardening, exit codes | pass |
| STORY-068 /shells | pass (minor) |
| STORY-069 /hooks | partial (warning colour bug) |
| STORY-070 status line | pass |
| STORY-071 /todo /goal /loop | partial (/goal --max 3 bug, duplicate todo display) |
| STORY-072 /agent /mode | pass (minor) |
| STORY-073 FreePi commands | partial (signed-out paths only; no account) |
| STORY-074 /dream | partial (works, but needs typo on PATH) |
| STORY-076 guard-railed setup | fail (/new drops the ask mode) |
| STORY-077 resume flows | partial (steps 1-9 walked; step 8 approvals and step 10 not walked) |

## Findings

### F-01 (high, safety) /new and /clear reset a session-set permission mode
Expected (STORY-076 step 10, STORY-062): after /permissions ask then /new, approvals still apply. Actual: /permissions ask -> "Permissions mode: ask"; /new -> "Permissions mode: unrestricted"; a bash call then ran with no dialog. Capture: STORY-076-new-perm.txt, STORY-076-after-new.txt. Fix: carry the session's permission mode across /new (or at least tell the user it was reset). Files: src/interactive.rs (/new handler near line 1911), src/agent.rs permission state.

### F-02 (medium, visual) /hooks warning prints a literal "[38;2;128;128;0m"
Expected: yellow warning line. Actual: the ESC byte is stripped, so the text "[38;2;128;128;0m ! user settings: unknown hook event" appears, then a stray reset. Cause: src/interactive.rs ~1495 wraps warnings with canvas::warning() and then the whole text goes through printable(), which removes ESC. Capture: STORY-069-step2.txt. Fix: colour after sanitising, or let printable() keep SGR sequences.

### F-03 (medium) /goal --max 3 with no objective starts a goal
Expected: "Usage: /goal [--max N] <objective> | /goal status | /goal stop". Actual: goal mode starts with objective "--max 3" and spends model turns (also created a todo list about documentation). Capture: STORY-071-step2.txt. Fix: reject an empty objective after the --max option. Files: src/interactive.rs ~1689-1713.

### F-04 (low, unverified cause) typed lines during a running goal
While the F-03 goal was running, I typed /loop 5m, /loop foo and /loop 5m check git status. Two loops (cron-1, cron-2) ended up scheduled, both "check git status". Run alone, /loop 5m correctly says "Missing prompt after loop interval" and /loop foo gives the parse error. I could not tell whether cron-1 came from a queued line or the model's cron tool. Capture: STORY-071-goalstop.txt.

### F-05 (low, redundancy) /todo shows the list twice
/todo add prints a notice "Todos (0/1 done): ○ [t1] ..." and the persistent panel "☑ Todos (0/1): ..." with the same item right below it. Capture: STORY-071-step1.txt.

### F-06 (medium) /dream asks the model to run bare `typo dream --since 14d`
Expected: digest generated. Actual when typo is not on PATH: "/bin/bash: typo: command not found", model tells the user to "update Typo". The CLI itself works: `typo dream --since 24h --limit 3` prints a readable digest (STORY-074-cli.txt). Fix: embed the digest in the prompt or use std::env::current_exe(). Capture: STORY-074-dream.txt.

### F-07 (low) Built-in typo skill not visible
The welcome card lists "[Prompts] built-in /dream" but no [Skills] section or typo skill, so the catalog claim that the typo skill shows as "built-in" is unconfirmed. Ctrl+O at the prompt toggles "Tool output: expanded" (it is not a prompt/skill list). Capture: STORY-074-ctrlo.txt.

### F-08 (low) /usage signed out
Catalog expects "FreePi credits: not signed in..." before the session block. The visible part of the /usage output starts at "Session Info" (the top may be scrolled off in fullscreen). Not confirmed either way. Capture: STORY-073-usage.txt. Needs a live account to finish.

### F-09 (low) Esc in /resume search closes the picker
Story step 3 says Esc clears the query first. With query "goal" Esc closed the whole picker. Capture: see STORY-077 notes (no file; observed in session).

### F-10 (low, visual) Folder column misaligned for long cwd in /resume All folders
A row whose folder is /home/user/gone-worktree is printed as an absolute path (others use ~/w) and its title is cut at a different width than other rows. Capture: STORY-077-step4.txt.

### F-11 (low) Active agent mode not shown after /agent reviewer
Only a one-time "Agent mode: reviewer (project)" notice; footer does not show the mode. Capture: STORY-072-step3.txt.

### F-12 (low) /shells details
One-shell detail view hint always says "← to go back" even with a single shell; at 40x15 the "Started background shell ..." notice is clipped mid-sentence ("... run /shells to") under the drawer (STORY-068-narrow.txt). Stopping with x shows "Status: stopped" but runtime freezes at the stop time (fine).

### F-13 (info) /whats-new prints "Typo FreePi Harness v0.6.28" while the binary banner says typo 0.1.4. Capture: STORY-073-step1.txt.

### F-14 (low) Narrow 30x10: footer model name clipped to "openai/gpt" with no ellipsis; the 3-line status line takes most of the screen. Capture: STORY-072-narrow.txt.

## Per-story notes and flow log

STORY-067: all steps pass. Non-UTF-8 arg: "Error: argument 1 is not valid UTF-8", rc 1. `--provider`: "Error: Option --provider requires a value", rc 1. `--permission-mode bogus`: "Error: Invalid --permission-mode "bogus" (expected unrestricted, ask, auto, or read-only)", rc 1 (was unverified, now known). `--list-models | head -1`: first line only, no panic, rc 0. -p with a 30 s sleep: INT -> 130, TERM -> 143, HUP -> 129; no stray sleep left; the dream digest later showed the aborted bash calls were persisted. Steps needed: 5 as specified. Not walked: second Ctrl+C forcing exit; positional second prompt.

STORY-068: pass. Empty, start, drawer, x, stop all, unknown id all match the catalog text. Drawer shows status, runtime, command, framed output, hint. Hesitation: none. Info shown twice: footer "1 shell running (/shells)" and the "still running" notice (fine). Narrow 40x15 list view clips with "…" correctly.

STORY-069: /hooks empty and populated output match. PreToolUse block works: "● Bash echo hi; rm -rf /tmp/wbx / ✗ Blocked by team guard: rm -rf is not allowed", and the model relayed it. Hook line format: "PreToolUse [bash]  <cmd>  (user, 10s)". F-02 applies. /hooks extra-arg not walked.

STORY-070: pass. 3 lines shown, 4th dropped, ANSI green kept. A 10 s script: typo not slowed, no lines shown (nothing old to keep). Empty line row below the 3 lines at 100x30. Narrow 40x15 shows the same 3 lines uncut.

STORY-071: /todo add, list, clear work (F-05). /goal status prints "Active goal: ..." and "Continuations used: 0/3"; /goal stop prints "Goal mode stopped."; /goal alone prints "No active goal. Start one with `/goal <objective>` (optional `--max N`)."; /loop 5m <prompt> -> "Loop cron-3 scheduled [5m] (next in 300s): check git status"; /loop delete all -> "Deleted 1 loop job(s)." Loops are named cron-N, not the catalog's "Loop <id>". Step flow: needed 1 Esc to interrupt each goal run.

STORY-072: pass. Empty-state message not walked (a reviewer agent existed). Dialog and Enter work; /agent reviewer, /agent off ("Agent mode: default (off)"), /agent nosuch ("Agent mode `nosuch` not found. Available agents: reviewer") are now verified. /mode opens the same dialog. 30x10 clips rows with "…".

STORY-073: no FreePi account; nothing signed up. Walked signed-out paths: /free on -> "FreePi is not signed in yet. Run /login free-pi to connect your FreePi account."; /free off -> "Already in Normal Mode (openrouter/openai/gpt-4o-mini). Run /free on to switch to FreePi Mode."; /buy-credits, /redeem, /invite -> "Not signed in to FreePi. Run /login first."; /dashboard -> "FreePi Dashboard: https://freepi.ai/dashboard"; /tools -> "Tool output display mode: compact (usage: ...)"; /copy-code with no reply -> "No assistant message to copy code from" (differs from the catalog text). Needs a FreePi account: signed-in /free, /usage credits, ad banner, footer credits, /gift, /referrals, /close-other-session lease, /whats-new live data. Not walked: /copy-code 2 with a real code block.

STORY-074: see F-06, F-07. `typo dream --since 24h --limit 3` output sections: Tools, Failures that repeat, Shell commands run most, Identical shell commands, Largest single tool outputs, Where to look first. `typo dream --dir <empty>` -> "No sessions found in <dir> for that period. Try --since all or --dir." `typo dream --bogus` -> "Unknown option --bogus" plus usage.

STORY-076: trust prompt shows risk lines ("! 2 hook commands (PreToolUse, PostToolUse) that run on your machine", "! a status line command", "· 1 agent") and five options in the catalog order; the "parent folder" option prints an absolute path (/home/user/wb), not ~. "Don't trust this time" loads only user hooks; "Always trust" loads project hooks (3 hooks listed). /permissions ask works; bare /permissions text matches. /shells start with a write prompt: approval dialog "Allow write to health.txt? / ok / write requires approval in ask permission mode." with Allow once / for this session / Deny. Ctrl+L model modal: OpenRouter tab, search qwen narrows 431 -> 43; narrow 60x20 clips with "…". Not walked: switching model, /goal inside approvals, /session. Step 10 fails (F-01). Steps needed: about 14 versus 10 in the story.

STORY-077: sessions seeded in my own folder only (one copy with a missing cwd). /resume header "Select session   Current folder   Threaded   All names  (1/9)"; query narrows; Tab -> All folders with ~/w column; at 50 columns folder and counts vanish and the hint wraps to two lines; Ctrl+N with none named -> "No named sessions found. Press Ctrl+N to show all." in all-folder scope; Ctrl+D shows "Delete <path>? Enter confirm   Esc cancel" then "Session deleted" and the row disappears in place; selecting the missing-cwd session shows "Session cwd not found / cwd from session file does not exist / <path> / continue in current cwd / <cwd> / Yes No". Rename Ctrl+R dialog opens empty (not prefilled). Not walked: step 8 approvals after resume, step 10 return to original session, current-session accent colour.

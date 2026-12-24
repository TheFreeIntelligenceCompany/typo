# Topic 04 — Sessions, Tree Navigation, Compaction & Sharing

> **Topic ID:** `04-sessions-branching-and-export`
> **Scope:** Session lifecycle & persistence (`--no-session`, `-c`/`--continue`, `--session`, `--session-id`, `--session-dir`, `-n`/`--name`, `/name`, `/session`, `/new`, `/clear`), `/resume` (`-r`) Session Picker, `/tree` Session Tree Browser & double-`Esc`, `/fork`, `/clone` & CLI `--fork`, `/compact`, and `/export` / CLI `--export` / `/import` / `/share`.

---

### [TMP-04-1] Named Persistent Session Lifecycle, Live Stats, Reset & In-Memory Mode

- **Type:** Short
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Backend Rust engineer working on a payment-service refactor who wants isolated, inspectable sessions per ticket and an ephemeral scratchpad for quick one-off questions.
- **Goal:** Start a named session in a custom session directory with a deterministic ID, inspect live stats and rename it mid-turn, reset cleanly with `/new` and `/clear` while keeping the active model, test `--no-session` in-memory mode, and return to the saved session with `-c` / `--session`.
- **Entry:**
  1. `typo --session-dir ./tmp/sessions --session-id pay-402 -n "Retry backoff audit"`
  2. `typo --no-session`
  3. `typo -c` and `typo --session pay-402`
- **Keyboard path:** Type prompt → `Enter` → (while streaming) `/session` `Enter` → `/name Retry backoff + jitter` `Enter` → (after turn settles) `/new` `Enter` → `/clear` `Enter` → `Ctrl+D` → relaunch with `-c` / `--session`
- **Preconditions:**
  - Authenticated provider and default model configured (e.g., `anthropic/claude-sonnet-4-5`).
  - Current working directory is `/work/payments-api` with `./tmp/sessions` writable and containing no prior `pay-402` session.
- **Steps:**
  1. Launch `typo --session-dir ./tmp/sessions --session-id pay-402 -n "Retry backoff audit"`. Typo creates a Pi v3 JSONL session file inside `./tmp/sessions/` with ID `pay-402`, writes the initial `session_info` display name, and displays `Retry backoff audit` in footer Line 1 beside the cwd and git branch.
  2. Submit a prompt asking Typo to audit `src/retry.rs`. While the assistant turn is actively streaming, type `/session` and press `Enter`. Typo answers **immediately** from the live session journal (without waiting for the turn to settle), printing `Session Info`, `Name: Retry backoff audit`, `File: <abs>/tmp/sessions/...`, `ID: pay-402`, `Messages` (`Total`, `User`, `Assistant`, `Tools: N calls, M results`), `Tokens` (`Input`, `Cached (%)`, `Cache write`, `Output`), cache warming status, and cost breakdown.
  3. Still mid-turn, type `/name Retry backoff + jitter` and press `Enter`. Typo immediately updates the live session journal and prints `Session name set: Retry backoff + jitter`; footer Line 1 updates to the new name.
  4. Once the turn finishes, run `/name` with no arguments to verify it prints `Session name: Retry backoff + jitter`.
  5. Run `/new`. Typo fires `session_before_switch`, creates a fresh session in the same `./tmp/sessions` directory preserving the active provider and model (`anthropic/claude-sonnet-4-5`), clears the session name, and prints `New session`. Verify `/name` with no arguments now prints `Usage: /name <name>`.
  6. Run `/clear` (assuming no extension overrides `/clear`). Typo again fires `session_before_switch`, starts another fresh session preserving provider/model and session dir, and prints `Started new session`.
  7. Exit with `Ctrl+D` on the empty editor and launch `typo --no-session`. Run `/session` and verify `File: In-memory` appears and no `.jsonl` file is created on disk. Run `/new` and confirm the replacement session remains in-memory (`File: In-memory`).
  8. Exit and run `typo --session-dir ./tmp/sessions -c` to continue the latest session in `./tmp/sessions` for `/work/payments-api`, then exit and run `typo --session-dir ./tmp/sessions --session pay-402` to reopen the exact earlier session by ID prefix (or by full `.jsonl` path).
- **Ideal path:** Deterministic `--session-id` and `--session-dir` store the transcript where expected; `/session` and `/name` respond immediately even during streaming; `/new` and `/clear` reset conversation history without losing the active model or storage directory; `--no-session` stays strictly in memory across `/new`; and `-c` / `--session` reliably restore prior sessions.
- **Alternate paths:**
  - **Cross-project `--session <id>`:** Running `typo --session pay-402` from a different project directory resolves the session in another project and prompts: `Session found in different project: /work/payments-api` / `Fork this session into current directory? [y/N]`. Answering `y` switches internally to a fork into the current directory; pressing `Enter` or `n` prints `Aborted.` and exits cleanly.
  - **Extension-overridden `/clear`:** If a loaded JS/TS extension registers its own `/clear` command, Typo yields `/clear` to the extension instead of running the built-in reset, while `/new` remains built-in.
  - **Environment-configured session dir:** Setting `TYPO_SESSION_DIR` (or fallback `PI_CODING_AGENT_SESSION_DIR`) or `sessionDir` in `settings.json` sets the storage directory without passing `--session-dir`.
- **Edge cases:**
  - Reusing an existing ID via `typo --session-dir ./tmp/sessions --session-id pay-402` when that session already exists returns `Session already exists with id 'pay-402'`.
  - Combining `--session-id` with `--session`, `--continue`, or `--resume` exits immediately with `Error: --session-id cannot be combined with ...`.
  - Passing whitespace-only `-n "   "` fails startup with `Error: --name requires a non-empty value`.
  - Passing an unknown prefix to `--session nonexistent-999` prints `No session found matching 'nonexistent-999'`.
  - If a `session_before_switch` extension hook returns `{ cancel: true }`, `/new` and `/clear` abort cleanly and print `New session cancelled`.
- **Walk mode:** `CLI + Interactive TUI (Fullscreen)`

---

### [TMP-04-2] Searching, Organizing, Pruning & Resuming Sessions in the `/resume` (`-r`) Picker

- **Type:** Long
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Staff engineer juggling six repositories and dozens of past debugging threads who needs to locate an old migration thread, clean up stale drafts, rename an active session, and reopen a session whose temporary worktree folder was deleted.
- **Goal:** Exercise every filter, sort, display toggle, inline rename, guarded deletion, and missing-workspace fallback in the interactive Session Picker via both `typo -r` and in-session `/resume`.
- **Entry:**
  1. `typo -r` (startup picker)
  2. `/resume` from inside an active interactive session
- **Keyboard path:** `typo -r` → `Tab` → `Ctrl+S` → `Ctrl+N` → `Ctrl+P` → type `re:pg_stat|vacuum` → `Ctrl+U` → type `"deadlock fix"` → `Ctrl+W` → `Esc` → (inside active session) `/resume` → `Ctrl+R` → edit name → `Enter` → `Ctrl+D` on active session → `Down` → `Ctrl+D` → `Enter` → select deleted-cwd session → `Enter` → `Enter` (`Yes`)
- **Preconditions:**
  - Multiple saved sessions exist across `/work/service-a` (including threaded parent/child forked sessions, named and unnamed sessions, and an empty `(no messages)` session) and `/work/deleted-worktree` (a directory that has since been removed from disk).
  - User is currently in `/work/service-a`.
- **Steps:**
  1. Run `typo -r` from `/work/service-a`. Typo opens the **Resume Session** picker before loading project resources. The header reads `Resume Session (Current Folder)` with `◉ Current Folder | ○ All  Name: All  Order: forks nested` at the right (updated 2026-12-06), with `Search: ` below it, threaded sessions indented under their parent family sorted by most recent descendant activity, and footer hints showing `Tab folders   ^S sort   ^N named   ^P path` and `^D delete` (note: `^R rename` is **not** shown at startup because no session is active yet).
  2. Press `Tab` to toggle scope from `Current folder` to `All folders`; sessions from other repositories (including `/work/deleted-worktree`) load into the list and cursor resets to the top.
  3. Press `Ctrl+S` twice to cycle sort mode from `Threaded` → `Recent` → `Fuzzy` (and once more back to `Threaded`), verifying the header updates and flat vs indented ordering changes accordingly.
  4. Press `Ctrl+N` to toggle `All names` → `Named`, hiding unnamed sessions (those showing their first user message or `(no messages)`). Press `Ctrl+N` again to show all sessions.
  5. Press `Ctrl+P` to toggle file path mode; rows switch from display names/first messages to full `.jsonl` file paths so the engineer can inspect exact storage locations. Press `Ctrl+P` again to restore friendly titles.
  6. Test search modes:
     - Type `re:pg_stat|vacuum` to run a case-insensitive regex filter across session names, paths, and messages.
     - Press `Ctrl+U` to clear the search query.
     - Type `migration "deadlock fix"` to combine fuzzy word matching with an exact whitespace-normalized phrase match.
     - Press `Ctrl+W` to erase the last query word, then `Ctrl+U` to clear.
  7. Press `Esc` to cancel startup selection. Typo prints `No session selected` and exits cleanly without starting a session.
  8. Start a normal session (`typo`), send one message so it is persisted, and run `/resume`. Notice the footer now includes `^R rename` alongside `^D delete`.
  9. Highlight the currently active session and press `Ctrl+R`. The inline **Rename Session** prompt opens prefilled with the current name (if any). Use `Home`/`End`/`Left`/`Right` and `Ctrl+W` to edit it to `Active triage`, then press `Enter`. The picker rescans and displays `Active triage` immediately (and updates the live active session name).
  10. Still highlighting the active session, press `Ctrl+D` to attempt deletion. Typo checks file identity (`dev`/`ino` on Unix, volume serial + file index on Windows), rejects the deletion, and displays `Cannot delete the currently active session` in the picker status line.
  11. Press `Down` to select an obsolete inactive session and press `Ctrl+D`. Typo prompts `Delete <path>?` inline. Press `Enter` to confirm. Typo prefers the `trash` CLI (printing `Session moved to trash`) and falls back to `fs::remove_file` (`Session deleted`) if `trash` is unavailable, then rescans the list.
  12. Press `Tab` to switch to `All folders`, select the session originally recorded in `/work/deleted-worktree`, and press `Enter`. Because the recorded cwd no longer exists, Typo opens the **Session cwd not found** dialog: `cwd from session file does not exist / /work/deleted-worktree / continue in current cwd / /work/service-a` with choices `Yes` / `No`.
  13. Select `Yes` and press `Enter`. Typo loads the session in `/work/service-a`, redraws the transcript, and prints `Resumed session in current cwd`.
- **Ideal path:** The engineer filters across all folders with regex and quoted phrases, inspects file paths, renames a session inline, safely prunes an obsolete transcript while blocked from deleting the active one, and smoothly falls back to the current directory when resuming a session from a removed worktree.
- **Alternate paths:**
  - **Startup missing-cwd dialog:** Selecting the `/work/deleted-worktree` session directly from `typo -r` shows the same missing-cwd message with `Continue` / `Cancel` options instead of `Yes` / `No`; choosing `Cancel` exits startup without opening the session.
  - **In-session `No` on missing cwd:** Selecting `No` (or pressing `Esc`) in the `Session cwd not found` dialog aborts the switch, restores the fullscreen transcript, and prints `Resume cancelled`.
  - **Deleting with `Ctrl+Backspace`:** Pressing `Ctrl+Backspace` deletes the highlighted session only when the search query is empty (`DeleteSessionIfQueryEmpty`); when a query is present, it avoids accidentally deleting a session while editing search text.
  - **Renaming an inactive session:** Pressing `Ctrl+R` on a non-active session loads that `.jsonl` file, appends the `session_info` rename entry on disk, and refreshes the picker without switching away from the active session.
- **Edge cases:**
  - Typing an incomplete/invalid regex like `re:[` displays `No matching sessions` cleanly without crashing.
  - Submitting an empty or whitespace-only name in the `Rename Session` input is ignored until non-empty text is entered or `Esc` cancels.
  - If the target `.jsonl` file is replaced on disk while the delete confirmation prompt is open, Typo detects the identity mismatch and aborts with `Session file changed during confirmation` (or `Session file changed while moving it to trash`).
  - If a `session_before_switch` extension hook cancels the resume, Typo prints `Resume cancelled` and remains in the existing session.
- **Walk mode:** `CLI + Interactive TUI (Fullscreen)`

---

### [TMP-04-3] Branching, Labeling, Filtering & Summarizing Handoffs in the `/tree` Browser

- **Type:** Long
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Systems developer exploring two competing caching architectures (LRU vs S3-FIFO) inside a single long session who wants to label checkpoints, prune noisy tool outputs while browsing, fold dead-end branches, and carry a tailored summary back to an earlier decision point.
- **Goal:** Open `/tree` via both the double-`Esc` shortcut and slash command, navigate/fold branches, toggle timestamps and filter modes, add/remove labels, copy a node's text, and switch branches both with and without custom LLM branch summarization.
- **Entry:** Empty prompt editor in a multi-branch interactive session → press `Esc` twice within 500ms (or type `/tree` `Enter`).
- **Keyboard path:** `Esc` `Esc` → `Ctrl+T` → `Ctrl+U` → `Ctrl+A` → `Ctrl+D` → `Up`/`Down` → `Alt+Left` (fold) → `Alt+Right` (unfold) → `Shift+L` → type `baseline-bench` → `Enter` → `Shift+T` → `Ctrl+L` → `Ctrl+D` → type `lru` → `Esc` → `Up` to branch point → `Ctrl+X` → `Enter` → select `Summarize with custom prompt` → type instructions → submit
- **Preconditions:**
  - Active session has at least 6 turns including tool calls (`toolResult` entries), a model change (`model_change` settings entry), and an existing branch split where the active leaf is marked with `*`.
  - Default setting `doubleEscapeAction` is `"tree"`, `treeFilterMode` is `"default"`, and `branchSummary.skipPrompt` is `false`.
- **Steps:**
  1. On an empty prompt editor, press `Esc` twice within 500ms. Typo invokes `/tree` and opens the **Session Tree** browser showing `Session Tree   default`, `Search: `, indented branch entries, and `*` beside the currently active leaf.
  2. Cycle and jump between filter modes to inspect the tree structure:
     - Press `Ctrl+T` (`no-tools`) to hide `toolResult` noise while keeping user/assistant/summary nodes.
     - Press `Ctrl+U` (`user-only`) to scan only user prompts.
     - Press `Ctrl+A` (`all`) to reveal hidden settings entries (`model_change`, `thinking_level_change`, `label`, `session_info`).
     - Press `Ctrl+O` / `Ctrl+Shift+O` to step forward/backward through all five modes, then press `Ctrl+D` to return to `default` (pressing the active mode's shortcut again also toggles back to `default`).
  3. Navigate to a fork node that has multiple child branches and press `Alt+Left` (macOS `Option+Left`, or `Ctrl+Left`). Typo folds its descendants and prefixes the row with `⊞ `. Press `Alt+Left` again on a non-branching child to jump up to the nearest parent fork; press `Alt+Right` (`Option+Right` / `Ctrl+Right`) to unfold `⊞ ` or jump down to the first child fork.
  4. Highlight the pre-experiment benchmark entry and press `Shift+L`. Typo opens the inline input dialog `Label (empty to remove):`. Type `baseline-bench` and press `Enter`. Typo appends a `label` entry to the session, refreshes the tree, and renders `[baseline-bench]` next to the entry.
  5. Press `Shift+T` to toggle label timestamps on; the badge expands to `[baseline-bench · <ISO-timestamp>]`. Press `Ctrl+L` (`labeled-only`) to verify only labeled milestones appear, then press `Ctrl+L` again (or `Ctrl+D`) to return to `default`.
  6. Type `lru` into live search to filter rows by word match across text and labels (folded subtrees automatically expand while searching). Press `Esc` once: Typo clears the search query and folds **without** closing the tree browser. (Pressing `Esc` a second time with an empty query closes `/tree`.)
  7. Highlight an earlier assistant entry (or user entry) on the alternative branch and press `Ctrl+X` to copy that entry's text to the system clipboard.
  8. Press `Enter` on an earlier branch node (not the `*` active leaf). Typo opens the **Summarize branch?** chooser with three options: `No summary`, `Summarize`, and `Summarize with custom prompt`.
  9. Select `Summarize with custom prompt` and press `Enter`. Typo opens the multiline editor titled `Custom summarization instructions`. Enter `Preserve benchmark latency numbers and rejected lock-free assumptions`, then submit.
  10. Typo displays the branch summarization progress status (`Summarizing...`, or `Retrying (N/M) in Xs... (escape to cancel)` if a transient provider error triggers retry backoff). When finished, Typo appends a `branch_summary` entry, navigates the session leaf, rebuilds history and model/thinking loadout for that point in the tree, redraws the transcript, and prints `Navigated to selected point`.
  11. Open `/tree` again, navigate to an earlier **user** message node, select `No summary`, and confirm. Typo rewinds the leaf to that user message's parent and populates the prompt editor draft with that user message's text (provided the editor had no existing draft), ready to revise and resend.
- **Ideal path:** Double-`Esc` gives instant access to the session tree; filtering, folding, labeling, and timestamp toggles keep large trees readable; and switching branches either rewinds cleanly (`No summary`) or injects a focused LLM `branch_summary` capturing insights from the abandoned branch.
- **Alternate paths:**
  - **Skip summary prompt:** When `branchSummary.skipPrompt` is `true` in `settings.json`, pressing `Enter` on a node navigates immediately with no summary chooser.
  - **Removing a label:** Pressing `Shift+L` on a labeled entry, clearing the prefilled text, and pressing `Enter` writes an empty `label` entry that removes the `[label]` badge.
  - **Double-`Esc` configured to `fork` or `none`:** If `doubleEscapeAction` is set to `"fork"` in `/settings`, double-`Esc` opens `/fork` instead of `/tree`; if `"none"`, double-`Esc` does nothing.
  - **Cancelling summarization mid-flight:** Pressing `Esc` while the LLM is generating a branch summary (or during a retry countdown) aborts the request, prints `Branch summarization cancelled`, and returns to the tree browser at the previously selected node.
- **Edge cases:**
  - Running `/tree` in a brand-new empty session prints `No entries in session` and returns to the editor without opening the tree UI.
  - Pressing `Enter` on the already-active `*` leaf closes the browser and prints `Already at this point`.
  - Pressing `Esc` in the `Summarize branch?` dialog returns to the tree browser with the cursor preserved on the same entry rather than exiting `/tree` completely.
  - If an extension's `session_before_tree` hook returns `{ cancel: true }`, Typo prints `Navigation cancelled` and leaves the active leaf unchanged.
- **Walk mode:** `Interactive TUI (Fullscreen)`

---

### [TMP-04-4] Spawning Parallel Experiments with `/fork`, `/clone` & CLI `--fork`

- **Type:** Medium
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Frontend/CLI developer who has established shared context over five turns and wants to split into separate session files to test two prompt approaches without mutating the original transcript.
- **Goal:** Fork from a prior user message into an editable draft with `/fork`, duplicate the current leaf intact with `/clone`, fork directly from the CLI with `--fork`, and verify empty-session and CLI flag conflict error handling.
- **Entry:**
  1. `/fork` and `/clone` inside an interactive session
  2. `typo --fork <session-id-prefix-or-path>` from the shell
- **Keyboard path:** (empty session) `/fork` `Enter` → `/clone` `Enter` → (after 3 turns) `/clone` `Enter` → `/fork` `Enter` → `Up` (select Message 2 of 3) → `Enter` → edit prefilled draft → `Enter` → `Ctrl+D` → `typo --fork <id>`
- **Preconditions:**
  - Authenticated provider/model active.
  - Starts in a brand-new empty session for step 1, then progresses through 3 user/assistant turns.
- **Steps:**
  1. In a brand-new empty session (before sending any prompt), run `/fork`. Typo prints `No messages to fork from`. Run `/clone`. Typo prints `Nothing to clone yet`.
  2. Complete three user/assistant turns (e.g., Turn 1: repo overview, Turn 2: `Implement parser using regex`, Turn 3: follow-up tests).
  3. Run `/clone`. Typo fires `session_before_fork` (with clone flag), copies the current branch up to the active leaf into a new `.jsonl` session file linked to the parent session, switches into the clone, and prints `Cloned to new session`. The original session file remains untouched at its leaf.
  4. Run `/fork`. Typo opens the **Fork from Message** picker displaying each user message with a `Message N of M` subtitle and the latest message (`Message 3 of 3`) pre-selected.
  5. Press `Up` to highlight `Message 2 of 3` (`Implement parser using regex`) and press `Enter`. Typo fires `session_before_fork`, creates a new branched session whose leaf is the entry immediately preceding Turn 2, switches into the forked session, redraws the transcript (showing only Turn 1), pre-fills the prompt editor draft with `Implement parser using regex` (normalizing `\r\n`/`\r` to `\n` and tabs to 4 spaces), and prints `Forked to new session`.
  6. Edit the prefilled draft to `Implement parser using a recursive-descent tokenizer` and press `Enter` to run the alternative experiment on the new branch.
  7. Exit Typo (`Ctrl+D`), note the original session's ID prefix from the exit resume hint or `/session`, and run `typo --fork <id-prefix>` from the terminal (or `typo --fork ./path/to/session.jsonl`). Typo resolves the source session, creates a brand-new forked `.jsonl` file in the current project's session directory (recording `parentSession`), and opens the interactive TUI ready for new turns without modifying the parent file.
- **Ideal path:** `/clone` creates an exact checkpoint copy at the current leaf; `/fork` rewinds to a chosen prior prompt and loads it straight into the editor for immediate revision; and CLI `--fork` lets the developer branch any saved transcript directly from the shell, while empty sessions fail gracefully with clear messages.
- **Alternate paths:**
  - **Cancelling `/fork` picker:** Pressing `Esc`, `Ctrl+C`, or `Ctrl+D` inside `Fork from Message` returns cleanly to the active session and restores the fullscreen transcript without creating a file.
  - **Cross-project CLI `--fork`:** Running `typo --fork <id-prefix>` for a session belonging to another repository resolves the path directly and forks it into the current working directory without prompting `[y/N]` (unlike `--session`), since forking was explicitly requested.
  - **Wrapping navigation:** Pressing `Down` on the last message in `Fork from Message` wraps to `Message 1 of M` (and `Up` on Message 1 wraps to `Message M of M`).
- **Edge cases:**
  - Combining `--fork` with `--session`, `--continue`, `--resume`, or `--no-session` exits immediately before startup with `Error: --fork cannot be combined with <flags>`.
  - Passing an unmatched selector to `typo --fork deadbeef999` prints `No session found matching 'deadbeef999'`.
  - If an extension's `session_before_fork` hook returns `{ cancel: true }`, `/fork` prints `Fork cancelled` and `/clone` prints `Clone cancelled` without switching sessions.
- **Walk mode:** `Interactive TUI (Fullscreen) + CLI`

---

### [TMP-04-5] Manual Context Compaction with Custom Instructions (`/compact`)

- **Type:** Short
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** DevOps engineer deep into a long debugging session whose context window utilization in the footer has climbed above 75% (warning color) and who wants to free headroom while preserving exact error stack traces and file paths.
- **Goal:** Trigger manual `/compact` with custom retention instructions, observe progress and token/cost delta feedback, and verify behavior on small or already-compacted sessions.
- **Entry:** Interactive TUI session with substantial conversation history (e.g., 12+ turns and large tool outputs).
- **Keyboard path:** `/compact Keep all failing cargo test names and Dockerfile line numbers verbatim` `Enter` → (inspect output & footer) → `/compact` `Enter`
- **Preconditions:**
  - Active model with a configured context window (e.g., 200k tokens) and `showCacheMissNotices` enabled (default) so compaction cost notices render in the TUI.
  - Footer Line 2 shows elevated context usage (e.g., `78%/200k` highlighted in warning color; `>90%` renders in error color).
- **Steps:**
  1. Type `/compact Keep all failing cargo test names and Dockerfile line numbers verbatim` and press `Enter`.
  2. Typo enables the terminal progress indicator (`set_terminal_progress(true)`), sends the conversation slice and custom instructions to the active model to generate a structured compaction summary, and appends a `compaction` entry to the session transcript.
  3. When compaction finishes, Typo clears the terminal progress indicator and prints the exact token reduction line: `Compacted <tokensBefore> tokens to approximately <estimatedTokensAfter>`.
  4. Because `showCacheMissNotices` is enabled in TUI mode, Typo also emits a formatted compaction usage/cost notice (`Compaction ... $X.XXXX`) via `show_compaction_cost`.
  5. Verify footer Line 2 updates to reflect the sharply reduced context percentage (dropping back below the `70%` warning threshold) and subsequent turns retain the preserved `cargo test` names and `Dockerfile` line numbers from the summary.
  6. Immediately run bare `/compact` (with no custom instructions) before adding new turns. Typo detects no new uncompacted context and reports `Already compacted`.
- **Ideal path:** Custom instructions guide the summary so critical artifacts survive compaction; Typo surfaces both the token delta and compaction cost clearly; and context utilization drops immediately so the debugging session can continue smoothly.
- **Alternate paths:**
  - **Bare `/compact`:** Running `/compact` without arguments uses Typo's default summarization instructions once enough uncompacted messages exist.
  - **Mid-turn submission:** Typing `/compact` and pressing `Enter` while the assistant is still streaming defers `/compact` into `pending_commands` and runs it automatically as soon as the current turn settles (whereas `Alt+Enter` queues it as a follow-up prompt instead).
  - **Auto-compaction:** If the user skips manual `/compact` and context exceeds the auto-compaction threshold (when `compaction.enabled` is `true` in `/settings`), Typo automatically runs compaction (`compaction_start` / `compaction_end`) and retries or continues seamlessly.
- **Edge cases:**
  - Running `/compact` on an empty or very short session returns `Nothing to compact (session too small)` without modifying the transcript.
  - Pressing `Esc` during manual compaction aborts the summarization request, emits a manual compaction failure/aborted event, clears the terminal progress indicator, and leaves the pre-compaction history intact.
  - If `showCacheMissNotices` is turned off in `/settings`, the `Compacted X tokens to approximately Y` line still prints, while the supplementary cost notice is suppressed.
- **Walk mode:** `Interactive TUI (Fullscreen)`

---

### [TMP-04-6] Exporting, Importing & Sharing Sessions (`/export`, `--export`, `/import`, `/share`)

- **Type:** Medium
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Tech lead who just completed a root-cause investigation and wants to archive both a readable HTML report and raw JSONL backup, hand the JSONL to a teammate to import locally, and publish a shareable link via Radius or a secret GitHub Gist.
- **Goal:** Export sessions in both `.html` and `.jsonl` formats interactively and via CLI `--export`, import a `.jsonl` transcript with confirmation, and exercise `/share` including missing/unauthenticated `gh` precondition checks.
- **Entry:**
  1. In-session `/export`, `/import`, and `/share`
  2. Headless CLI `typo --export <session.jsonl> [output.html] [--use-theme <theme>]`
- **Keyboard path:** `/export` `Enter` → `/export ./incident-412.jsonl` `Enter` → `/share` `Enter` → `/import ./incident-412.jsonl` `Enter` → `Enter` (`Yes`) → `Ctrl+D` → `typo --export ./incident-412.jsonl ./incident-412.html --use-theme nord`
- **Preconditions:**
  - Active interactive session with completed messages and tool calls.
  - Writable current directory for export outputs.
  - For `/share` tests: test both without a stored Radius token (checking `gh` installed/authenticated vs missing/logged-out) and with a stored Radius token.
- **Steps:**
  1. Inside the interactive session, run bare `/export`. Typo exports the session to a self-contained HTML file (default filename in cwd, applying `--use-theme` if set) and prints `Session exported to: <path>.html`.
  2. Run `/export ./incident-412.jsonl`. Because the path ends with `.jsonl`, Typo writes the raw session JSONL instead of HTML and prints `Session exported to: ./incident-412.jsonl`.
  3. Run `/share` with **no** Radius token stored in `auth.json`:
     - Typo writes the active branch JSONL into a temporary directory (`pi-share`), checks for a valid Radius token, finds none, and falls back to GitHub Gist mode.
     - Typo runs `gh auth status`. When `gh` is installed and authenticated, Typo renders `session.html` into the temp dir, shows `Creating gist...`, runs `gh gist create --public=false session.html`, parses the gist ID, and prints:
       - `Share URL: https://pi.dev/session/#<gist-id>` (respecting `PI_SHARE_VIEWER_URL` if set)
       - `Gist: https://gist.github.com/.../<gist-id>`
  4. In a fresh session (or teammate's machine), run `/import ./incident-412.jsonl`. Typo opens the confirmation dialog: `Import session` / `Replace current session with ./incident-412.jsonl?` with choices `Yes` / `No`.
  5. Select `Yes` and press `Enter`. Typo fires `session_before_switch`, copies/imports the JSONL into the current session directory, checks the session's recorded `cwd` (showing the `Session cwd not found` `Yes`/`No` dialog if the original workspace doesn't exist on this machine), switches into the imported session, redraws the transcript, and prints `Session imported from: ./incident-412.jsonl`.
  6. Exit Typo and run the headless CLI exporter: `typo --export ./incident-412.jsonl ./incident-412.html --use-theme nord`. Typo renders the Nord-themed self-contained HTML without launching the TUI, prints `Exported to: ./incident-412.html`, and exits with code `0`.
- **Ideal path:** Interactive `/export` seamlessly handles both `.html` and `.jsonl` by extension; headless `typo --export` generates themed HTML reports for CI/docs; `/import` protects the active session behind an explicit confirmation before loading; and `/share` automatically chooses Radius or a secret GitHub Gist and prints a clickable share URL.
- **Alternate paths:**
  - **Radius sharing:** When a valid `radius` OAuth/API token is stored in `auth.json`, `/share` skips `gh` entirely, shows `Uploading to Radius...`, POSTs `session.jsonl` (`Content-Type: application/x-ndjson`) via `curl` to `https://radius.pi.dev/v1/artifacts?visibility=organization&title=Pi+session`, and prints `Share URL: <canonical_url>`.
  - **Custom share viewer:** Setting `PI_SHARE_VIEWER_URL=https://internal.example.com/sessions/` changes the printed gist viewer prefix to `Share URL: https://internal.example.com/sessions/#<id>`.
  - **Cancelling `/import`:** Choosing `No` or pressing `Esc` in the `Import session` confirmation dialog leaves the active session untouched and prints `Import cancelled`.
  - **CLI `--export` default output path:** Omitting `[output.html]` in `typo --export ./incident-412.jsonl` derives an `.html` filename automatically and prints `Exported to: <derived-path>.html`.
- **Edge cases:**
  - Running `/import` without a path prints `Usage: /import <path.jsonl>`.
  - Running `/share` without a Radius token when `gh` is not installed returns `GitHub CLI (gh) is not installed. Install it from https://cli.github.com/` before exporting HTML.
  - Running `/share` without a Radius token when `gh` is installed but not signed in returns `GitHub CLI is not logged in. Run 'gh auth login' first.`.
  - Interrupting the Radius upload or `gh gist create` command cleans up the temporary directory and prints `Share cancelled`.
  - Running `typo --export ./missing.jsonl` prints `Error: ...` and exits with a non-zero status code.
  - If `session_before_switch` cancels an `/import` (or the user selects `No` on a missing-cwd fallback during import), Typo prints `Import cancelled` and stays in the existing session.
- **Walk mode:** `Interactive TUI (Fullscreen) + CLI`

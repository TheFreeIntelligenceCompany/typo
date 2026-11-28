# Topic 03: Interactive TUI Editor, Streaming Turns & Shortcuts

> **Topic ID:** `03-interactive-conversation-and-editor`
> **Scope:** Interactive prompt editor, streaming turns against an OpenAI-compatible provider, footer telemetry, clean exit paths, multi-line editing & kill-ring/undo, bracketed paste collapsing, slash/`@`/`Tab` autocomplete, live mid-turn steering/follow-up/dequeue/immediate commands/abort, inline `!`/`!!` shell execution, fullscreen viewport navigation & transcript search, tool/thinking toggles, and built-in help/discovery/keybinding reload flows.
> **Primary sources:** `src/interactive.rs`, `src/turn_input.rs`, `src/editor.rs`, `src/editor_layout.rs`, `src/editor_viewport.rs`, `src/editor_completion.rs`, `src/editor_completion/paths.rs`, `src/transcript_search.rs`, `src/footer.rs`, `src/user_bash.rs`, `src/keybindings.rs`, `src/keybinding_config.rs`, `src/terminal.rs`.

---

### [TMP-03-1] Core Interactive Turn, Footer Telemetry, `/copy` & Clean Exit Paths

- **Type:** Short
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Backend Rust engineer starting an interactive coding session in a local repository against a local OpenAI-compatible endpoint.
- **Goal:** Send a single prompt, watch the response stream live into the fullscreen canvas, verify token/cost/model telemetry in the footer, copy the assistant's reply to the clipboard, and exit cleanly with a resume hint.
- **Entry:** `typo` launched in an interactive TTY (`>= 80x24`, default fullscreen mode) with a configured mock OpenAI-compatible provider and active model.
- **Keyboard path:** Type prompt → `Enter` → wait for stream completion → type `/copy` → `Enter` → type `/exit` → `Enter` (alternates: `/quit`, `/q`, `Ctrl+D` on empty draft, double-`Ctrl+C` within 500 ms).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` with `models.json` defining a local mock OpenAI-compatible server (`openai-completions` protocol, e.g., `http://127.0.0.1:<port>/v1`, model `mock-gpt`, context window `128000`, non-zero input/output pricing) and `settings.json` setting `defaultProvider`, `defaultModel`, and `theme: "obsidian"`.
  - Mock SSE server returns streamed `chat.completion.chunk` deltas plus a final `usage` object (`prompt_tokens`, `completion_tokens`).
  - `TYPO_SKIP_ONBOARDING=1` set (or `theme` already saved in `settings.json`); workspace is an initialized git repo on branch `main`.
- **Steps:**
  1. Launch `typo` inside the workspace directory.
  2. Verify the fullscreen alternate screen (`\x1b[?1049h`) renders the Welcome Card (`╭─╮│╰─╯`) showing `Directory:`, `Model: ● <provider>/mock-gpt`, `Theme: obsidian (run /theme to change)`, and the bordered prompt editor above the 2-line footer:
     - Footer Line 1: `~/<workspace> (main)` (cwd with `~` abbreviation and current git branch).
     - Footer Line 2: zeroed token stats on the left and `(<provider>) mock-gpt` (plus `• <thinking>` if reasoning enabled) on the right.
  3. Type `Summarize the crate layout in two bullet points.` and press `Enter`.
  4. Observe the submitted user prompt appear in the transcript above the live prompt frame, the working spinner animate while SSE chunks arrive, and streamed assistant text flush line-by-line above the editor.
  5. When the stream completes, inspect Footer Line 2: verify `↑<in> ↓<out>` token counts, `$<cost>`, and `<pct>%/128k` context utilization update to reflect the mock server's reported usage.
  6. Type `/copy` and press `Enter`.
  7. Verify Typo copies the last assistant message text to the system clipboard and prints `Copied last agent message to clipboard`.
  8. Type `/exit` and press `Enter`.
  9. Verify Typo fires `session_shutdown` (`reason: "quit"`), restores the primary terminal screen (`\x1b[?1049l`) and keyboard protocol (`\x1b[<u`), prints the exit transcript (when `fullscreenExitTranscript` is enabled), and prints `To resume this session: typo --session '<path>.jsonl'` on stdout before exiting with code `0`.
- **Ideal path:** Prompt streams cleanly with live line flushes, footer telemetry accurately reflects token counts, cost, context percentage, and active model, `/copy` confirms clipboard copy, and `/exit` restores the terminal cleanly with a valid resume command pointing to the saved JSONL file.
- **Alternate paths:**
  - **Slash aliases `/quit` and `/q`:** Typing `/quit` + `Enter` or `/q` + `Enter` executes the exact same clean shutdown path as `/exit`.
  - **Empty-editor `Ctrl+D`:** With an empty editor buffer, pressing `Ctrl+D` triggers `app.exit`, cleanly shutting down and printing the resume hint.
  - **Double-`Ctrl+C` exit:** Pressing `Ctrl+C` once on an empty editor shows/arms the exit window; pressing `Ctrl+C` a second time within `500 ms` cleanly exits Typo with terminal restoration and resume hint.
  - **`Ctrl+X` shortcut copy:** Pressing `Ctrl+X` with no mouse text selected invokes `EditorEvent::CopyMessage` (same handler as `/copy`) and prints `Copied last agent message to clipboard`.
  - **In-memory session (`--no-session`):** Exiting cleanly suppresses the `To resume this session:` line because no JSONL file exists on disk.
- **Edge cases:**
  - Running `/copy` before any assistant turn has completed prints `No agent messages to copy yet.` without crashing or overwriting the clipboard.
  - Pressing `Ctrl+D` when the editor contains text deletes the character forward under the cursor (`tui.editor.deleteCharForward`) instead of exiting.
  - Pressing `Ctrl+C` once when the editor contains a draft clears the draft (`app.clear`) rather than exiting; a second `Ctrl+C` after more than `500 ms` does not exit.
  - Context utilization exceeding `70%` highlights the percentage in warning color, and exceeding `90%` highlights it in error color; on narrow terminals, Footer Line 2 drops the `(<provider>)` prefix or truncates left stats with `...` rather than wrapping.
- **Walk mode:** Automated PTY walk (`pty` harness at `100x30`) connected to a local Python/Rust mock OpenAI SSE HTTP server, asserting ANSI screen frames, clipboard mock/helper output, terminal restore sequences, exit code `0`, and persisted `.jsonl` entries.

---

### [TMP-03-2] Multi-Line Editing, Word/Line Navigation, Kill Ring, Undo & Bracketed Paste

- **Type:** Medium
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Staff engineer composing a structured multi-line refactoring prompt containing a pasted stack trace.
- **Goal:** Draft and refine a multi-line prompt entirely inside Typo's TUI editor using line breaks, Emacs/word navigation, line kills, kill-ring yank, undo, and bracketed paste collapsing without accidentally submitting early.
- **Entry:** Idle fullscreen `typo` interactive editor with mock OpenAI provider configured.
- **Keyboard path:** Type line 1 → `Shift+Enter` → type line 2 → `Ctrl+J` → type line 3 → `Ctrl+A` → `Alt+Right` → `Alt+Right` → `Ctrl+K` → `Ctrl+E` → `Ctrl+U` → `Ctrl+Y` → `Ctrl+-` → bracketed paste (`\x1b[200~...\x1b[201~`) → `Enter`.
- **Preconditions:**
  - Interactive `typo` session running in a Kitty-capable or `modifyOtherKeys`-capable PTY (so `Shift+Enter` is distinguishable from `Enter`; `Ctrl+J` works universally).
  - Mock OpenAI server records the exact `messages[...].content` received on submission so paste expansion can be verified.
- **Steps:**
  1. Type `Refactor the parser module:` and press `Shift+Enter` to insert a newline without submitting.
  2. Type `- preserve existing error variants` and press `Ctrl+J` to insert a third line.
  3. Type `temporary draft note keep this tail` on line 3.
  4. Press `Ctrl+A` to jump to the start of line 3, then press `Alt+Right` twice to move word-by-word past `temporary draft`.
  5. Press `Ctrl+K` (`tui.editor.deleteToLineEnd`) to kill ` note keep this tail` into the kill ring; verify only `temporary draft` remains on line 3.
  6. Press `Ctrl+E` to confirm cursor is at end-of-line, then press `Alt+Left` to step back to `draft`.
  7. Press `Ctrl+U` (`tui.editor.deleteToLineStart`) to kill the prefix of line 3 into the kill ring, leaving line 3 empty.
  8. Press `Ctrl+Y` (`tui.editor.yank`) to paste the most recently killed text back into line 3.
  9. Press `Ctrl+-` (`tui.editor.undo`) repeatedly to verify the undo stack reverts the yank and prior kill cleanly.
  10. Send a bracketed paste (`\x1b[200~` + 12-line stack trace or >1,000-character payload + `\x1b[201~`) into the editor.
  11. Verify the paste collapses inline into a compact token `[paste #1 +11 lines]` (or `[paste #1 <N> chars]` for single-line pastes `> 1000` chars) rather than flooding the prompt box.
  12. Press `Left`/`Right` across the `[paste #1 +11 lines]` marker and verify cursor movement treats the paste token cleanly without corrupting its syntax; then press `Enter` to submit.
  13. Verify the mock OpenAI server receives the full expanded multi-line prompt containing the complete pasted stack trace (not the literal `[paste #1 ...]` placeholder).
- **Ideal path:** Multi-line composition, word/line navigation, kill-ring operations, undo snapshots, and bracketed paste collapsing all operate smoothly without flicker or premature submission, and submission expands every `[paste #N ...]` marker into its original content.
- **Alternate paths:**
  - **Backslash newline (`\` + `Enter`):** Typing `\` immediately before `Enter` inserts a literal newline even in legacy terminals that cannot distinguish `Shift+Enter`.
  - **Kill-ring cycling (`Alt+Y`):** Performing two distinct non-adjacent kills (`Ctrl+K`, move, `Ctrl+U`), yanking with `Ctrl+Y`, and pressing `Alt+Y` (`tui.editor.yankPop`) replaces the yanked span with the earlier kill-ring entry.
  - **Word deletion & character jump:** Using `Ctrl+W` / `Alt+Backspace` (delete word backward), `Alt+D` / `Alt+Delete` (delete word forward), and `Ctrl+]` / `Ctrl+Alt+]` (`jumpForward` / `jumpBackward` to a typed character) inside a multi-line draft.
  - **External editor (`Ctrl+G`):** Pressing `Ctrl+G` opens the current multi-line draft in `$VISUAL`/`$EDITOR` (or `externalEditor` setting) and loads edits back into the prompt box upon editor exit.
  - **Multiple pastes:** Pasting two large snippets produces `[paste #1 ...]` and `[paste #2 ...]`; deleting `[paste #1 ...]` renumbers remaining markers or keeps valid expansion for `[paste #2 ...]`.
- **Edge cases:**
  - Deleting a `[paste #1 ...]` token with `Backspace` removes the entire marker cleanly and renumbers subsequent `[paste #2 ...]` markers to `[paste #1 ...]`.
  - Typing a literal `[paste #99]` string that was never pasted does not crash cursor motion or submission and is sent verbatim.
  - If `Ctrl+G` fails (e.g., `$EDITOR` points to a non-existent binary), Typo reports `External editor failed: ...` while preserving the existing in-editor draft intact.
  - Long multi-line drafts exceeding editor viewport height scroll smoothly inside the bordered editor box without overlapping the footer.
- **Walk mode:** Automated PTY walk verifying cursor/line state after each keystroke sequence, capturing the rendered `[paste #1 +11 lines]` token, and asserting the mock OpenAI HTTP request body contains the fully expanded text.

---

### [TMP-03-3] Autocomplete Menus: Slash Commands, Argument Completion, `@` File Mentions & `Tab` Paths

- **Type:** Medium
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer navigating an unfamiliar repository who wants to quickly switch theme/thinking level and attach workspace files without typing full paths.
- **Goal:** Use Typo's interactive autocomplete popup for `/` slash commands, slash command arguments (`/theme `, `/thinking `), `@` recursive workspace file mentions (including paths with spaces), explicit `Tab` path completion, and `Esc` dismissal.
- **Entry:** Idle fullscreen `typo` session inside a workspace containing `src/main.rs`, `docs/design notes.md`, `target/ignored.txt` (gitignored), and a mock model with reasoning levels (`off`, `minimal`, `low`, `medium`, `high`).
- **Keyboard path:** Type `/` → `Down` → `Esc` → type `/th` → `Tab` → type `no` → `Enter` → type `/thinking ` → `Down` → `Enter` → type `Explain @des` → `Tab` → type ` and ./src/` → `Tab` → `Enter`.
- **Preconditions:**
  - Workspace has `.gitignore` excluding `target/`, plus files `src/main.rs`, `src/lib.rs`, and `docs/design notes.md` (path containing a space).
  - Active model descriptor advertises reasoning support so `/thinking ` yields level suggestions.
  - Mock OpenAI server accepts the final prompt.
- **Steps:**
  1. Type `/` on an empty prompt. Verify the autocomplete popup opens automatically below/above the editor showing built-in slash commands (`settings`, `provider`, `setup`, `theme`, `help`, `model`, `tree`, `thinking`, etc.) with descriptions; confirm `/debug` does **not** appear in completion suggestions.
  2. Press `Down` to move highlight to the second item, then press `Esc`. Verify the autocomplete menu closes while leaving `/` intact in the editor.
  3. Clear the draft (`Ctrl+U`), type `/th`, and verify the list fuzzy-filters to `theme` and `thinking`.
  4. Select `theme` and press `Tab` (accept without submitting). Verify the editor updates to `/theme ` and immediately opens argument completion listing themes (`obsidian`, `ember`, `nord`, `paper`, `system`, `dark`, `light`) with descriptions.
  5. Type `no` to filter to `nord`, then press `Enter`. Verify `/theme nord` is applied and submitted immediately, updating the canvas palette and printing `Theme: nord`.
  6. Type `/thinking ` (with trailing space). Verify the argument completion popup lists the active model's available thinking levels (`off`, `minimal`, `low`, `medium`, `high`, etc.).
  7. Navigate to `high` with `Down` and press `Enter`. Verify Typo submits `/thinking high`, prints `Thinking level: high`, and updates the footer right side with `• high`.
  8. Type `Review @des` and wait `> 20 ms` (async file-search debounce). Verify the `@` file-mention popup displays `docs/design notes.md` and omits gitignored `target/ignored.txt`.
  9. Press `Tab` to accept the mention. Verify the path containing a space is auto-quoted (e.g., `@"docs/design notes.md"`) so token boundaries remain unambiguous.
  10. Continue typing ` alongside ./src/m` and press `Tab` explicitly. Verify filesystem path completion auto-applies the single matching path `./src/main.rs` without requiring a second confirmation keystroke.
  11. Press `Enter` to send the prompt and confirm the mock server receives the completed text.
- **Ideal path:** All three completion modes (`/`, `@`, and explicit `Tab` filesystem paths) filter responsively, respect `.gitignore`, auto-quote paths with spaces, distinguish `Tab` (insert) from `Enter` (insert + submit for `/`), and dismiss cleanly with `Esc`.
- **Alternate paths:**
  - **Slash argument completion for `/model ` and `/login `:** Typing `/model ` fuzzy-matches available (or scoped) models by ID/provider/name; typing `/login ` fuzzy-matches supported provider auth entries.
  - **Extension & skill commands in `/`:** When skills or extensions are loaded, `/` shows `/skill:<name>` and extension commands annotated with scope tags (`[u]`, `[p]`, `[t]`, `[u:npm:...]`).
  - **Tilde path completion (`~/`):** Typing `~/` and pressing `Tab` completes paths relative to the user's home directory.
  - **Explicit `Tab` with multiple matches:** Typing `./src/` and pressing `Tab` opens the path popup listing `lib.rs` and `main.rs` so the user can pick with `Up`/`Down` + `Tab`/`Enter`.
- **Edge cases:**
  - Pressing `Esc` while the popup is open dismisses only the autocomplete menu and does **not** clear the editor draft or trigger `doubleEscapeAction`.
  - Typing a second slash inside a path-like prefix (e.g. `/foo/bar`) suppresses slash-command completion (`command.contains('/')` returns no slash suggestions).
  - Rapidly typing characters after `@` cancels the in-flight background `FileLookup` thread cleanly without stale results overwriting newer keystrokes.
  - Requesting `/thinking ` when the active model does not support reasoning yields no argument suggestions instead of showing invalid levels.
- **Walk mode:** Automated PTY walk in a temporary git workspace with `docs/design notes.md`, `src/main.rs`, `src/lib.rs`, and gitignored `target/ignored.txt`, asserting popup frames, auto-quoted `@` insertion, single-match `Tab` auto-apply, and theme/thinking state transitions.

---

### [TMP-03-4] Live Streaming Turn Interaction: Steering, Follow-Up Queue, Dequeue, Mid-Turn `/session` & `/name`, and `Esc` Abort

- **Type:** Long
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer running a slow, multi-step streaming response who wants to redirect the agent mid-flight, queue a follow-up check, inspect token usage and name the session without interrupting the stream, and later abort a runaway turn.
- **Goal:** Exercise every live-turn editor capability while the worker thread streams from a mock OpenAI server: steering (`Enter`), follow-up queuing (`Alt+Enter`), restoring queued messages to the editor (`Alt+Up`), immediate inline `/session` and `/name`, and `Esc` turn abort.
- **Entry:** Active fullscreen `typo` session connected to a controllable mock OpenAI SSE server (with deliberate per-chunk streaming delay, e.g., 150 ms/chunk, or a server-side gate).
- **Keyboard path:** Submit Turn 1 → while streaming: type `/name live-stream-test` + `Enter` → type `/session` + `Enter` → type steering msg + `Enter` → type follow-up msg + `Alt+Enter` → press `Alt+Up` → edit restored text → `Alt+Enter` → allow Turn 1 + follow-up to complete → submit Turn 2 → while streaming: press `Esc` → confirm abort.
- **Preconditions:**
  - Mock OpenAI server supports slow streaming (e.g., 2–3 seconds per turn) and inspects incoming request sequences to verify whether a steering or follow-up message was delivered in a subsequent request.
  - Persistent session file enabled (not `--no-session`) so `/name` and `/session` operate on a live session journal.
- **Steps:**
  1. Type `Walk through the entire authentication flow step by step.` and press `Enter` to start Turn 1.
  2. While Turn 1 is actively streaming (spinner visible, partial output flushing above the editor), type `/name live-stream-test` and press `Enter`.
  3. Verify Typo executes `/name` **immediately** against the live journal without queuing it as steering, writes `Session name set: live-stream-test` above the prompt frame, and updates the session metadata.
  4. Still during Turn 1 streaming, type `/session` and press `Enter`.
  5. Verify Typo immediately prints the live `Session Info` block (Name: `live-stream-test`, File path, ID, message counts, token breakdown, cache status, cost) above the prompt frame while Turn 1 continues streaming uninterrupted.
  6. Type `Focus only on OAuth token refresh.` and press `Enter` (`tui.input.submit` during a live turn).
  7. Verify the prompt frame displays a dim preview row above the editor: `Steering: Focus only on OAuth token refresh.` along with the hint `↳ Alt+Up to edit all queued messages` (or `Option+Up` on macOS).
  8. Type `Then list the unit tests covering refresh expiry.` and press `Alt+Enter` (`app.message.followUp`).
  9. Verify a second dim preview row appears: `Follow-up: Then list the unit tests covering refresh expiry.`.
  10. Type a partial draft `Also check clock skew` (do not submit yet), then press `Alt+Up` (`app.message.dequeue`).
  11. Verify both queued messages are dequeued and restored into the editor ahead of the existing draft, separated by blank lines (`Focus only on OAuth token refresh.\n\nThen list the unit tests covering refresh expiry.\n\nAlso check clock skew`), with the cursor at the end and the dim `Steering:`/`Follow-up:` preview rows cleared.
  12. Press `Ctrl+U` / edit the draft to `List two edge cases for token refresh.` and press `Alt+Enter` to re-queue it as a follow-up.
  13. Wait for Turn 1 to finish streaming; verify the queued follow-up automatically dispatches as the next turn and completes cleanly, and Footer Line 1 now displays `live-stream-test`.
  14. Start a new slow turn (`Generate a 500-line changelog.`) with `Enter`. After the first few tokens stream, press `Esc` (`app.interrupt` → `EditorEvent::AbortTurn`).
  15. Verify streaming stops immediately, the HTTP request is cancelled, the editor returns cleanly to idle with the working indicator cleared, and a subsequent normal prompt succeeds (confirming the abort flag is reset before the next prompt).
- **Ideal path:** All mid-turn interactions execute smoothly without deadlocking or corrupting screen layout: `/name` and `/session` answer immediately from the live journal, `Enter` queues steering, `Alt+Enter` queues follow-ups, `Alt+Up` restores queued messages ahead of any in-progress draft, and `Esc` cleanly aborts a live turn without poisoning future turns.
- **Alternate paths:**
  - **Deferred built-in commands mid-turn:** Submitting a non-immediate built-in like `/theme nord` or `/copy` with `Enter` during streaming does not join the steering queue; instead it queues into `pending_commands` and executes automatically as soon as the turn finishes.
  - **Mid-turn `/exit`, `/quit`, `/q`:** Submitting `/exit` (or `/quit`, `/q`) while streaming aborts the active turn immediately and shuts down Typo cleanly.
  - **Mid-turn `Alt+Enter` on a built-in command:** Submitting a built-in command with `Alt+Enter` treats it as a follow-up prompt rather than executing it immediately (whereas extension commands still run concurrently on a background thread).
  - **Prompt templates & `/skill:*` mid-turn:** Submitting a prompt template or `/skill:<name>` while streaming queues it as a normal steering/follow-up user prompt rather than bypassing the queue.
  - **Retry backoff abort:** If the mock server returns HTTP 429/500 triggering retry backoff with a live countdown, pressing `Esc` cancels the retry backoff without wiping the current editor draft.
- **Edge cases:**
  - Pressing `Alt+Up` when no steering or follow-up messages are queued shows the status notice `No queued messages to restore` and leaves the editor draft untouched.
  - Aborting a turn via `Esc` while messages are still sitting in the steering/follow-up queue restores those remaining queued messages back into the editor draft rather than silently dropping them.
  - Calling `/name` with no argument during a live turn prints the current name (or `Usage: /name <name>` if unnamed) immediately without interrupting streaming.
  - Typing in the editor while chunks flush rapidly does not lose characters or misplace the cursor (`sync_draft` preserves cursor position across frame repaints).
- **Walk mode:** Automated PTY walk against a deterministic mock SSE server with controllable chunk pacing (e.g., 150 ms per chunk or HTTP release endpoint), asserting live-frame preview lines (`Steering:`, `Follow-up:`, `Session name set:`), restored editor buffer order, JSONL `stopReason: "aborted"` on the aborted turn, and clean recovery on the post-abort turn.

---

### [TMP-03-5] Inline Shell Execution (`!` vs `!!`) & `Esc` Draft Clearing

- **Type:** Short
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer checking git status and inspecting local environment state directly from the Typo prompt while controlling what gets sent to the LLM.
- **Goal:** Run an inline shell command recorded in conversation context (`!<cmd>`), run a private shell command excluded from context (`!!<cmd>`), verify the distinction in the session transcript and subsequent LLM request, and clear an aborted `!` draft with `Esc`.
- **Entry:** Idle fullscreen `typo` session in a git repository with a mock OpenAI provider that logs outgoing `messages`.
- **Keyboard path:** Type `!git status -s` → `Enter` → type `!!echo SECRET_LOCAL_NOTE` → `Enter` → type `!rm -rf` → `Esc` → type `What shell output did you see?` → `Enter`.
- **Preconditions:**
  - Workspace has at least one untracked file (e.g., `scratch.txt`) so `git status -s` outputs `?? scratch.txt`.
  - Mock OpenAI server records the full JSON `messages` array sent on the next LLM turn so the test can verify inclusion/exclusion.
- **Steps:**
  1. In the idle editor, type `!git status -s` and press `Enter`.
  2. Verify Typo executes `git status -s` in the session workspace, streams its output (`?? scratch.txt`) into the transcript, and records a `bashExecution` message in the session JSONL with `command: "git status -s"`, `output`, `exitCode: 0`, and **not** excluded from context.
  3. Next, type `!!echo SECRET_LOCAL_NOTE` and press `Enter`.
  4. Verify Typo executes the command and displays `SECRET_LOCAL_NOTE` in the transcript, while recording the `bashExecution` entry with `"excludeFromContext": true`.
  5. Type `!dangerous_typo_cmd` in the editor (do not press `Enter`), then press `Esc`.
  6. Verify `Esc` immediately clears the `!` bash draft from the editor without executing anything and without opening the double-`Esc` tree/fork overlay.
  7. Type `What shell output did you see?` and press `Enter` to trigger an LLM turn against the mock provider.
  8. Inspect the outgoing HTTP payload recorded by the mock OpenAI server: confirm the `git status -s` command and `?? scratch.txt` output **are** present in the projected conversation context, while `echo SECRET_LOCAL_NOTE` and `SECRET_LOCAL_NOTE` **are omitted**.
- **Ideal path:** Both `!` and `!!` run immediately in the workspace and stream output to the user, `!<cmd>` enriches the LLM's context while `!!<cmd>` stays strictly local, and `Esc` safely cancels any `!` draft.
- **Alternate paths:**
  - **Aborting a running `!` command:** Running `!sleep 10` and pressing `Esc` / `Ctrl+C` cancels the child process, resets `sink.cancel`, and records `cancelled: true` on the `bashExecution` entry without terminating Typo.
  - **Non-zero exit code:** Running `!false` or `!ls nonexistent_file` displays stderr/output and records the non-zero `exitCode` cleanly, returning focus to the editor.
  - **Multi-line / large output truncation:** Running a command that prints thousands of lines truncates the rendered/context output and records `truncated: true` + `fullOutputPath` pointing to the spill file.
- **Edge cases:**
  - Submitting bare `!` or `!!` (with only whitespace after the bang) does **not** execute an empty shell command (`script.is_empty()` returns `Ok(false)`).
  - Pressing `Esc` on a `!!` draft also clears the draft identically to `!`.
  - Pressing `Esc` twice within `500 ms` on an **empty** editor (after clearing the `!` draft) triggers `doubleEscapeAction` (`tree` by default, or `fork`/`none` per settings), whereas the first `Esc` on a non-empty `!` draft only clears the draft.
- **Walk mode:** Automated PTY walk + inspection of the session `.jsonl` file (asserting `role: "bashExecution"` and `excludeFromContext`) and the mock OpenAI server's captured request payload.

---

### [TMP-03-6] Fullscreen Viewport Navigation, Transcript Search, Mouse Selection & Output/Thinking Toggles

- **Type:** Long
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer reviewing a long multi-turn debugging session containing tool executions and reasoning blocks inside fullscreen mode.
- **Goal:** Scroll across a tall transcript, jump directly between user prompts, search the rendered transcript across wrapped lines with `Ctrl+Shift+F`, toggle tool output expansion (`Ctrl+O`) and thinking block visibility (`Ctrl+T`), and copy highlighted transcript text.
- **Entry:** Fullscreen `typo` session populated with at least 4 user/assistant turns (exceeding terminal height), including a mock assistant turn with a `thinking`/reasoning block and a built-in tool call (`read` or `bash`) producing multi-line tool output.
- **Keyboard path:** `PageUp` → `PageDown` → `Home` → `End` → `Ctrl+Up` → `Ctrl+Up` → `Ctrl+Down` → `Ctrl+Shift+F` → type query → `Enter` → `Shift+Enter` → `Esc` → `Ctrl+O` → `Ctrl+O` → `Ctrl+T` → `Ctrl+T`.
- **Preconditions:**
  - Fullscreen mode (`--tui-mode fullscreen`, default) in an `80x24` or `100x28` TTY.
  - Transcript exceeds 2 screenfuls and contains a distinctive phrase wrapped across two terminal rows (e.g., `needle phrase across wrap boundary`), a reasoning/thinking block, and a multi-line tool result (`read` on a 40-line file).
- **Steps:**
  1. After the multi-turn transcript settles at the bottom, press `PageUp` (`tui.altScreen.pageUp`). Verify the viewport scrolls upward by a page, detaches auto-follow, and displays the transient scrollbar (when `fullscreenScrollbar` is `auto`).
  2. Press `PageDown` (`tui.altScreen.pageDown`) to scroll back down by a page.
  3. Press `Home` (`tui.altScreen.top`) to jump to the very top of the transcript (Welcome Card visible), then press `End` (`tui.altScreen.bottom`) to snap back to the latest output.
  4. Press `Ctrl+Up` (`tui.altScreen.previousPrompt`) twice to jump directly to earlier user prompt anchors, then press `Ctrl+Down` (`tui.altScreen.nextPrompt`) to jump forward to the next user prompt.
  5. Press `Ctrl+Shift+F` (`tui.altScreen.search`) to open the fullscreen transcript search bar; verify the hardware cursor moves into the search input.
  6. Type a query that matches multiple occurrences (including one split across a line wrap, exercising whitespace-folded corpus search in `transcript_search.rs`). Verify the search bar displays `<current>/<total>` (e.g., `1/3`) and highlights matching cells in the viewport.
  7. Press `Enter` (or `Ctrl+G`, `tui.altScreen.searchNext`) to advance to match `2/3` and scroll the viewport to keep the match visible; press `Shift+Enter` (or `Ctrl+Shift+G`, `tui.altScreen.searchPrevious`) to step back to `1/3`.
  8. Press `Esc` (`tui.altScreen.searchClose`) to close the search overlay and return cursor focus to the prompt editor.
  9. Press `Ctrl+O` (`app.tools.expand`) to toggle tool output expansion. Verify the transcript immediately redraws with full tool output expanded and prints `Tool output: expanded`. Press `Ctrl+O` again to collapse and print `Tool output: collapsed`.
  10. Press `Ctrl+T` (`app.thinking.toggle`) to toggle thinking block visibility. Verify Typo persists `hideThinkingBlock` in global `settings.json`, redraws the transcript hiding the reasoning block, and prints `Thinking blocks: hidden`. Press `Ctrl+T` again to restore visibility (`Thinking blocks: visible`).
- **Ideal path:** All fullscreen navigation keys, prompt-to-prompt jumps, case-insensitive whitespace-folded transcript search, and live transcript redraws for `Ctrl+O` / `Ctrl+T` work seamlessly without visual corruption or losing the active editor draft.
- **Alternate paths:**
  - **Prompt jump aliases:** `Ctrl+Shift+Up` and `Ctrl+Shift+Down` perform the same previous/next user-prompt jumps as `Ctrl+Up` and `Ctrl+Down`.
  - **Toggle search off with `Ctrl+Shift+F`:** Pressing `Ctrl+Shift+F` a second time while search is open closes the search bar just like `Esc`.
  - **Editing inside the search bar:** Using `Backspace`, `Ctrl+W`, `Ctrl+U`, `Ctrl+K`, `Alt+Left`/`Alt+Right`, `Home`/`End`, `PageUp`/`PageDown`, or bracketed paste inside the search bar updates results live.
  - **Mouse wheel & drag selection:** Scrolling with the SGR mouse wheel scrolls the viewport; dragging across transcript cells highlights the selection; releasing copies automatically (when `fullscreenCopyOnSelect: true`) or pressing `Ctrl+X` copies the selected text (when `fullscreenCopyOnSelect: false`), flashing reverse-video ` Copied! ` on screen.
- **Edge cases:**
  - Searching for a term absent from the transcript displays `No matches` in the search bar without moving the viewport unpredictably.
  - Pressing `Ctrl+Shift+F` in `--tui-mode regular` is a no-op (fullscreen search is only active when a fullscreen `Viewport` exists).
  - Querying with extra spaces or mixed case (e.g., `NEEDLE   PHRASE`) still matches wrapped multi-row text because `normalize_search_query` and `build_search_corpus` fold whitespace and match case-insensitively.
  - Toggling `Ctrl+T` on a corrupt `settings.json` surfaces an error cleanly via `eprintln!` rather than silently overwriting the broken file.
- **Walk mode:** Automated PTY walk in fullscreen mode (`80x24`) seeded with a pre-built multi-turn session fixture (via `--session <fixture.jsonl>` containing thinking + tool calls), capturing rendered frames for scroll offsets, `1/N` / `No matches` search bar states, `Tool output: expanded`/`collapsed`, `Thinking blocks: hidden`/`visible`, and verifying `settings.json` persistence of `hideThinkingBlock`.

---

### [TMP-03-7] Built-In Help, Hotkeys, `/debug`, Custom `keybindings.json` + `/reload` & Unknown Command Handling

- **Type:** Medium
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Power user discovering Typo's built-in commands, customizing keybindings in `keybindings.json`, capturing a debug dump, and verifying typo-safe error handling for unknown slash commands.
- **Goal:** Use `/help`, `/?`, `/hotkeys`, and `/debug`; edit `keybindings.json` and hot-reload it via `/reload` without restarting Typo; and verify how unknown `/cmd` inputs behave both when no model is configured and when a model is active.
- **Entry:** Interactive `typo` session launched first with **no configured model/API key**, and then with a configured mock OpenAI provider.
- **Keyboard path:** Type `/help` → `Enter` → type `/?` → `Enter` → type `/hotkeys` → `Enter` → type `/bogus` → `Enter` → type `//not-a-cmd` → `Enter` → write `keybindings.json` → type `/reload` → `Enter` → type `/hotkeys` → `Enter` → type `/debug` → `Enter`.
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` with no `auth.json` and no `models.json` initially (no active model).
  - For Phase B (with model active), either configure a mock provider or launch a second session pointing at a mock OpenAI server.
- **Steps:**
  1. Launch `typo` with no configured credentials/models. Confirm the Welcome Card shows `Model: not set — run /provider or /login` and Footer Line 2 shows `no-model` in warning style.
  2. Type `/help` and press `Enter`. Verify Typo prints the three categorized sections: **Setup & Appearance**, **Session & Navigation**, and **Utilities** (including `/hotkeys`, `/reload`, `/exit, /quit, /q`).
  3. Type `/?` and press `Enter`. Verify it produces the identical slash-command quick reference.
  4. Type `/hotkeys` and press `Enter`. Verify Typo prints `Keyboard Shortcuts` grouped by **Navigation**, **Editing**, **Other**, plus `/`, `!`, and `!!` reference lines, showing default bindings (with `Option` rendered for `Alt` on macOS).
  5. Type `/bogus` and press `Enter` while no model is active. Verify Typo intercepts the unknown slash command locally and prints the warning:
     `Unknown command "/bogus". Type /help to see commands, /provider to add a model, or /exit to quit.`
  6. Edit `<TYPO_AGENT_DIR>/keybindings.json` on disk to add a custom override (e.g., rebinding `tui.editor.deleteToLineStart` or binding `app.session.new` to `"ctrl+alt+n"`).
  7. Back in the running session, type `/reload` and press `Enter`. Verify Typo reloads `keybindings.json`, extensions, skills, prompts, themes, `models.json`, and context files, redraws the fullscreen transcript, and displays `Reloaded keybindings, extensions, skills, prompts, themes, and context files`.
  8. Run `/hotkeys` again and confirm the updated keybinding from `keybindings.json` is immediately reflected in the printed shortcut list and works live in the editor.
  9. Type `/debug` and press `Enter`. Verify `<TYPO_AGENT_DIR>/pi-debug.log` is created and contains the timestamp header, `Terminal: <W>x<H>`, `Total lines: <N>`, `=== All rendered lines with visible widths ===` (`[i] (w=...) ...`), and `=== Agent messages (JSONL) ===`.
  10. Now repeat `/bogus` in a session **with** an active mock OpenAI model: verify `/bogus` is **not** blocked by the no-model guard and instead falls through to the prompt/extension pipeline (reaching the mock server as a user prompt if no extension handles it).
- **Ideal path:** Help and discovery commands render cleanly, `/debug` writes a complete layout + message snapshot to `pi-debug.log`, `/reload` hot-applies `keybindings.json` without restarting, and unknown `/cmd` gives an actionable recovery message when unconfigured while preserving pass-through when a model is active.
- **Alternate paths:**
  - **Legacy keybinding auto-migration:** Placing a legacy Pi key name (such as `"selectUp"`) in `keybindings.json` and running `/reload` migrates it to `"tui.select.up"` cleanly.
  - **Regular TUI mode `/reload`:** In `--tui-mode regular`, `/reload` prints ` Reloaded keybindings, extensions, skills, prompts, themes, and context files` directly to stdout rather than via fullscreen status redraw.
  - **Extension overriding `/help` or `/?`:** If an active JS/TS extension registers `/help` or `/?`, built-in `print_slash_help()` yields to the extension command.
- **Edge cases:**
  - Submitting `//bogus` (double leading slash) when no model is configured is **not** treated as an unknown slash command (`!trimmed.starts_with("//")`) and proceeds to prompt handling (returning the missing-API-key error rather than `Unknown command`).
  - Passing unexpected trailing arguments to `/help foo`, `/hotkeys foo`, or `/reload foo` does not match the bare built-in guard (`arg.trim().is_empty()` or `line.trim() == ...`) and falls through cleanly.
  - If `models.json` is corrupt when `/reload` runs, Typo surfaces `models.json error: ...` alongside the reload notice without crashing the session.
  - If `<TYPO_AGENT_DIR>` is unwritable when `/debug` runs, Typo prints `Could not write debug log: ...` and keeps the interactive session alive.
- **Walk mode:** Automated PTY walk split into unconfigured-agent and mock-provider sub-runs, asserting stdout/screen contents for `/help`, `/?`, `/hotkeys`, `Unknown command "/bogus"`, hot-reloaded `keybindings.json` behavior, and file contents of `<TYPO_AGENT_DIR>/pi-debug.log`.

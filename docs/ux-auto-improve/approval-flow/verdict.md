# Tool approval flow: verdict

Judge: Opus 5.5, 2026-12-06. Branch `fix/adversarial-r5`. Inputs: `proposals.md` in this folder and the
captures in the scratchpad `vis/rv/`. No live model turn was possible (expired keys), so every package below
is verified by unit tests and by the real binary against an in-process fixture provider.

## Facts checked before judging

- **Pi has no approval flow.** Pi 1.0.0 (`dist/`) has no `Allow once`, no permission mode and no approval
  prompt. The approval dialog, `/permissions` and the footer badge are typo-only.
- **The approval dialog shares the generic select dialog with Pi extensions.** `prompt_user_approval`
  calls `select_dialog_with_message`, which opens `ExtensionSelector` (`src/session_picker.rs`). The same
  selector serves extension `ctx.ui.select` (`src/extensions.rs:2023`), `/tree` (`src/interactive/tree.rs:666`),
  the bug dialog and the llama dialog. Its hint is `term.selection_hint("select", true)`, which renders
  `↑↓ select   Enter select   Esc cancel`. Pi's extension selector shows `↑↓ navigate  enter select  esc cancel`.
  `tests/fixtures/tree.py:114,119` waits for `Enter select   Esc cancel`. Any approval-only hint must
  therefore be chosen by a Rust-side argument, never by a key in the request JSON (an extension request
  could set a JSON key) and never by changing `selection_hint`.
- **Ctrl+C is not "abort" in typo or Pi.** `tui.select.cancel` is `["escape", "ctrl+c"]` and `app.clear`
  is Ctrl+C (`src/keybindings.rs:162,177`); every dialog maps `Key::Interrupt` to cancel. Esc, not Ctrl+C,
  interrupts a running turn.
- **No existing pseudo-terminal fixture drives an approval dialog.** `grep -rn "Allow once\|permission" tests/fixtures`
  finds nothing. Existing coverage of the approval path:
  - `tests/acp_and_mcp_server.rs::acp_server_bidirectional_permission_prompt_and_mid_turn_cancel`: real
    binary, ACP `reject_once` maps to `PromptChoice::Deny`, so it goes through the same Deny string in
    `src/agent.rs:5922`.
  - `tests/features_v2.rs::permissions_layer_enforces_read_only_safety_floor_and_system1_auto_approve`
    (print mode, read-only: asserts the tool message contains `read-only`).
  - `tests/features_v2.rs::rpc_and_json_modes_emit_response_stats_and_fail_closed_permissions` (asserts
    `blocked in non-interactive mode`).
  - `src/permissions.rs` unit tests `approval_preview_*`.
  A dialog fixture must be added, modelled on `tests/fixtures/parallel_render.py` (in-process
  `http.server` provider, real binary in a pty), registered in `tests/terminal.rs`.
- **Deliberate decisions found with `git log -S`:**
  - `denied by user (...)`: from `1c51e86` (the original 3-layer permissions commit). Not a reviewed UX
    choice; safe to change.
  - The `/permissions` manual text: `fe0a80a` and `c881668`; `docs/ux-flow/dispositions-2026-12-06.md:12`
    says "shorter `/permissions` status ... Deferred as low value. The `/permissions` help text was added on
    purpose in run 5." So the manual stays; only its broken line breaks and a wrong statement are fixed.
  - `Permission mode set to ... until typo exits.`: wording chosen in `fe0a80a` after a walk found users
    did not know the mode carried over `/new`. Keep.
  - Preview before reason: deliberate (`src/permissions.rs` comment "The preview goes first"). The
    reviewer's older capture `~/r4/appr2.ans` predates it.
- **Session approvals end with `/new`.** `/new` replaces the agent and copies back only the mode
  (`src/agent.rs:2015-2025`, from `fe0a80a`), so `session_allowed_tools` is cleared. "for this session" is
  accurate. (`/resume` read, not run.)

## Approved work packages

Three packages. P1 and P2 both touch `src/permissions.rs`, in regions 300 lines apart; the lead merges P1
first. P3 touches no file the others touch except one new constant in `src/permissions.rs` next to
`PermissionMode` (line ~46), far from both.

### P1. Tell the model what a Deny means (proposal 1, changed copy)

**Behaviour.**
- When the user picks Deny, presses Esc or Ctrl+C at the approval dialog, or an ACP client answers
  `reject_once`, the tool result the model receives is exactly:

  ``The user denied this `bash` call, so it did not run. Do not retry it or work around it with another command or tool; stop and ask the user how to proceed.``

  (`bash` is the tool name, in backticks, for every tool.) The escalation reason in parentheses is dropped.
- In `read-only` mode, a blocked tool returns exactly:

  ``Tool `write` is blocked in `read-only` permission mode. Do not retry it; tell the user that this step needs a less restrictive permission mode.``

  It does **not** name `/permissions`: the same text reaches print mode, cron jobs and ACP, where that
  slash command does not exist.

**Why this copy and not the proposal's.** The proposal said "or continue with a different approach". That
invites the model to get around a refusal (user denies `rm -rf build`, model runs `find build -delete`),
which makes approval easier to bypass in practice. "Stop and ask" also covers what the Ctrl+C proposal
wanted: after a Deny the turn ends with a question instead of continuing.

**Files owned.** `src/agent.rs` (the `PromptChoice::Deny` arm, ~line 5921), `src/permissions.rs` (the
read-only reason, ~line 1370 only), `tests/acp_and_mcp_server.rs`, `CHANGELOG.md`,
`docs/CONFIGURATION.md` if it quotes the old text (it does not today; check).

**Regression tests that must fail first.**
1. `tests/acp_and_mcp_server.rs::acp_server_bidirectional_permission_prompt_and_mid_turn_cancel`: in the
   fake-curl script's `last["role"] == "tool"` branch, assert that the tool message for `w2` contains
   ``The user denied this `write` call, so it did not run.`` and does not contain `requires approval`.
   Run: `cargo test --locked --test acp_and_mcp_server acp_server_bidirectional`.
2. `src/permissions.rs` unit test: `evaluate_static_in("write", ...)` with mode `ReadOnly` returns a
   `Deny` whose reason contains `Do not retry it` and does not contain `/permissions`.

**Must not change.** The non-interactive text `Tool ... blocked in non-interactive mode: ...` (asserted by
`features_v2.rs`); the `Notification` hook message, which still carries the escalation reason; deny-rule,
credential and destructive-floor reasons; the word `read-only` in the read-only text (asserted by
`features_v2.rs`); ACP option labels.

**Live check that waits for keys.** One real turn in `ask` mode: deny `ls`, confirm the model stops and asks
instead of retrying or switching tools. Same in `read-only` with a write request.

### P2. Approval dialog: say what Esc does, keep it visible when narrow, separate multi-edit previews (proposals 3 and 8, narrowed)

**Behaviour.**
- The approval dialog's hint is exactly `↑↓ select   Enter choose   Esc deny`, using the user's key labels
  (`key_label(Key::Up/Down/Enter/Cancel)`) the same way `selection_hint` does.
- When that does not fit in `width - 1` columns, show `Enter choose   Esc deny`; if that does not fit
  either, `Esc deny`. Today the hint is clipped from the right at 30 columns (`↑↓ select   Enter select   E…`),
  so the safe key disappears. At 100x30 and 40x15 the full hint fits (36 columns); at 30x10 the
  short form shows.
- The choice is made by a Rust argument to `select_dialog_with_message` / a field on `ExtensionSelector`
  set by the approval caller only. No new key in the request JSON. Every other user of the selector keeps
  `↑↓ select   Enter select   Esc cancel` byte for byte.
- An `edit` call with two or more replacement pairs shows a line `edit k of N` before each pair in the
  preview (rendered with the same two-space indent as the other preview rows). A single pair shows no
  header. This removes a real ambiguity: a pair whose `newText` is empty renders as `-` lines only, so
  `- a` / `- c` / `+ d` cannot be read as two edits today.
- Esc, Ctrl+C and EOF still return Deny. The initial and cut-down selection rules (`hidden_command`,
  `cutDefault`) are unchanged; header rows count toward the preview's row limit, so a long multi-edit
  starts on Deny sooner, which is the safe direction.

**Files owned.** `src/session_picker.rs` (`ExtensionSelector` draw and `select_dialog_with_message`),
`src/terminal.rs` (only if a helper beside `selection_hint` is needed; do not change `selection_hint`'s
output), `src/permissions.rs` (`prompt_user_approval`, `approval_preview` and their tests only), new
`tests/fixtures/approval_dialog.py`, its registration in `tests/terminal.rs`, `CHANGELOG.md`,
`docs/CONFIGURATION.md` (approval dialog keys, if described).

**Regression tests that must fail first.**
1. Unit test in `src/session_picker.rs` for the approval hint at widths 100, 40 and 30: full text,
   full text, `Enter choose   Esc deny`. Also assert the plain selector's hint is unchanged.
2. Unit test in `src/permissions.rs`: `approval_preview("edit", {path, edits:[{oldText:"a",newText:""},{oldText:"c",newText:"d"}]})`
   contains `edit 1 of 2` before `- a` and `edit 2 of 2` before `- c`; a single-pair edit contains no
   `edit 1 of 1`.
3. New pty fixture `tests/fixtures/approval_dialog.py` (pattern: `parallel_render.py`): local provider
   returns one `bash` call `echo hi`; typo starts with `--permission-mode ask`. At 100x30 wait for
   `Allow bash to run this command?` and `Esc deny`; press Esc; the provider's second request must carry
   the P1 Deny text (skip that assertion if P1 has not merged yet, then enable it). Repeat at 30x10 and
   wait for `Enter choose   Esc deny`. Run: `cargo test --locked --test terminal approval_dialog`.
   Existing guards that must stay green: `tests/fixtures/tree.py` (`Enter select   Esc cancel`) and
   `tests/fixtures/extension_dialog.py`.

**Must not change.** Pi extension `ctx.ui.select` rendering and replies; RPC `extension_ui_request`
(selectors are not used in RPC; the request JSON gains no field); option labels `Allow once`,
`Allow <tool> for this session`, `Deny`; option order; default selection; preview-before-reason order;
control-character escaping; Ctrl+C behaviour.

**Live check that waits for keys.** One real multi-edit approval and one real `bash` approval at each of
the three sizes, including a resize from 100x30 to 30x10 while the dialog is open.

### P3. `/permissions` text that wraps cleanly, says the right thing, and completes (proposals 5 and 7, changed)

**Behaviour.**
- Bare `/permissions` and `/permissions status` print the existing 3-line summary unchanged, a blank line,
  then exactly:

  ```
  Change the mode until typo exits (it carries over /new and /resume) with /permissions <mode>:
    unrestricted  run every tool unless a deny rule matches
    ask           ask before any tool that isn't read-only, unless an allow rule matches
    auto          a classifier approves low-risk calls and asks about the rest
    read-only     allow only read-only tools
  Deny rules and the credential-file block apply in every mode. Destructive commands are blocked in every mode except unrestricted.
  /permissions save keeps the current mode for future runs.
  /permissions reload rereads the rules and returns to the configured mode (--permission-mode, else settings).
  ```

  No line break falls inside a sentence; `notice_block` does the wrapping. The `auto` line no longer claims
  that only `auto` blocks destructive commands: the floor runs in `ask`, `auto` and `read-only`
  (`evaluate_static_in` step 3).
- Typing `/permissions ` offers argument completions, each with a description, from one table shared with
  the manual above (a `const` next to `PermissionMode` in `src/permissions.rs`):
  `status` Show the mode and rules; `reload` Reread rules, return to the configured mode; `save` Keep the
  current mode for future runs; `unrestricted`, `ask`, `auto`, `read-only` with the manual's descriptions.
  This replaces proposal 7's picker: switching becomes `/permissions a<Tab>` with no new screen.

**Files owned.** `src/interactive.rs` (`/permissions` arm only), `src/editor_completion.rs` (`permissions`
argument completions), `src/permissions.rs` (the new mode-description constant only), `src/help.txt` if it
lists the modes, `docs/CONFIGURATION.md`, `CHANGELOG.md`.

**Regression tests that must fail first.**
1. Unit test (in `src/interactive.rs` or wherever the text moves): every line of the manual that does not
   start with two spaces ends with `:` or `.`; and `notice_block` of the manual at width 40 yields no row
   whose trimmed text starts with a lowercase word following a hard break (the old `rules and returns`
   row).
2. Unit test in `src/editor_completion.rs`: completions for `/permissions ` contain all seven values;
   for prefix `re` they are `reload` and `read-only`.

**Must not change.** `format_summary()` (also served as MCP `typo://permissions`); the mode-change notice
`Permission mode set to `<mode>` until typo exits.`; `save`/`reload` behaviour and messages; the unknown-
argument error; the footer badge; `--permission-mode` and `permissionMode` precedence.

**Live check.** None needs a model key. The lead checks `/permissions` and the completion list in the
sandbox at 100x30, 40x15 and 30x10.

## Changed or rejected proposals

| Proposal | Verdict | Reason |
| --- | --- | --- |
| 1. Deny text | Changed (P1) | Real: the parenthesis is the escalation reason, not the user's. The proposed "continue with a different approach" invites working around a refusal; replaced by "stop and ask". Read-only text must not name `/permissions` because print mode, cron and ACP get it too. |
| 2. "k of N" in the title | Rejected | The batch index counts tool calls, not prompts: read-only calls, allow rules, the classifier and an earlier "for this session" choice skip the dialog, so the user would see "2 of 3" on the first prompt or a number that never arrives. The sequential path has no total at all. Fixing that needs a pre-pass over every call's verdict, which is not a small change, and the title is already clipped to one row on short terminals. "Allow for this session" already ends repeated prompts. |
| 3a. Approval hint `Esc deny` | Approved (P2) | Esc really denies; the current hint hides it at 30 columns. Scoped to the approval dialog so Pi extension dialogs and `/tree` do not change. Verb is `choose`, not the proposed `confirm`, which can read as "approve". |
| 3b. Ctrl+C = Deny and abort the turn | Rejected | The claimed convention is false: Ctrl+C is `app.clear` in the editor and cancel in every dialog in typo and Pi; Esc interrupts turns. P1's "stop and ask" gives the same outcome without a new key meaning. |
| 4. Narrow "for this session" to a command prefix or directory | Owner decision (below) | Security-relevant product choice; a leaky narrow rule is worse than an honest broad one. |
| 5. `/permissions` text | Changed (P3) | Hard breaks fixed and the wrong `auto` statement corrected. Hiding the classifier line and shortening the manual are rejected: the owner deferred "shorter status" on 2026-12-06 and `format_summary` is also the MCP `typo://permissions` text. |
| 6. Drop the mode-change notice | Rejected | It is the only place that says the change lasts until typo exits (the badge does not), it is one line, and the wording was chosen in `fe0a80a` after a walk finding. Removing feedback from a command makes it look like it did nothing. |
| 7. Bare `/permissions` opens a picker | Changed (P3) | The run-5 manual was kept on purpose; a picker would replace it. Argument completion gives the same two-key switch without removing the manual or adding a screen. |
| 8a. Preview/reason order | Rejected | Already preview first, by design; the capture was stale. |
| 8b. Path as first preview row | Rejected | Duplicates the title at normal sizes and uses one of the few preview rows on short terminals, which pushes more previews into the "hidden lines" state. |
| 8c. `edit k of N` headers | Approved (P2) | Real ambiguity with deletion-only pairs; shown only for two or more pairs. |

## Regression checklist

Check each at 100x30, 40x15 and 30x10, regular and fullscreen, unless noted.

1. Approval dialog, `bash` `echo hi`, ask mode: title, preview row, reason, three options, hint. Full hint at
   100 and 40; `Enter choose   Esc deny` at 30. Hint is dim.
2. Approval dialog for a long `bash` command (more lines than fit): starts on Deny; `… N more lines` row.
3. Resize 100x30 to 30x10 with the dialog open: selection moves to Deny once the preview is cut; hint
   switches to the short form; no leftover rows.
4. `edit` with one pair (no header), three pairs (headers), a deletion-only pair.
5. `write` preview, and a tool with no preview (title only).
6. Esc, Ctrl+C and choosing Deny each produce the P1 text in the next model request; Enter on `Allow once`
   runs the tool; `Allow bash for this session` skips the dialog for the next `bash` call; `/new` brings
   the dialog back.
7. Extension `ctx.ui.select` (`extension_dialog.py`), `/tree` (`tree.py`), bug and llama dialogs: hint is
   still `↑↓ select   Enter select   Esc cancel`.
8. Read-only mode, print mode (`features_v2.rs`): write blocked, new text, `read-only` substring present.
9. RPC and `--mode json` in ask mode: still `blocked in non-interactive mode`.
10. ACP `reject_once`: file not written, P1 text in the tool result, `allow_once` still writes.
11. Bare `/permissions`, `/permissions status`, `/permissions bogus`, `/permissions reload`,
    `/permissions save`: no mid-sentence row breaks at 40 and 30; summary lines unchanged.
12. `/permissions ` completion list and `/permissions re` filtering; list fits or scrolls at 30x10.
13. Footer `ask mode` / `auto mode` / `read-only mode` badge unchanged at all three sizes.

Waiting for keys (owner must supply a working OpenRouter key and sandbox key): items 1-6 with a real model
instead of the fixture provider, and a check that a real model obeys the P1 and read-only texts.

## Product decisions for the owner

### D1. What should "Allow bash for this session" approve?

Today one click approves every later `bash` command until `/new` or exit, including commands the user
never saw (deny rules, the credential block and the destructive floor still apply). The same holds for
`edit` and `write` on any path.

- **(a) Keep it tool-wide (recommended for now).** No change. The label already names the tool, and the
  approval is cleared by `/new`. Zero new risk.
- **(b) Narrow `bash` to the program name of every command segment, and `edit`/`write` to the file's
  folder.** Fewer blanket approvals, closest to Claude Code. Strongest case against: program-name rules
  leak. `echo` approved means `echo x > ~/.bashrc` passes; `env`, `xargs`, `find -exec`, `bash -c`,
  `$(...)` and backticks all run other programs. Users will trust a narrow rule more than it deserves.
  Needs a separate security-designed epic with redirect and wrapper handling and adversarial tests,
  written and reviewed by Opus.
- **(c) Remove the session option for `bash` only.** Safest; users who want fewer prompts must use
  `auto` or allow rules. More prompts in long sessions.

Recommendation: (a) now, and file (b) as its own epic if you want narrower approvals.

### D2. Should Deny let the user say why? (unaddressed user story, recommended next round)

Story: "I deny `npm install` and want to tell the agent to use `pnpm` instead." Today the only way is to
deny, wait for the model's question (after P1), and type. A fourth option `Deny and say why` with a one-line
input (`line_input` already exists in `src/session_picker.rs`) would append the user's text to the P1
message. Options: (a) add it next round (recommended; small, typo-only, fixture-testable); (b) skip, since
P1 already makes the model ask. It adds one option row, which matters at 30x10.

### Other unaddressed stories (not for this round)

- The dialog clears the screen, so the user cannot see the model's text that led to the request. Showing
  the last assistant line above the title would cost rows on short terminals; revisit with D2.
- `/permissions status` shows only a count of session approvals, not which tools, and there is no way to
  revoke one short of `/new`. Small and security-useful; consider with D1.

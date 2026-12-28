# Tool approval flow: proposals

Reviewer limit: the sandbox OpenRouter key (`~/.keys/openrouter`, same hash locally and in the sandbox) is expired. Every model turn returned
`401 API key expired` (capture `bash_401_100x30.ans`). No approval dialog could be triggered, so no dialog, Deny, auto/read-only
tool-call, parallel-call or dialog-resize behavior was seen live. Those claims are **read** or **suspected**. The slash-command and footer
claims are **observed**. Needed to finish: a working provider key in the sandbox.

Labels: **observed** = seen in a capture; **read** = in the code; **suspected** = inferred.

## 1. Tell the model what a Deny means, and what to do next (S)
- Problem: Deny returns `Tool \`bash\` denied by user (\`bash\` requires approval in \`ask\` permission mode.).` (`src/agent.rs:5919-5921`, **read**).
  The parenthesis is the escalation reason, not the user's reason, so the sentence contradicts itself. It gives the model no instruction.
  read-only returns "Tool `x` is blocked in `read-only` permission mode." (`src/permissions.rs:1363-1366`, **read**), with no hint that the user can change mode.
  The model will likely retry the same call or apologise at length (**suspected**).
- Change: for Deny, return "The user declined this `bash` call. Do not retry it unchanged; ask the user what they would prefer, or continue
  with a different approach." Drop the reason in parentheses. For read-only, append "The user can switch with /permissions."
- Effect: fewer repeated prompts for the same command, and a clearer next model message.
- Risk: low; tests that match the old string need updating, and ACP/RPC clients that parse it (**suspected**, grep `denied by user`).

## 2. Show "k of N" when several approvals queue in one turn (S/M)
- Problem: a parallel batch prepares calls one after another and each calls `check_tool_permission` (`src/agent.rs:3636-3660`, **read**).
  Each dialog is a full-screen `\x1b[H\x1b[2J` redraw (`src/session_picker.rs:394-397`, **read**) with title "Allow bash to run this command?"
  (`src/permissions.rs:1585-1593`, **read**). Nothing says it is call 2 of 3, and the user cannot see the model's text or the earlier calls.
- Change: pass `(index, total)` from the batch loop to `prompt_user_approval` and append " (2 of 3)" to the title. In the same batch,
  when one choice was "Allow for this session" the remaining same-tool calls already skip the dialog (already true, `src/permissions.rs:1403`, **read**).
- Effect: the user knows how many prompts remain and can pick "for this session" to end them.
- Risk: low; the batch size is known at `src/agent.rs:3564`.

## 3. Make "Esc cancel" say what it does (S)
- Problem: the hint reads `↑↓ select   Enter select   Esc cancel` (`src/terminal.rs:977-990`, called with verb "select" from `src/session_picker.rs:~452`;
  an older capture of the dialog, `~/r4/appr2.ans` in the sandbox, shows the same line; **read**, older capture). "select" twice is redundant,
  and Esc, Ctrl+C and EOF all map to Deny (`src/permissions.rs:1707` `_ => Deny`; `src/session_picker.rs:500`, **read**), so the turn continues.
  Ctrl+C does not interrupt the turn at the dialog (**read**).
- Change: for the approval dialog use hint `↑↓ choose   Enter confirm   Esc deny`. Treat Ctrl+C as Deny plus abort of the turn, as it is
  everywhere else in the editor (**suspected** this is expected; confirm the Ctrl+C convention).
- Effect: the safe key is labelled as what it does.
- Risk: low for the label; the Ctrl+C change is behavior and needs a test.

## 4. "Allow <tool> for this session" is too broad; offer a narrower choice (M)
- Problem: `session_allowed_tools` is a set of tool names (`src/permissions.rs:360, 1403`, **read**). One click on "Allow bash for this session"
  lets every later bash command through (except deny rules, destructive floor and credential checks, steps 2-3 at `src/permissions.rs:1345-1370`, **read**), including
  commands the user never saw. Same for `edit`/`write` to any path. Claude Code offers "don't ask again for this command prefix / this directory".
- Change: for `bash`, change the label to "Allow `<first word>` commands this session" and store the program name (for example `ls`, `cargo`);
  for `edit` and `write`, store the directory of the path. Keep the tool-wide choice only through `/permissions unrestricted`.
  Reuse the shell tokenizer already used by the credential scan (`shell_segments`, `src/permissions.rs:789`).
- Effect: far fewer accidental blanket approvals while still ending repetitive prompts (`ls`, `cargo test`).
- Risk: medium; chained commands (`ls && rm x`) must require every segment to be allowed. Needs security tests. Not "speculative": it is the
  most common request on Claude-style approval UIs, but it is typo-only behavior (Pi has no approvals).

## 5. Rewrite bare `/permissions` and fix its hard-wrapped text (S)
- Problem: bare `/permissions` prints 3 summary lines plus a 9-line manual with hard `\n` breaks inside sentences (`src/interactive.rs:1789`, **read**).
  At 40 and 30 columns the text breaks mid-sentence: "reload rereads the / rules and returns to the" (**observed**, 40x15 and 30x10 captures from this session,
  summarized below; `slash_permissions_100x30.ans` shows the 100-column form). It also prints "Classifier model: auto (first available
  classifier) (threshold 85%)" and rule counts while in `ask`, where the classifier is unused (`src/permissions.rs:1419-1433`, **read**).
  Invalid argument error is a single line listing 7 words (**observed**, `slash_permissions_bogus_.ans`).
- Change: remove the manual's hard line breaks (let the existing wrapper wrap), show the classifier line only in `auto` mode, and shorten
  the manual to the four modes plus one line for save/reload. Removes text.
- Effect: readable at 30-40 columns; shorter at 100.
- Risk: low.

## 6. Remove the redundant mode notices; confirm on `/permissions save` the effective mode (S)
- Problem: `/permissions ask` prints "Permission mode set to `ask` until typo exits." while the footer already shows `ask mode`
  (**observed**, `~/r4/rv__permissions_ask_.ans`; footer `src/footer.rs:534-537`, **read**). "Until typo exits" is
  long, and `/permissions unrestricted` shows no badge, so the notice is the only confirmation there.
- Change: keep the notice only when no badge appears (`unrestricted`); otherwise rely on the badge. Fold `save` and `reload` text to one line.
- Effect: less transcript noise. Risk: low; the docs (`docs/CONFIGURATION.md:303`, `CHANGELOG.md`) need the same edit.

## 7. No keyboard shortcut or picker to switch mode (M, optional)
- Problem: Shift+Tab is the thinking-level cycle (`src/keybindings.rs:165`, **read**). Switching mode means typing `/permissions auto` (**observed**: works,
  no completion list tested). A bare `/permissions` prints a manual instead of letting the user choose.
- Change: make bare `/permissions` open the existing select dialog (`select_dialog`, `src/session_picker.rs:520`) with the four modes, current one first,
  and move the manual to `/help`. No new key binding.
- Effect: one command, two keys to switch. Risk: low. This is typo-only.

## 8. Fix the preview/reason order and add the file name to edit/write previews (S)
- Problem: the message is `preview` then `reason` (`src/permissions.rs:1696-1699`, **read**), but the older capture `~/r4/appr2.ans` shows reason first, then the
  preview, so docs/tests may disagree with the build that made it (**suspected** stale capture). For `edit`, the diff has no per-edit
  header so with several edits to different parts of a file the user sees only `-`/`+` runs (`src/permissions.rs:1627-1637`, **read**).
  The file is only in the question line, which a short terminal truncates to one row (`src/session_picker.rs:405-412`, **read**).
- Change: put "edit 2 of 4" before each pair and keep the path as the first preview row. Verify the order with a test.
- Effect: the user can see what each edit changes, and which file. Risk: low.

## Not worth doing
- `--permission-mode` and `permissionMode`: consistent with reload and save (`src/interactive.rs:1805, 1826-1831`, **read**); leave them.
- DRY: `acp_server.rs:711,1285` maps its own "allow_always" to `AllowSession`; no duplication beyond proposal 4.

## Captures (sandbox `~/r4/`, copied to `$S/vis/rv/`)
- `bash_401_100x30.ans`: ask mode, prompt "Use the bash tool to run: ls" -> 401 expired key; footer shows `ask mode`. **observed**
- `slash_permissions_.ans`, `slash_permissions_bogus_.ans`, `slash_permissions_status_.ans`: 100x30 output of `/permissions`, invalid arg, `status`. **observed**
- `~/r4/rv__permissions_{read_only,auto,ask}_.ans` (sandbox only): mode notices. **observed**
- 40x15 and 30x10 resize of the `/permissions` output: viewed in the terminal only (not saved as files); broken mid-sentence wraps. **observed**
- `~/r4/appr2.ans`: pre-existing dialog capture from Dec 5 (not this session). Used only for the hint text.
- Not taken (blocked by the expired key): approval dialogs, Deny/allow follow-ups, auto/read-only tool blocks, parallel calls, Esc/Ctrl+C, dialog resize.

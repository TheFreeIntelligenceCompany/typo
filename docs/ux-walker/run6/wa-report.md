# Walker wa report (run6)

Binary: typo 0.1.4 debug build in the sandbox, openrouter/openai/gpt-4o-mini, fullscreen mode, 100x30 unless noted. Captures are in /private/tmp/claude-501/s/838772252675/scratchpad/walk/wa (the tmux captures were also kept in ~/wa/cap-*.txt in the sandbox). About 20 model turns used.

## Status
| Story | Status | Main finding |
|---|---|---|
| 054 | pass | none; session-allow skips the second dialog |
| 055 | pass | 7-line write shows all lines, no "more lines" row; card shows 4 lines plus "(+3 more lines, 7 total)" |
| 056 | pass | read, cat, typo secret get, grep -r ~ all blocked; ls *.json allowed; -p mode also blocked |
| 057 | partial | wa-2: reload drops --permission-mode; auto mode not run |
| 058 | partial | wa-3: fresh 14-row pane starts on Allow once with 10 lines hidden |
| 059 | pass | wa-9 (narrow header) |
| 060 | pass | wa-8, wa-11 |
| 061 | partial | only one provider in the sandbox: tabs, Scope row, FreePi, consent not walked; wa-10 |
| 062 | pass | wa-12 |
| 063 | pass | notice survived 120x36 to 70x24 and back; /session mid-turn printed after the first paragraph |
| 064 | partial | wa-4 (4 lines, not 10) |
| 065 | partial | wa-6; clipboard copy and light fallback not tested |
| 066 | pass | wa-5; retry count is 3 (4 attempts, about 14 s); proxy credentials not shown |
| 075 | partial | wa-1 (dialog not painted), wa-7, wa-8 |

Counts: 8 pass, 6 partial, 0 fail.

## Resolved "unverified" items
- Resize while an approval dialog is open: it redraws, re-cuts the preview, and moves the highlight to Deny (STORY-058).
- Retry count for transport errors: 3 retries, 4 attempts (STORY-066).
- Denied card in the transcript: "● Bash <cmd>" then "✗ Blocked by hard safety floor: ..." (STORY-056); read-only block shows "✗ Tool `write` is blocked in `read-only` permission mode." (STORY-057).
- Persistence of session approvals across restart: not persisted (0 session-approved after reopening) (STORY-075). The mode on reopen was ask only because I passed the flag again.
- Collapsed bash row text is "… (N earlier lines · Ctrl+O to expand)" (STORY-064).

## Findings
See wa-findings.json (12 entries) for expected, actual, capture, fix.
1. wa-1 high: edit approval dialog not painted until a key press (STORY-075).
2. wa-2 high: /permissions reload silently turns --permission-mode ask into unrestricted (STORY-057).
3. wa-3 medium: short pane default is Allow once with most of the command hidden (STORY-058).
4. wa-4 medium: collapsed tail is 4 lines, docs say 10 (STORY-064).
5. wa-5 medium: four identical curl errors per failed turn (STORY-066).
6. wa-6 medium: tool cards have no panel background (STORY-065).
7. wa-7 medium: parallel tool results detached from their call headers (STORY-075/065).
8. wa-8 to wa-12 low.

## Flow logs
- 054/055: steps as specified (2 each). No hesitation. The dialog replaces the whole screen in fullscreen (the transcript is hidden while deciding), so I could not see the prompt text that triggered it.
- 057: needed 4 commands as written. The status text is long (about 14 rows) and scrolls the previous reply away. The model reacted to the read-only block by calling load_tools, which was noise.
- 058: 3 sizes, one extra step (Esc, re-ask) to compare a fresh dialog against a resized one.
- 059/060: I did not find a key to jump to the current leaf in /tree; I used Up/Down counts. Enter on a non-leaf opens the summary chooser, which looked like a bug until I saw the cursor was not on the leaf.
- 061: one provider only, so 3 of 6 steps could not be walked. Modal sits below the welcome card, not vertically centred.
- 063: fullscreen has no scrollback, so earlier output is only reachable by scrolling inside the app.
- 075: 18 steps specified, about 24 actions used. Information shown twice: the /permissions summary is repeated in full on each call; the welcome card repeats the key hints shown on the line below it. Data re-entered: the --permission-mode ask and --session-dir flags had to be passed again on resume. The model used bash grep instead of the built-in grep, so the first dialog appeared earlier than the story says.

# ux-visual round 5: dispositions

Findings are in `findings.json`. The medium and high findings were handled as follows.

| ID | Finding | Disposition |
|----|---------|-------------|
| V01 | Approval prompt: backticks in the title, reason glued to "Allow once", no preview, no colour | Fixed (2379c83, ed814d3): plain question, reason on its own line, preview chosen by tool (else the arguments), control and bidi characters escaped, sized to the terminal, accent title and selection |
| V02 | Transport failure shown as "Stream ended without finish_reason", in the wrong colour | Fixed (2379c83, ed814d3, adbdea6): curl's own error, credentials redacted, still retried; error rows use the error colour |
| V03 | Fenced code block has no fence or label under the system theme | Fixed (owner chose to keep the band, no fences): the fallback system themes painted every panel the background colour; they now use the solver's panel colours for a black or white terminal |
| V04 | No blank row before each user prompt | Fixed (e23d99e) |
| V05 | Two cursors and editor rule stubs beside dialogs | Fixed: modal rows are cleared across the full width (fc63691), and fullscreen clears the submitted command and its cursor before the dialog opens; checked live at 120x36 |
| V06 | Notice lost after resize | Fixed: reproduced at 120x36 → 80x24; notices are kept across the resize reload and re-inserted after their turn |
| V07 | Collapsed bash output shows the head | Fixed (8b58809): shows the last lines, as Pi does |
| V08 | Write card shows no content | Fixed (ed814d3): first 4 lines and a total |
| V09 | `/session` all dim | Fixed (2537c96): bold headings, dim labels, plain values |
| V10 | Left margins differ between dialogs and the transcript | Not changed: Pi's `SettingsList` and selectors also start their rows at column 0 (`settings-list.js:86-96`), while its transcript is padded |
| V11 | Hint separators differ | Not changed: Pi mixes two spaces and " · " the same way |
| V12 | `/tree` unselected rows cut without an ellipsis at 120 columns | Not reproduced: at 120 columns, long single-line and pasted multi-line messages both end with an ellipsis on the current build |
| V13 | `@` completion repeats the name in the description | Not changed: Pi shows the display path, which equals the name at the top level, and cuts it without an ellipsis |
| V14 | `/model` at 80 columns cuts "· default" and repeats the provider prefix | Fixed: ids drop the tab's provider prefix; "· default" fits at 80 columns |

## Adversarial test of the round-5 changes (Sonnet tester, about 14 model turns)

| Finding | Disposition |
|---------|-------------|
| High: after `/new`, ask mode blocked tools as "non-interactive" | Fixed (6811268); checked live |
| Medium: in fullscreen, a notice issued mid-turn is lost on resize | Fixed: notices written during a turn are recorded and re-inserted after that turn on a resize reload; checked live with `/name qq` and two resizes |
| Low: Ctrl+C during a retry countdown does nothing; Esc cancels | Not changed: the countdown says "escape to cancel", and Esc works |
| Low: double blank row after `/session` | Fixed (6811268) |
| Low: `/session` labels and values split at 40 columns | Not reproduced after the spacing fix: the path wraps with a 3-column hang; `ID:` puts its value on the next row only because the 36-character ID does not fit after the label |
| Low: "1 earlier lines", "+1 more lines" | Fixed (6811268) |
| Low: a denied bash call still shows "● Ran <cmd>" | Fixed: the card is headed "● Bash" |
| Low: approval hint bar cut without an ellipsis at 30x10 | Fixed: the hint is clipped with an ellipsis, and the message is shortened so up to three options stay visible |
| Hypothesis: lines streamed before a resize keep the old wrap width | Not confirmed |

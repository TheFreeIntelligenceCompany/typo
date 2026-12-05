# ux-visual round 5: dispositions

Findings are in `findings.json`. The medium and high findings were handled as follows.

| ID | Finding | Disposition |
|----|---------|-------------|
| V01 | Approval prompt: backticks in the title, reason glued to "Allow once", no preview, no colour | Fixed (2379c83, ed814d3): plain question, reason on its own line, preview chosen by tool (else the arguments), control and bidi characters escaped, sized to the terminal, accent title and selection |
| V02 | Transport failure shown as "Stream ended without finish_reason", in the wrong colour | Fixed (2379c83, ed814d3, adbdea6): curl's own error, credentials redacted, still retried; error rows use the error colour |
| V03 | Fenced code block has no fence or label under the system theme | Open: needs a design decision on code-block styling for the system theme |
| V04 | No blank row before each user prompt | Fixed (e23d99e) |
| V05 | Two cursors and editor rule stubs beside dialogs | Open: dialog overlay rework |
| V06 | Notice lost after resize | Fixed: reproduced at 120x36 → 80x24; notices are kept across the resize reload and re-inserted after their turn |
| V07 | Collapsed bash output shows the head | Fixed (8b58809): shows the last lines, as Pi does |
| V08 | Write card shows no content | Fixed (ed814d3): first 4 lines and a total |
| V09 | `/session` all dim | Fixed (2537c96): bold headings, dim labels, plain values |
| V10 | Left margins differ between dialogs and the transcript | Open: touches four pickers |
| V11 | Hint separators differ | Not changed: Pi mixes two spaces and " · " the same way |
| V12 | `/tree` unselected rows cut without an ellipsis at 120 columns | Not reproduced: at 120 columns, long single-line and pasted multi-line messages both end with an ellipsis on the current build |
| V13 | `@` completion repeats the name in the description | Not changed: Pi shows the display path, which equals the name at the top level, and cuts it without an ellipsis |
| V14 | `/model` at 80 columns cuts "· default" and repeats the provider prefix | Open |

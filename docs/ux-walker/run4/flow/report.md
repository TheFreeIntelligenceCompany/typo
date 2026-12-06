# ux-flow report, typo 0.1.4 (tmux, 110x32, fullscreen mode, gpt-4o-mini via OpenRouter)
Regular mode was not run (time). Visual rendering via PNG was not done; evidence is tmux text captures. Known-fixed items from the brief were skipped.

## 1 Switch model and set default
Ideal 3 steps (open picker, find, press key). Actual 4: /model, type search, Ctrl+S (also Ctrl+L / Ctrl+P exist).
Friction: fuzzy search for "mini" put minimax first; Ctrl+S gave no confirmation; Ctrl+L opens the picker and swallows later typing (accidentally switched model). Redundancy: /model, Ctrl+L, Ctrl+P; provider/id and display name repeated per row. See FLOW-04, FLOW-08.

## 2 Resume yesterday's session
Ideal 3 (/resume, find, Enter). Actual 3 but the find step fails: 7 of 9 rows are named "streamy", ages are relative ("1h ago"), no date, no message count. Nine key hints on the screen. See FLOW-02. Dead end: cannot tell which row is yesterday's.

## 3 Code change, review, undo
Ideal: prompt, see diff, one undo action. Actual: prompt, inline diff appeared (good, +1 -1 colored), no approval asked (mode unrestricted). Undo: /undo, /diff, /rewind are unknown; no hint toward /tree or Esc Esc. See FLOW-03.

## 4 Permissions / approval mode
Ideal 2 (/permissions, pick). Actual: /permissions prints status only; valid modes found only by typing an invalid argument; footer never shows the mode; default is unrestricted with no first-run notice. See FLOW-01. Duplicate: /status, /usage and /session identical (FLOW-05).

## 5 Keyboard shortcuts
Ideal 1 (/hotkeys or a footer hint). Actual 1 command, but output exceeds the screen and cannot be paged. Shift+Tab means thinking level, not approval mode as in Claude Code; no on-screen feedback beyond "• low". Ctrl+L is model picker not clear-screen. See FLOW-06.

## 6 Export / share
Ideal 1. /export works in 1 step but prints a relative filename; /share needs gh login and dead-ends without pointing to /export. See FLOW-07.

## Redundancy summary
- /session = /status = /usage (same output); footer repeats token and cost numbers.
- /new = /clear (shown beside /resume in one help row).
- Three ways to switch models (/model, Ctrl+L, Ctrl+P).
- Welcome banner hint line duplicates /help.

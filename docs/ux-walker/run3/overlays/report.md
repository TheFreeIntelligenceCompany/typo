# Walker overlays run 3
Real-model prompts used: 8 (5 sessions, 1 tool turn, 2 for streaming/steering). 203 .ans captures, PNGs for key states.
Covered at 120x36: welcome, editor (empty, Ctrl+J multi-line, 2000-char paste), slash menu+filter, @file+filter, /model (search, Tab, Ctrl+S which picks and closes), /scoped-models, /settings (12 rows toggled), /theme, /provider, /setup (key masked, Esc), /login, /permissions, /trust, /mcp, /tasks, /todo, /usage, /hotkeys, /tree, /help, /resume (+search), tool cards (read/edit/bash, collapsed+expanded), error notices (/theme bogus, /model nonexist, !ls bad), queued steering, spinner frames (c_spinner_1..6).
80x24, 40x16: a_* and b_* sets; 52x20: a_* set. Themes obsidian/ember/nord/paper/light at 120x36: f_*_{welcome,model,settings,toolcards}.
Not individually pixel-reviewed: most PNGs in themes ember/nord, 52x20 (text captures only). Todo list non-empty, /mcp with servers, /tasks with tasks not covered.
Top findings: 1 (80x24 /model collision), 5 (overlay styles), 2/3 (model rows), 6, 7, 8, 10, 11, 4.

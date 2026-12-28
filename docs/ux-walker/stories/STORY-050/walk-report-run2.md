# STORY-050 walk report, run 2 (live, real model)

Verdict: warn
Terminal size(s): 48x20 -> 80x24 -> 120x36 -> 38x16, 51/52 boundary, burst, 20x6, 12x4, resize while streaming
Binary: target/debug/typo (HEAD). Walker w5.

Run-1 findings: 0 fixed, 3 open, 0 unverified. New findings: 4.

Walked in tmux using `resize-window` (real SIGWINCH). Real model (openrouter/openai/gpt-4o-mini) for the streaming resize.

Works: 48x20 shows the compact header (no box). 51 cols compact, 52 cols boxed. 80x24 and 120x36 re-render with no keypress, full-width card and rules, no leftover cells. `/theme` open at 120x36 shows descriptions; shrinking to 38x16 while it is open redraws immediately, descriptions vanish and the subtitle ends in an ellipsis. A burst of 10 resizes, then 20x6 and 12x4, did not crash; after returning to 100x30 the editor text and footer were intact. Resizing to 60x20 then 90x30 in the middle of a streamed 25-line answer reflowed the text each time and kept the footer right edge correct, with tokens/cost stats at the end. Soft wrap of a long line in the editor stayed within 38 cols.

Still wrong: at 38 cols the /model picker and /settings clip rows with no ellipsis. `openrouter/openai/gpt-4o-2024-05`, `...-08`, `...-11` are cut to the same prefix so variants cannot be told apart; `gpt-4o-mini-20` and `gpt-4o-mini  O` show half an id and a half word. Settings shows `Color-blind friendly col`. Picker hint line is `←→ tab · Enter · Esc cancel` (verb after Enter lost; run 1 said `Enter open` which was wrong, now it says nothing). At 52 cols the card truncates `Welcome to Typo!  typo 0.1…`, and the quick-command line wraps with line 1 indented and line 2 not (still open from run 1). Footer line 1 drops the session name (`-n prod-outage-triage`) at 38 and 48 cols and shows only the truncated cwd.

A user's global skills (loaded from ~/.agents, outside the isolated agent dir) print a long `[Skills]` list at startup; at 48x20 that list filled the screen and the Welcome card was already scrolled off. That is the user's real config, so it is realistic, but it dominates a small terminal.

Flow log: story steps ~14, needed 14.

# UX walker run 3 (2026-12-05)

Four walkers drove the real binary against a real model (openrouter/openai/gpt-4o-mini)
in tmux and rendered every captured screen with xterm.js:

- `cmds/`: every slash command (57 in the completion menu), no-arg/valid/invalid arguments, dialogs at 120x36, 80x24 and 50x20.
- `long/`: one ~47-turn fullscreen session with tools, resizes, `/compact`, `/fork`, `/tree`, `/export`, quit and resume.
- `overlays/`: every overlay across five themes and four terminal sizes.
- `regular/`: `--tui-mode regular` streaming, tools, steering, dialogs and scrollback.

Each folder has `report.md` and `findings.json`. Screenshots (.png) and raw
captures (.ans/.txt) are in Agent Drive under `/assets/typo/ux-walker/run3/`
(run 2 screens under `/assets/typo/ux-walker/run2-screens/`), kept out of git
because they total about 30 MB.

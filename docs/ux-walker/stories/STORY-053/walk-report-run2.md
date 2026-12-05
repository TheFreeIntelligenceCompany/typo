# STORY-053 walk report, run 2 (live, real model)

Verdict: pass (warn)
Terminal size(s): 100x30
Binary: target/debug/typo (HEAD). Walker w5.

Run-1 findings: 1 fixed, 0 open, 0 unverified. New findings: 1.

F-053-001 (image paste missing from /hotkeys) is fixed: `Ctrl+V  Paste image from clipboard` is listed under Other. On macOS Alt keys read `Option+...`.

With `WSL_DISTRO_NAME=Ubuntu` set on this Mac the line still says Ctrl+V; the story expects Alt+V on WSL. I cannot tell if detection is Linux-only, so I marked it unverified.

Fragment timeout: `ESC[` sent, 400 ms pause, then `ok`: the editor showed ` ok` and was not wedged. Non-TTY: `printf 'hello\n' | typo --offline` printed `No API key found for the selected model.` and exited 1 with no escape bytes; `printf 'Reply with the single word pong' | typo --provider openrouter ...` printed `pong`. `typo --version` -> `0.1.4`.

Not walked: COLUMNS/LINES fallback (no way to remove the tty size in tmux), split UTF-8, real WSL, Windows Terminal over SSH.

Flow log: story steps 4, needed 4.

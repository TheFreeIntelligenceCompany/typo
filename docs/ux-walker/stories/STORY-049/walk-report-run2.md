# STORY-049 walk report, run 2 (live, real model)

Verdict: warn
Terminal size(s): 100x30 (tmux 3.6a, TERM=tmux-256color)
Binary: target/debug/typo (HEAD). Walker w5.

Run-1 findings: 0 fixed, 1 open, 0 unverified. New findings: 2.

Walked in a real tmux pane with `pipe-pane` capturing the raw byte stream, with `PRE-LAUNCH-OUTPUT-1/2` printed before launch.

Handshake: output contains `ESC[>7u`, `ESC[?u`, `ESC[c`, then `ESC[>4;2m` (modifyOtherKeys), `?1049h`, `?7l`, `?2004h`. Mouse: `?1000h`, `?1002h`, `?1006h`, no `?1003h`. The story only lists 1000h+1006h; typo also enables 1002h (button-drag), which is harmless but differs from the doc.

Editor: `/th` shows the autocomplete list with `theme` first; Tab completes; Enter opens the picker; Down/Up move; Esc (after tmux escape-time) returns with theme unchanged. `Alt+b` jumped a word; Ctrl+J inserted a newline mid-line correctly; Ctrl+C cleared.

Teardown after `/quit` ends with `?1006l ?1003l ?1002l ?1000l ?7h 0m ?25h ?2004l ?1049l <u >4;0m` and then the shell prompt `SH> `. The pre-launch output and prompt came back; shell typing worked. Matches the story.

Problem: wheel-up (`ESC[<64;20;10M`) while `/hotkeys` output is on screen replaces the whole view with the Welcome card; the hotkeys output is gone (still reproduces from run 1). In a short chat transcript the wheel did not discard anything (it fit on screen), so I could not verify the long-assistant-reply case here.

Flow log: story steps 6, needed 6 (+1 retry for a typo in my env), no hesitations.

# STORY-051 walk report, run 2 (live, real model)

Verdict: pass
Terminal size(s): 80x24 / 100x30
Binary: target/debug/typo (HEAD). Walker w5.

Run-1 findings: 0 fixed, 0 open, 0 unverified. New findings: 0.

No run-1 findings. Walked in tmux with pipe-pane raw capture.

- Ctrl+C with draft: draft clears, app stays. Second Ctrl+C ~1 s later: stays (window expired). Two Ctrl+C sent together: exits and the stream ends with `?1006l ?1003l ?1002l ?1000l ?7h 0m ?25h ?2004l ?1049l <u >4;0m` then the shell prompt.
- Ctrl+D on `hel|lo` deleted the `l` (`helo`) and did not exit; after clearing the line, Ctrl+D exited.
- SIGTERM at idle: same full teardown bytes, shell prompt returned, no hang. SIGTERM while a `!sleep 30` shell command was running: process gone, no orphaned `sleep`.
- SIGHUP with `/settings` open: nested picker unwound, full teardown bytes, process gone.

Not walked: SIGTERM during a streaming model turn, print-mode exit code 143 (my `timeout` wrapper reports 124, so it proved nothing), `tcgetattr` before/after comparison, Ctrl+Z suspend. No resume hint was printed on exit in any run (sessions had no saved content).

Flow log: 4 runs, no hesitation.

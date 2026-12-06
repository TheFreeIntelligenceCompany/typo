# UX walker run 3: "long" (one long session, 120x36 fullscreen, openai/gpt-4o-mini)

Covered: ~47 user turns in one project (python files, git repo). Tool use (read/edit/write/bash, parallel reads), failing commands, tool errors, 400-line write, `seq 1 5000`, markdown tables/nested lists/code/blockquote, CJK + emoji, steering while streaming (queued 'Steering:' row), Esc abort mid-bash and mid-stream, Ctrl+O/Ctrl+T toggles, Home/End/PgUp/PgDn/wheel (SGR 64/65), /session x2, /compact x2, /fork, Esc-Esc /tree (2 branches), branch summary prompt, /export (html written, 385 KB), /quit, `typo -c` resume with page-by-page diff, /help, history Up. Resizes: 80x24, 200x50 (mid-stream twice, mid-tool once), 100x30, back to 120x36.

Pass: resume renders identically (only the transient export notice differs; scan-before vs scan-after), resizes re-wrap cleanly, abort recovers, steering queued, compaction works, export works.
Memory (RSS, MB): 37.0 (turn ~20), 37.8 (after /compact), 47.4 (before quit), 41.9 (resumed), 42.3, 35.2, 39.4, 40.2 at the end. No sustained growth. No visible lag or flicker in captures; all turns settled in 5-25 s (model latency).
Fail: findings.json (15 findings: 0 high, 8 medium, 7 low). Top: 1 /compact no progress and missing footer; 2 footer lost at 80x24 mid-stream; 3 emoji table borders; 4 parallel read results reordered live vs settled; 5 seq truncation not disclosed; 6 /session path clipped; 7 double cursor; 8 /fork list clipping.
Note: my first 80x24/200x50 renders were invalid (resize command failed) and were deleted and redone.

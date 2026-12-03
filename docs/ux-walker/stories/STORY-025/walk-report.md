# Walk Report — STORY-025 (TMP-04-5)

- **Story:** Manual Context Compaction with Custom Instructions (`/compact`)
- **Walk Mode:** Interactive TUI (Fullscreen, Kitty keyboard protocol, 120x36)
- **Overall Status:** `warn` (core compaction, custom instructions forwarding, JSONL compaction entry, `Already compacted` guard, and post-compaction context retention all succeeded; 2 medium and 1 low UX findings)

## Step-by-Step Results

| Step | Action | Expected | Actual | Screen |
|------|--------|----------|--------|--------|
| 1 | `/compact` on empty session | Prints `Nothing to compact (session too small)` | Passed verbatim | [step-1-empty-compact.txt](screens/step-1-empty-compact.txt) |
| 2 | 1 turn, then `/compact` | Returns `Nothing to compact` without modifying transcript | Passed (`Nothing to compact`) | [step-2-one-turn-compact.txt](screens/step-2-one-turn-compact.txt) |
| 3 | Populate 9 substantial turns | Footer shows elevated context utilization (>75%) | Footer showed `↑555k ↓11k $1.827 78.3%/128k (auto)` | [step-3-populated-high-ctx.txt](screens/step-3-populated-high-ctx.txt) |
| 4 | `/compact Keep all failing cargo test names and Dockerfile line numbers verbatim` | Forwards instructions, prints `Compacted X tokens to approximately Y`, prints compaction cost notice, updates footer context %, appends `compaction` JSONL entry | Printed `Compacted 100200 tokens to approximately 24717`, forwarded custom instructions to LLM, appended `compaction` entry to `.jsonl`. **However:** no `Compaction ... $X.XXXX` cost notice was emitted (despite pricing configured & default `showCacheMissNotices`), and footer immediately changed to `?/128k (auto)` instead of an updated percentage. | [step-4-after-compact.txt](screens/step-4-after-compact.txt) |
| 5 | Immediate bare `/compact` | Reports `Already compacted` | Passed (`Already compacted`) | [step-5-already-compacted.txt](screens/step-5-already-compacted.txt) |
| 6 | Send follow-up turn `POST_COMPACT_CHECK what tests failed?` | LLM receives preserved test names & Dockerfile lines from compaction summary; footer drops below warning threshold | Confirmed mock server received `test_retry_jitter_overflow` and `Dockerfile:88` in compacted context; footer updated to `2.3%/128k (auto)` | [step-6-post-compact-turn.txt](screens/step-6-post-compact-turn.txt) |

## Geometry & Visual Audit

- Fullscreen bottom-pinned layout remained intact throughout `/compact` (no modal overlay), with zero clipping or alignment defects.

## Flow Log

- Manual `/compact` flow is smooth and responsive. Main UX friction: footer drops to `?/128k` immediately after compaction despite Typo already reporting `approximately 24717` tokens on the line right above, the compaction cost notice never appeared, and users cannot preview the resulting summary inline.

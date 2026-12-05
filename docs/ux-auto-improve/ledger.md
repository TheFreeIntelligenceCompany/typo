# ux-auto-improve ledger

## 2026-12-05 — session switching (/resume, /tree, /fork, /clone, /name, /new)

Reviewer: Sonnet, live in the sandbox (11 captures). Judge: Opus.

| Proposal | Outcome |
|----------|---------|
| /resume rows: message count, folder in All scope, current/named colours, Pi empty states | Done (0fb135f) |
| Drop deleted session in place instead of rescanning | Done (0fb135f) |
| One `re:` parser for both query parsers | Done (0fb135f) |
| Merge duplicated /new and /clear handlers | Done (e5737b1); /fork+/clone helper rejected (little shared code) |
| /tree footer names the filter-cycle key | Done (e5737b1) |
| Recovery notices after /new or /fork | Rejected: Pi's copy, checked by tests; previous session is already the top /resume row |
| Search re-ranking | Rejected: exact port of Pi's fuzzy match, shared with the model picker |
| Scan caching | Rejected: no measurement showing it is slow |
| /fork picker filter and ages | Rejected: matches Pi; fork entries carry no timestamp |

Video: Agent Drive `/assets/typo/ux-auto-improve/session-switching/resume-rows.mp4`.

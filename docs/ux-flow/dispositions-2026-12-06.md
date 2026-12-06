# /ux-flow 2026-12-06: what happened to each proposal

The lead checked each proposal against the code and against Pi 1.0.0 (`dist/modes/interactive`).

| Proposal | Outcome |
|---|---|
| P1: a prompt with no model should open setup | Rejected, Pi parity. Pi throws `formatNoModelSelectedMessage()` (`agent-session.js:1650`) and shows the login guidance as text. |
| P10: Esc in the `/resume` search should clear the query first | Rejected, Pi parity. Pi's session selector cancels on Esc whatever the query (`session-selector.js:536`). |
| P11: missing-folder dialog labels | Rejected, Pi parity. Pi asks "Session cwd not found" with a Yes/No confirm (`interactive-mode.js:2161`). |
| P17: hide typo-only aliases from completion | Rejected. `/status`, `/rename` and `/exit` match Claude Code habits, and completion already labels each one as an alias. |
| P7: add "until typo exits" to "Allow … for this session" | Rejected. Session approvals end at `/new`, so the new wording would be wrong. The hot-reload approval is a different action and keeps its own label. |
| P2: one provider hint wording; P6: shorter `/permissions` status | Deferred as low value. Each hint names a command that works. The `/permissions` help text was added on purpose in run 5. |
| P3: show the permission mode to new users; P13: `/permissions save` and links to the guard-rail commands | Need a product decision; listed for the owner. |
| P18, P19, P20 | P18: `/clear` is typo-only, not a Pi alias; the code comment is corrected. P19: `/reload` (Pi) and `/reload-app` (typo binary) do different things; kept. P20: `/whats-new` shows the FreePi service version on purpose. |

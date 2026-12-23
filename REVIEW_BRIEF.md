# Adversarial review brief

You review one area of `typo`, a terminal coding agent in Rust. Break it, prove the break, fix it.
Eight sessions run at once, each owning one area below. Edit only your area's source files and their
tests. Report problems in other areas; do not fix them.

## Setup
`git fetch origin main && git checkout -B claude/review-<area> origin/main` (do not build on the brief
branch). Read AGENTS.md and docs/ARCHITECTURE.md first.

## Method
1. **Find.** Start parallel subagents (the Workflow tool if you have it, else Agent), one per angle:
   panics (unwrap, index, slicing inside a character, overflow); lost or corrupted user data (partial
   writes, two processes on one file); races, deadlocks, leaked processes/threads, cancel and retry
   paths; security (permission bypass, path/symlink escape, secrets in argv, logs or world-readable
   files, untrusted project content executing before trust); hostile, huge, empty or malformed input;
   mismatch between docs/help and behaviour. Without subagents, do each angle yourself in turn.
2. **Challenge.** For each candidate, a different subagent tries to REFUTE it by tracing real callers
   and guards. Keep it only with a concrete input -> wrong result. No style, hypotheticals or features.
3. **Fix.** Write a regression test that FAILS before the fix, make the smallest root-cause fix, see it
   pass. If the test passes without the fix, the bug was not real: drop it. One commit per bug.
4. **Check.** `cargo test --locked --lib` plus the suites under tests/ that touch your area. Compare any
   failure with origin/main before calling it yours.

## Rules
- `unsafe_code = "forbid"`, no tokio, no new dependencies, never run `cargo fmt`, Pi 1.0.0 compatible.
- No mocks, fakes or simulated modes; use real processes and files, and the patterns already in tests/.
- Do not change screen wording or layout: another team is rewriting those. List such problems as notes.
- Update docs when behaviour changes. No secrets in output. Use no connectors (mail, Slack, etc.).
- No pull requests, no merges, no push to main. Push only your own branch, after every fix.

## Areas
- **core**: src/agent.rs, session.rs, session_picker.rs (logic), compaction.rs, context_budget.rs,
  stream.rs, events.rs, turn_input.rs and their helpers.
- **providers**: provider.rs, provider/, connection.rs, catalog.rs, anthropic.rs, responses.rs,
  codex_responses/, bedrock/, credentials and auth storage, models.json, OAuth flows, retries.
- **safety**: permissions.rs, shell.rs, shells, file/edit/search tools, sandboxing, hooks, codemode.rs,
  trust, web tools, secrets handling (`typo secret`).
- **extensions**: extensions.rs, extensions/ (JS), packages/, resources*, skills, hot_reload.rs,
  managed self-update, tools_manager.rs.
- **protocols**: mcp/, rpc.rs, acp_server.rs, bus.rs, print/JSON modes, lib.rs argument parsing, export.
- **agents**: subagent.rs, crew, automation.rs, trigger.rs, cron, tasks_loop.rs, workflow, goal, loop,
  worktrees, peers, dream, journal.
- **tui**: interactive.rs, interactive/, editor*.rs, terminal*.rs, wrap.rs, footer.rs, keybindings.rs,
  themes, images, clipboard: logic bugs only (crashes, lost input, wrong key/mouse target, bad widths).
- **freepi**: freepi/ (sessions, ads, shield, drive, checkpoints/undo, import, credits, rooms, video).
  Never click or open a real ad; never spend credits.

## Finish
Final message: branch and head commit; each fixed bug (file:line, P0-P3, trigger, fix, test name);
refuted candidates, one line each; bugs found but not fixed; exact test commands and results. If the
push fails, print the whole `git diff origin/main`.

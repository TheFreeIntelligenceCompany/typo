# Make Typo clear at every step

Typo is a terminal coding agent in Rust. The owner's goal: a person who has never seen it understands every
screen, always knows what a key will do, and finds tricky steps (above all adding a provider) simple. Fixes must
be uniform and repeatable: one wording, one key, one layout for the same thing everywhere.

This branch (`claude/ux-kit`) is a kit, not product code. Never merge it. Several cloud sessions run at once, each
with one **area** below; nobody will answer questions, so decide yourself.

## Setup
    git fetch origin ux/clear-everywhere claude/ux-kit
    git worktree add /tmp/ux-kit origin/claude/ux-kit
    git checkout -B claude/ux-<area> origin/ux/clear-everywhere
    cargo build --locked            # then: export TYPO_BIN=$PWD/target/debug/typo
    sudo apt-get install -y tmux fonts-dejavu-core python3-pil perl    # if missing
Read AGENTS.md, docs/UX_RULES.md (the 12 interface rules; they win over taste) and /tmp/ux-kit/findings/ (what
earlier first-time users stumbled on; most is fixed, so check before you act).

## Method
1. **Walk.** Start 2-3 subagents as first-time users, each with its own name, told to follow /tmp/ux-kit/GUIDE.md
   and given only a goal in plain words, never steps or source. They drive the real program with
   `/tmp/ux-kit/ux <name> ...`, judge at every single step whether it is clear, and look at the PNG of each new
   screen. Cover 100x30 and 60x18.
2. **Challenge.** Another subagent tries to refute each finding: reproduce it, check the rules, check the source.
   Drop anything not reproduced.
3. **Fix** the root cause in the shared component so every screen gets it. Extend docs/UX_RULES.md if a rule was
   missing. Add a test where logic changed. One commit per problem, with the documentation in the same commit.
4. **Walk again** with a fresh subagent on the new build. Repeat until a full walk has no blocker or major.

## Rules
- Never simulate, mock or fake a provider, in the product or in tests. There are no API keys here: do not look for
  any, and never type a real one. Made-up keys are fine for seeing how a refusal looks. If the area needs a real
  model, try Ollama with a very small model; if it cannot be installed, cover what works without one and list
  exactly what you could not see.
- `unsafe_code = "forbid"`, no tokio, no new dependencies, never run `cargo fmt`, stay Pi 1.0.0 compatible.
- Do not change FreePi consent or legal wording, do not accept consent for anyone, sign in to an account, open an
  ad or spend credits. No dollar amounts for the FreePi allowance. No disclaimers in product text.
- Stay in your area's files. For a shared file, keep the edit small. Do not reword what already follows the rules.
- Use no connectors (mail, Slack, documents). No pull request, no merge, no push to any branch but your own.
- Run `cargo test --locked --lib` and the tests/ suites you touch (always `terminal` and `slash_commands`). Compare
  a failure with origin/ux/clear-everywhere before calling it yours. Push after every fix.

## Areas
- **providers**: first start, trust question, sign-in, provider list and search, adding by address (OpenAI,
  Anthropic and local formats), wrong or expired key, no models, changing or removing a provider, picking and
  switching models. Files: src/interactive/provider_setup/, auth.rs, llama.rs, model picker, startup.
- **chat**: home, first message, slash menu, /help, /settings, themes, `!` commands, `@` files, errors and retries,
  skills, MCP add/remove, resume, tree, exit. Files: src/interactive.rs, transcript, editor*, mcp display, help.
- **control**: approvals, permissions, plans, goals, subagents, background shells, /panel, /undo, workflows, stopping
  things. Files: src/interactive/panel/, shells, subagent display, permissions wording.
- **pixels**: every dialog and screen at 120x36, 100x30, 80x24 and 60x18, in every theme: alignment, equal margins,
  cut text, contrast of at least 4.5, wide characters, resizing while open, colours missing (`NO_COLOR`,
  `TERM=xterm`). `px.py` measures these. Files: src/modal.rs, canvas.rs, width.rs, themes, footer.
- **mend**: no walking. (a) Run every suite under tests/ on the branch and fix each real failure; two macOS failures
  to look at are `shell_hooks_render_and_persist_in_both_editor_modes` and
  `terminal_signals_restore_the_terminal_and_reap_shell_children` in tests/terminal.rs, both new since the safety
  fixes to hooks and shells were merged (merge "cloud review: safety"). Decide whether the product or the script is
  wrong. (b) Compare README, docs/, src/help.txt, src/guide/, `typo --describe` with the behaviour on this branch and
  correct them, and complete the "Unreleased" part of the changelog from `git log origin/main..HEAD`.
  (c) Review `git diff origin/main...HEAD` as an adversary: lost data, leaked keys, hangs, two fixes that undo each
  other. Fix what you can prove with a test.

## Finish
Commit `docs/ux-review/<area>.md`: what was walked, each problem with before and after, what is still open and what
could not be seen. No screenshots in git. Final message: branch, head commit, and exact test results.

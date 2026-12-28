# Testing Typo on cloud machines

Claude Code cloud sessions test Typo without using anyone's computer. Two scheduled tasks use this page as their instructions:

| Task | Starts | Does |
| --- | --- | --- |
| Release check | every night at 2:00 New York time, for a release not checked yet | installs the published copy, runs all tests, then fuzzes and reviews what changed since the last release that was checked |
| Weekly fuzz | Sundays, 3:00 New York time | fuzzes and reviews one part of the code, a different one each week |

Both push fixes to a `claude/…` branch and open a draft pull request. They never merge or release.

## The environment

Create it once at [claude.ai/code](https://claude.ai/code): open the environment selector, then **New environment**.

- **Name:** Typo
- **Network access:** Limited, with **Allow package managers** ticked
- **Environment variables:** none. Everyone who can use the environment can read them, and the tests need no key.
- **Setup script:**

```bash
#!/bin/bash
set -e
rm -rf /opt/typo-setup
git clone --depth 1 https://github.com/TheFreeIntelligenceCompany/typo /opt/typo-setup
bash /opt/typo-setup/scripts/cloud/setup.sh
```

The setup script runs before a session starts, and its result is kept for about two days. `scripts/cloud/setup.sh` installs what the tests need, fetches the crates and builds Typo once.

`scripts/cloud/run.sh <command>` runs a command as an ordinary user with an empty environment: no keys from the machine, a network that has only 127.0.0.1, Node 24, `fd` and the warm build folder. Programs that talk to each other over TCP must run in one call. Run every build, test and copy of Typo through it. Run directly, the tests are root, find Node 22, and can send test prompts to a real provider with keys that happen to be on the machine.

```bash
bash scripts/cloud/run.sh cargo test --locked --lib
```

```bash
bash scripts/cloud/run.sh bash scripts/test_suite.sh < /dev/null
```

The two tasks need no connectors: when you create or edit one, remove them all.

To start a task by hand, open it at [claude.ai/code/routines](https://claude.ai/code/routines) and choose **Run now**.

## Instructions for every cloud run

Nobody will answer questions, so decide yourself. State only what you ran and saw.

1. Run `bash scripts/cloud/setup.sh` first; it is quick when the machine is ready. If it fails, find out why, report it, and stop.
2. Fetch the full history and tags. Read AGENTS.md and follow it, except that you must not release anything.
3. For a release check, first see whether there is anything to do (below). Then check that you can push: create your branch from `origin/main` and push it. If your branch is already there from a run that broke off, continue on it. Stop with a clear message if you cannot push.
4. Read the newest reports in `docs/reviews/`, on `origin/main` and on the `origin/claude/release-check-*` and `origin/claude/weekly-*` branches, and do not repeat what they covered.

**Method.** Use a workflow with at most 8 agents in all. *Fuzzers* run the real code and the built program on large amounts of generated input, from a small seeded generator that prints its seed on failure: start from valid input in the tests and docs, then cut, repeat, reorder, nest and corrupt it. *Readers* look for bugs with a concrete way to trigger them. *Refuters*, who are different agents, try to disprove every finding; drop what does not survive. Look for panics, hangs, unbounded memory or time, lost or changed user files, broken terminal output, and errors that are silent or do not say what to do next.

**Fixes.** Fix each surviving finding at its root cause with the smallest change and one regression test that fails without it. Keep a fuzz loop in the tests only if it runs in under two seconds with a fixed seed. Update the docs a fix affects and add lines to CHANGELOG.md under `## Unreleased`.

**Limits.**

- Run builds, tests and Typo only through `scripts/cloud/run.sh`, with a new empty `HOME` for each run of Typo: `bash scripts/cloud/run.sh sh -c 'HOME=$(mktemp -d) exec "$@"' sh <typo> --version`. Only `git`, `npm install` and fetching crates run outside it, because they need the network. Generated input goes only to Typo, never to an outside service. Use no connector and no outside account.
- No mock model providers, no unsafe code, no new dependencies, never `cargo fmt`.
- Never let fuzzing run random shell commands. Touch only this repository and throwaway folders you made. Never use this checkout as an undo target, and never use `/share`, `/bug` or an upload.
- Do not test ways around the protection of saved keys (`auth.json`, `secrets.json`).
- Stop only processes you started, by their own id.
- Never merge, tag, release, change GitHub workflows, or push to any branch but your own. The repository is public: put no keys, account names or private data in commits or reports.

**Finish.** Run the full suite once more. Commit and push the report the job names: what was run and how many inputs, each finding with its trigger, verdict, fix and test, the tests that fail and why, and what was not covered. If there are fixes, or a problem with the release, open one draft pull request with `gh api`, its title starting with what a user would notice. With nothing to fix, open none and delete nothing. End with a short summary in plain English, the most serious problem first.

## Release check

Branch `claude/release-check-<version>`, report `docs/reviews/release-<version>.md`. The version is that of the newest published `freepi-v*` release. If that report is already on that branch or on `main`, stop at once and say that nothing is new.

1. Install the published copy as a user would, outside the repository: `npm install --prefix <new folder> free-typo-code@<version>` (npm can lag the release by some minutes), then `chmod -R a+rX <new folder>`. Through `run.sh`, check that it starts, that `--version` gives this version, and that the first screens work in tmux at 100x30 and 60x18.
2. Run the full suite on the release tag, in its own folder: `git worktree add /opt/typo-release <tag>`, `CARGO_HOME=/opt/typo-cargo cargo fetch --locked` there, `chown -R typo: /opt/typo-cargo /opt/typo-release`, then start the main checkout's `scripts/cloud/run.sh` by its full path from that folder.
3. Fuzz and review `git diff <last release with a report, else the one before> <this release> -- src vendor`: faults the changes introduced, and the code around them.

## Weekly fuzz

Take the part whose number is the ISO week number modulo 8. Branch `claude/weekly-<date>-<part>`, report `docs/reviews/weekly-<date>-<part>.md`.

| No. | Part | Covers |
| --- | --- | --- |
| 0 | tools | reading, editing, searching and writing files, code mode, images |
| 1 | providers | request builders, stream decoders, sign-in replies, retries, cost sums, adding a provider |
| 2 | sessions | saving, resuming, forking, undo, export, compaction, a program killed during a write |
| 3 | extensions | the JavaScript host, hooks, MCP servers, packages, skills, templates |
| 4 | agents | subagents, 100 at once, the shared request line, messages between agents, workflows, tasks and loops |
| 5 | terminal | keys, pastes, dialogs, markdown, every screen from 40 to 200 columns, light and dark |
| 6 | permissions and shell | what each mode allows, rules, background shells, processes left behind |
| 7 | command line and protocols | flags, `-p`, RPC, JSON, ACP, `typo mcp serve`, settings files, updates |

Find the files for a part in [ARCHITECTURE.md](ARCHITECTURE.md).

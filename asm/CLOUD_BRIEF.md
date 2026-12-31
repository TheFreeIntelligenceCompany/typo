Rebuild typo entirely in hand-written x86-64 assembly, in the `asm/` folder of this repository.

You are the lead. Read `asm/DESIGN.md`, `asm/workflow.js` and `AGENTS.md`. Work on the branch `feat/typo-asm`; check it out if it is not current.

1. Confirm that the machine is Linux x86-64, that you can install `nasm`, and that `git push --dry-run origin HEAD:feat/typo-asm` succeeds, that the Workflow tool is available to you, and that Rust 1.89 or newer is present or can be installed for the reference build. If any of these fails, stop and report it. Nobody is watching this session to answer permission prompts, so do not edit `.git/hooks`, git configuration or Claude settings. Always push with an explicit destination branch, `feat/typo-asm` or `asm/*`.
2. Run a workflow. The owner asked for one explicitly and approved running waves 1 to 4 and, on 2026-12-31, up to twelve more, 5 to 16. Call the Workflow tool with `scriptPath` set to the absolute path of `asm/workflow.js` and `args` set to `{"wave": 1, "lead": "<your session link>"}`. Always pass `lead`, exactly as `Lead:` in `asm/STATUS.md` has it.
3. When it finishes, check the result yourself: read the GitHub test run of the pushed commit once it is complete (below; do not repeat the whole suite yourself), use the program in tmux, and read `asm/PARITY.md` and `asm/BENCHMARKS.md`. Fix what is wrong, commit and push.
4. If the program builds, its tests pass, the review really ran, and no blocking review finding remains, run waves 2, 3 and 4 the same way, one after the other. If not, repair that first. Before wave 3, add a section "Interactive and runtime behaviour" to `asm/PARITY.md` with one row for each behaviour of the Rust version that no row names, for example LaTeX, mouse, document panel, transcript search, each picker, completion, what Secret Shield does to tool calls, and hot reload.
5. After wave 4, run waves 5 to 16 the same way while `asm/PARITY.md` has `open` rows. Group the open rows yourself into at most five modules that touch different files, and pass them: `{"wave": 5, "lead": "...", "modules": [["subagents", "exact row names; Rust files"], ...]}`. Put what a user meets every day first: subagents, pickers, slash commands, settings, sign-in. Rows that only need a table (provider addresses, environment variables that are read or removed) go together in one module. One wave at a time, at most nine agents per wave.
6. Stop when no row is open, after wave 16, or when two waves in a row close fewer than 15 rows between them. Say which it was.

## Handing over

The owner's computer may be off. Everything must be in GitHub, and another cloud session must be able to continue from there.

- `asm/STATUS.md` says who leads and where the work is: `Lead:` your session link, `State:` `running`, `finished` or `needs owner` with the reason, `Wave:` number and step, `Args:` the exact args of the running wave, `Updated:` UTC time, `Takeovers:`, then a line for each finished wave with rows closed, size, idle memory and test result. Commit and push it when you start, before and after each wave, and when you finish.
- A scheduled task looks every three hours. If nothing was pushed to `feat/typo-asm` or `asm/*` for five hours and the state is `running`, it puts its own session link in `Lead:` and continues from the last pushed state. So have agents push their working steps, and fetch before each wave: if `Lead:` names another session, stop and leave the work to it.
- GitHub tests each push to `feat/typo-asm` on a clean machine. Before the next wave, look at the latest run (`https://api.github.com/repos/TheFreeIntelligenceCompany/typo/actions/workflows/asm-test.yml/runs?branch=feat/typo-asm&per_page=3`, no login needed) and repair what failed there.

Push after every wave so that no work exists only on this machine. Do not open or merge a pull request, push to `main`, publish a release or package, or delete branches you did not create. Do not ask for or print credentials; mark what needs one as `untested`.

Finish with a report: what works and how you observed it, the measured size, speed and memory next to the Rust version, the number of `done`, `untested`, `open` and `blocked` rows, and what is missing.

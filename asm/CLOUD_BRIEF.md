Rebuild typo entirely in hand-written x86-64 assembly, in the `asm/` folder of this repository.

You are the lead. Read `asm/DESIGN.md`, `asm/workflow.js` and `AGENTS.md`. Work on the branch `feat/typo-asm`; check it out if it is not current.

1. Confirm that the machine is Linux x86-64, that you can install `nasm`, and that `git push --dry-run origin HEAD:feat/typo-asm` succeeds, that the Workflow tool is available to you, and that Rust 1.89 or newer is present or can be installed for the reference build. If any of these fails, stop and report it. Nobody is watching this session to answer permission prompts, so do not edit `.git/hooks`, git configuration or Claude settings. Always push with an explicit destination branch, `feat/typo-asm` or `asm/*`.
2. Run a workflow. The owner asked for one explicitly and approved running all four waves. Call the Workflow tool with `scriptPath` set to the absolute path of `asm/workflow.js` and `args` set to `{"wave": 1}`.
3. When it finishes, check the result yourself: build from a clean checkout, run `make test`, use the program in tmux, and read `asm/PARITY.md` and `asm/BENCHMARKS.md`. Fix what is wrong, commit and push.
4. If the program builds, its tests pass, the review really ran, and no blocking review finding remains, run waves 2, 3 and 4 the same way, one after the other. If not, repair that first.
5. After wave 4, keep closing `open` rows in `asm/PARITY.md` until none is left. Stop earlier if a full pass over the open rows closes none of them, and say why.

Push after every wave so that no work exists only on this machine. Do not open or merge a pull request, push to `main`, publish a release or package, or delete branches you did not create. Do not ask for or print credentials; mark what needs one as `untested`.

Finish with a report: what works and how you observed it, the measured size, speed and memory next to the Rust version, the number of `done`, `untested`, `open` and `blocked` rows, and what is missing.

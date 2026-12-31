export const meta = {
  name: 'typo-asm-wave',
  description: 'Build one wave of the assembly rebuild of typo: modules in parallel, integrate, review, fix',
  phases: [
    { title: 'Foundation', detail: 'shared core in wave 1, smaller code in wave 3' },
    { title: 'Modules', detail: 'separate git worktrees' },
    { title: 'Integrate', detail: 'merge, test against the Rust build, measure' },
    { title: 'Review', detail: 'adversarial review of the merged result' },
    { title: 'Fix', detail: 'repair confirmed findings' },
  ],
}

const WAVES = {
  1: [
    ['provider', 'curl transport, SSE decoding, OpenAI chat completions, OpenAI Responses and Anthropic Messages adapters, streaming tool calls, cancellation. Spec: connection.rs, stream.rs, stream_json.rs, provider.rs, responses.rs, anthropic.rs, tool_history.rs'],
    ['tools', 'read, write, edit, bash, grep, find, ls, with the same schemas, limits, truncation, diffs and error text. Spec: tools.rs, read_tool.rs, edit.rs, shell.rs, search.rs, file_mutation.rs. Images may stay open until wave 3'],
    ['session', 'argument parsing, settings.json, models.json, auth.json, model catalog, project trust, and Pi v3 session files: create, append, resume, continue, fork, list, migrate. Spec: lib.rs, resources.rs, model_config.rs, catalog.rs, session.rs, session_message.rs, session_list.rs'],
    ['agent', 'system prompt, context files, turn loop, parallel tool scheduling, steering and follow-up, events, and the print, json and rpc modes plus --describe. Spec: agent.rs, events.rs, context.rs, system_prompt.rs, rpc.rs'],
    ['tui', 'terminal setup and restore, key decoding, editor, wrapping and widths, streamed transcript, tool rows, footer, slash command entry, regular and fullscreen modes, resize and signals. Spec: terminal.rs, stdin_buffer.rs, editor*.rs, wrap.rs, interactive.rs, footer.rs'],
  ],
  2: [
    ['policy', 'permission modes and rules, shell command classification, hooks, spending limits, secrets. Spec: permissions.rs, hooks.rs, decision.rs, classifier.rs, agent/spend.rs'],
    ['context', 'compaction, idle compaction, context budget, retry, prompt cache handling, todo, goal and loop. Spec: compaction.rs, context_budget.rs, retry.rs, cache_warmer.rs, tasks_loop.rs'],
    ['mcp', 'MCP stdio and HTTP clients, registry, tool_search, typo mcp commands and typo mcp serve. Spec: mcp/'],
    ['agents', 'subagents, groups, message bus with HMAC-SHA256, workflows, background shells, agent modes. Spec: subagent.rs, subagent/, bus.rs, workflows.rs, background_shells.rs, coordinator.rs'],
    ['screens', 'Markdown and LaTeX rendering, themes, keybindings, model and session pickers, settings, panel, document panel, completion, transcript search. Spec: interactive/, session_picker.rs, doc_panel.rs, keybindings.rs, editor_completion.rs'],
  ],
  3: [
    ['freepi', 'FreePi API, catalog, tools, Secret Shield, startup choice, balance. Spec: freepi/, startup_session.rs, balance.rs'],
    ['signin', 'every supported OAuth and device flow, accounts, auth commands. Spec: *_oauth.rs, auth_command.rs, accounts.rs, account_records.rs'],
    ['providers2', 'Google, Vertex, Bedrock with SigV4, Mistral, Azure, Cloudflare, Codex Responses, Pi Messages. Spec: the files with those names. Also every row of "Known provider addresses" and every *_API_KEY row: one table generated from src/provider_names.rs by a script in asm/scripts/, and one test that compares all of them with the Rust executable. Start with that table'],
    ['acp', 'ACP server and external harnesses including Claude Code. Spec: acp_server.rs, harness/, claude_code.rs'],
    ['media', 'BMP, PNG, JPEG, GIF and WebP decoding, resizing, terminal images, clipboard, preview of video, audio and meshes. Spec: image.rs, media/, media_file.rs, terminal_image.rs, mesh.rs, clipboard*'],
  ],
  4: [
    ['screens2', 'what wave 2 left of the screens: model, session and tree pickers, settings, theme chooser, panel, document panel, completion, transcript search, title line, and the slash commands and key actions that need them. Spec: interactive/, session_picker.rs, doc_panel.rs, keybindings.rs, editor_completion.rs'],
    ['extensions', 'JSONL host for Node extensions and Code Mode. The existing JavaScript in ../src/extensions and ../vendor is loaded, not rewritten. Spec: extensions.rs, codemode.rs'],
    ['packages', 'package install, remove, update, tools manager, self-update, skills, hot reload. Spec: packages/, tools_manager.rs, skills.rs, hot_reload.rs'],
    ['automation', 'cron, trigger, automation, classify, Telegram remote and hive. Spec: automation.rs, trigger.rs, classifier.rs'],
    ['history', 'HTML export, journal, dream, import from other tools, undo checkpoints. Spec: export.rs, journal.rs, dream.rs'],
  ],
}

const input = typeof args === 'string' ? JSON.parse(args) : args
const wave = Number(input && input.wave)
if (wave > 2 && !input.lead) throw new Error('asm/CLOUD_BRIEF.md has changed. Fetch feat/typo-asm, read it again and follow it: it asks for "lead" in args, asm/STATUS.md, waves up to 16 and new ledger rows before wave 3.')
// Waves 5 to 16 take their modules from the lead, who groups the open rows of PARITY.md.
const modules = WAVES[wave] || (wave >= 5 && wave <= 16 && input.modules)
if (!Array.isArray(modules) || modules.length < 1 || modules.length > 5 || !modules.every(m => m.length === 2 && /^[a-z][a-z0-9_]*$/.test(m[0]) && m[1]))
  throw new Error('pass {"wave": 1} to 4, or {"wave": 5} to 16 with "modules": [["name", "scope: exact ledger rows and Rust files"], ...], at most 5')

const RESULT = {
  type: 'object',
  properties: {
    branch: { type: 'string' }, commit: { type: 'string' },
    done: { type: 'array', items: { type: 'string' } },
    notDone: { type: 'array', items: { type: 'string' } },
    evidence: { type: 'string', description: 'exact commands run and their decisive output' },
  },
  required: ['branch', 'commit', 'done', 'notDone', 'evidence'],
}
const REVIEW = {
  type: 'object',
  properties: {
    findings: { type: 'array', items: {
      type: 'object',
      properties: { file: { type: 'string' }, line: { type: 'integer' }, severity: { type: 'string', enum: ['blocking', 'minor'] }, problem: { type: 'string' }, reproduction: { type: 'string' } },
      required: ['file', 'severity', 'problem', 'reproduction'],
    } },
  },
  required: ['findings'],
}

const RULES = `Read asm/DESIGN.md and the repository AGENTS.md first; both are binding. The Rust sources in src/ are the specification: read the owning files before writing.
Hand-write NASM x86-64. No C, no compiler output, no libc, no mocks or fake servers. Do not edit anything outside asm/. Document this build inside asm/ only; that overrides the AGENTS.md rule about updating README.md and docs/.
All build output goes in asm/build/, which is git-ignored. Give every test its own temporary HOME, and use a private tmux server (tmux -L asm-<your label>). Stop only processes you started, by PID.
The Rust reference executable is target/release/typo in the main checkout. Only the foundation and integration agents build it; others use it by absolute path.
Never print or commit a credential. Never push to main, force-push, delete a branch you did not create, or open, merge or close a pull request.
Report only what you ran and saw. List anything missing, failing or untested in notDone; a stub counts as not done.${input.lead ? `
Before every push, fetch and read asm/STATUS.md on origin/feat/typo-asm. If its Lead: line is not ${input.lead}, another session has taken over: push nothing and return.` : ''}
Push working steps at least every hour, so that nothing is lost when this machine ends.`

let base = 'the current HEAD of feat/typo-asm'
if (wave === 1) {
  phase('Foundation')
  const f = await agent(`${RULES}
Task: on branch feat/typo-asm in the main checkout, build the shared core listed under "Core" in asm/DESIGN.md, the Makefile (build, test, size, bench), the entry points in src/hooks.inc, the Rust reference executable (cargo build --release --locked; install a new enough Rust if needed), --version and --help, the test runner, and PARITY.md filled from the Rust sources with honest states. Install nasm and binutils if absent. Test the JSON parser and writer on nested, Unicode, malformed, truncated and very large input. Five agents will build on these interfaces at once, so make them complete and document each global. Create one stub file per module, asm/src/<module>.asm, for the modules of all waves, and let the Makefile collect src/*.asm by wildcard so that no two modules edit the same file. Modules by wave: ${JSON.stringify(WAVES)}. Commit and push feat/typo-asm.`,
    { label: 'foundation', phase: 'Foundation', schema: RESULT, model: 'opus' })
  if (!f) throw new Error('foundation agent returned nothing')
  base = f.commit
  log(`Foundation at ${f.commit}; not done: ${f.notDone.length}`)
}

// Every module of a wave copies the shared macros, so they get smaller before the next modules.
if (wave === 3) {
  phase('Foundation')
  const f = await agent(`${RULES}
On feat/typo-asm in the main checkout, make the program smaller without losing a feature or a check. After wave 2 it has 755 284 bytes without embedded data; the budget is 262 144. First measure where the bytes are, by section, by source file and by macro, and write the table to asm/BENCHMARKS.md. Then take the largest first. Leads counted in the sources, to be measured and not trusted: ENTER (1435 uses) and LEAVE (2128) expand in full, and a shared epilogue is one jump; FUNC and PRIV align 2237 functions to 16 bytes, which only hot loops need; 4295 text constants in macros are 1422 distinct ones, about 23 000 bytes twice (if you merge them with the linker, check that relocations into merged sections are right and that texts with a NUL inside survive); JGET, JSTR, STREQ and JSET* expand to about 20 bytes per use; mcp_client, mcp_serve, mcp_registry, provider_* and tools_* may hold their own copies of helpers that belong in the core. Turn repeated instruction sequences into tables or shared routines. Keep the macro names and their contracts so that other modules still assemble. Idle memory was 864 KiB here but 1320 KiB on a GitHub runner, over the budget of 1 MiB: make large static buffers smaller or allocate them when first used. Run make test and make bench before and after; startup must not get slower. All modules of this wave wait for you: stop after about two hours and report what is left. Commit and push after each step that saves bytes, with the number in the message.`,
    { label: 'smaller', phase: 'Foundation', schema: RESULT, model: 'opus' })
  if (!f) throw new Error('the size agent returned nothing')
  base = f.commit
  log(`Smaller at ${f.commit}; not done: ${f.notDone.length}`)
}

phase('Modules')
const built = await parallel(modules.map(([name, scope]) => () =>
  agent(`${RULES}
Module "${name}" of wave ${wave}. Scope: ${scope}.
Work in your own worktree ../asm-${name} on the branch asm/w${wave}-${name}. Run git fetch first. If the worktree exists, continue in it. Else if origin/asm/w${wave}-${name} exists from an interrupted run, run git worktree add -B asm/w${wave}-${name} ../asm-${name} origin/asm/w${wave}-${name} and merge origin/feat/typo-asm into it. Else create the branch from ${base === 'the current HEAD of feat/typo-asm' ? 'origin/feat/typo-asm' : base}. Use absolute paths in your worktree and never edit the main checkout. Other agents are building the other modules (${modules.map(m => m[0]).filter(n => n !== name).join(', ')}) in their own worktrees; do not touch those.
${wave < 5 ? `Own asm/src/${name}*.asm and asm/tests/*${name}*.` : `Own the assembly files that your scope names, new files asm/src/${name}*.asm, and asm/tests/*${name}*.`} If a core file needs a change, keep it small and additive and name it in evidence. Do not edit PARITY.md; the integrator updates it from your result.
Start by listing every open row of asm/PARITY.md that your scope covers, in all its sections: subcommands, flags, slash commands, key actions, tools, settings, file formats, and each environment variable and provider address that your Rust files read. That list is your work. Wave 2 closed only 44 rows because modules returned after the first working part; you are finished when each row on your list works and has a test, or needs an account this machine does not have, or meets a reason for blocked in DESIGN.md. Work up to about three hours (check date), then push and return even if rows remain; the other modules wait for the slowest. Before that, do not return because a part works or a milestone is reached: commit, push and take the next row. In done, give each closed row by its exact name with its test; in notDone, each remaining row with what you tried.
Write small code: look for a helper in the core before writing one, use tables, and record the bytes your module adds. Test against the real Rust executable where both accept the same input. Commit in working steps and push asm/w${wave}-${name}.`,
    { label: `build:${name}`, phase: 'Modules', schema: RESULT, model: 'sonnet' })))
const ok = built.filter(Boolean)
const missing = modules.filter((_, i) => !built[i]).map(m => m[0])
if (missing.length) log(`No result from: ${missing.join(', ')}`)

phase('Integrate')
const merged = await agent(`${RULES}
Integrate wave ${wave} on feat/typo-asm. Module results, which are claims to check and not proof: ${JSON.stringify(ok)}. Modules without a result: ${missing.join(', ') || 'none'}; inspect their branches if they exist.
Merge each asm/w${wave}-* branch, resolve conflicts, connect the modules, and make the complete program work: run it as a user would in print, json, rpc and terminal modes (tmux for the terminal). Build the Rust version with cargo build --release --locked and compare behavior and the budgets in DESIGN.md. Write the measured numbers to asm/BENCHMARKS.md and update every affected PARITY.md row. Run make test. Commit and push feat/typo-asm. Remove the module worktrees after their work is merged and pushed.`,
  { label: 'integrate', phase: 'Integrate', schema: RESULT, model: 'opus' })
if (!merged) throw new Error('integration agent returned nothing; module branches are pushed')

phase('Review')
const review = await agent(`Review asm/ on feat/typo-asm at ${merged.commit}. Do not change files. Read asm/DESIGN.md. Try to break it: memory errors on hostile or large input, unchecked syscalls, leaked file descriptors or children, credentials in argv or logs, session file damage on a crash or two writers, terminal left in raw mode, wrong results compared with the Rust version. Also check that code is hand-written assembly, that tests do not use mocks, and that rows marked done in PARITY.md really work: run a sample of at least 20. Give a reproduction you ran for each finding.`,
  { label: 'review', phase: 'Review', schema: REVIEW, model: 'opus' })

let fixed = null
if (review && review.findings.length) {
  phase('Fix')
  fixed = await agent(`${RULES}
On feat/typo-asm, reproduce each finding, fix the cause and add a test that fails without the fix. If a finding is wrong, say so with evidence. Correct PARITY.md rows that claimed too much. Run make test, commit and push. Findings: ${JSON.stringify(review.findings)}`,
    { label: 'fix', phase: 'Fix', schema: RESULT, model: 'opus' })
}
return { wave, missing, merged, review: review || 'REVIEW DID NOT RUN', fixed, next: 'Fetch feat/typo-asm and read asm/CLOUD_BRIEF.md again before the next wave: it has changed.' }

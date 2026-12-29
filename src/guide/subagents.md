# Subagents

Subagents run a focused task in their own context, in parallel. They are on by default in the terminal and off in `-p`, `--mode json` and `--mode rpc` unless you pass `--subagents`. `--tools`, `--no-tools`, `--no-builtin-tools` and a `defaultTools` setting that names its own list also turn them off in the terminal; add `--subagents` to keep them with `--tools` or `--no-builtin-tools`.

- `subagent` starts a single task or a group. For a single task, `background: true` returns a handle. With `tasks`, `background: true` starts each task as its own background agent with its own handle, up to `maxSubagents`, and names any that did not start. `chain` and `workflow` always run in the foreground. A background child lives no longer than the Typo process that started it: it survives a reload, and stops when that process quits. An agent's own background agents stop when it answers, so it calls `wait_subagent` first. A message to a finished agent continues it and is listed under Messages in `/panel`.
- `wait_subagent` waits for, inspects or aborts them; without a name it returns as soon as some background agents finish, or you type a message, with the results the model does not have yet; `action: "wait_all"` waits for every one
- `send_message` and `list_peers` let agents talk to each other; `--peer-bus` connects separate Typo sessions in the same folder

Limits per task tree: depth 3 (`--max-subagent-depth N` changes it), 100 running at once and 1000 in total (`maxSubagents` and `maxSubagentsTotal` in `settings.json`). Only single agents, including `tasks` started with `background: true`, can start agents of their own; members of a group, chain or workflow cannot. All Typo sessions on this computer share one line per provider: when the provider says to slow down, requests wait for their turn. Several API keys for one provider share the work.

## Rights

A subagent is a new session with the same tools and permissions as the session that starts it. The caller can restrict it with `read_only: true` or a shorter `tools` list, and can never widen it. The permission mode is the one the session is in when it starts the agent, also one set with `/permissions` and not saved. The project's `.pi` files and the permission rules can still make it stricter. An agent that is running keeps the mode it started with. In a project with its own rules, `cwd` must stay the session's folder, since a child reads those only from the folder it starts in. A project has its own rules when it has `.pi/permissions.json`, or its `.pi/settings.json` has hooks, a `permissionMode` other than `unrestricted`, a `permissionClassifierThreshold`, or cannot be read.

**Typo answers its agents' routine questions.** In `ask` and `auto` mode, in the interactive program, a question from one of the session's own agents first meets fixed rules in code. These send it to you, and the model is never asked:
- an `ask` rule that matches this call, a hook, a plan step, or a tool that an extension, SDK or MCP server provides (only Typo's own `read`, `ls`, `grep`, `find`, `edit`, `write` and `bash` can be answered);
- a tool argument Typo does not know (such as `file_path`, a working folder or environment for `bash`, or `background`), or a call longer than 6,000 characters;
- invisible or direction-changing characters;
- a path outside the agent's folder (links and `..` resolved; a link that leads nowhere, or a path that cannot be resolved, counts as outside), or any path part that starts with a dot (`.git`, `.env`, `.cargo`, `.npmrc`, `.vscode` and so on);
- credentials, Typo's own settings, deleting or overwriting, and every shell command that is not made only of known simple steps.

A shell command is answered only if it has no shell features (`$`, backticks, `|`, `;`, `>`, `<`, wildcards, a lone `&` and the like; only `&&` joins steps), and each step is a program from Typo's list with options from that program's own list, spelled exactly. Joined short options (`-la`) count only when every letter is listed and only the last one takes a value. Other options, shortened ones (`--amen`) and values glued to a short option (`-n5`) go to you. Every operand must be a path inside the folder. The list holds read-only tools (`ls`, `cat`, `head`, `tail`, `wc`, `grep`, `rg`, `sort`, `uniq`, `diff`, `tree`, `file`, `stat`, `du`, `find` without actions), `echo`, `mkdir`, `touch`, `cd` to the agent's own folder only, `cp` and `mv` with two names and a target that does not exist yet (`mv` does not move folders), local git steps (`status`, `diff`, `log`, `show`, `add`, `commit -m`, branch listing, `switch`, `stash list`/`show` and similar), and `cargo build`, `check`, `test`, `clippy`, `doc`, `fmt`, `tree`, `metadata`. Pushing, tags, resets, rewriting history, git settings, `make`, `npm`, scripts, installs, the network, `sudo` and stopping processes always go to you. **`cargo build`, `test`, `clippy`, `check` and `doc` run the project's own code (build scripts, macros, tests), which the agent may have just written**; the model is told so and allows them only when running that code belongs to the task.

What is left is sent, once, to the session's current model and connection, with your last five messages and the agent's task; the agent's text and the call are given as JSON and marked as untrusted. It answers allow, deny or "ask the user". Anything else, a 20-second wait, an error, a stop or a reached spending limit sends the question to you. Its answer covers that one call only; a refusal and its reason go back to the agent. When you are asked, the dialog adds a short line saying why. The agent shows "checking with Typo" while this runs (that time counts toward its time limit) and "waiting for your approval" only when you are asked (that time does not). Its answers are listed under "Typo answered" in the agent's details in `/panel` > Agents and `/tasks`, and are kept when the agent list is saved. The cost counts in the session. After `/model` or a sign-in change the next question goes to the new model. A virtual model (such as FreePi Fusion) does not answer agents: their questions come to you. An agent started by another agent, print, JSON, RPC and ACP runs, and `unrestricted` and `read-only` work as before. Agents that run inside Typo's own process (the in-process transport, used on Windows) are not changed.

Native children start without extensions, so a JavaScript extension's `tool_call` handlers do not check their calls; use permission rules or hooks for limits that children must keep.

Claude Code, Codex and ACP agents cannot apply Typo's rules, tool list or hooks, so Typo chooses between three levels:

- **Everything.** Your session is unrestricted, has `bash`, `edit` and `write`, and has no `deny` or `ask` rules and no hooks or extensions that check tool calls. The external agent runs without permission checks or sandbox (`--dangerously-skip-permissions` for Claude Code, `danger-full-access` for Codex). Typo's own block on credential files does not apply inside it.
- **The external agent's default limits.** Your session has all three tools, but asks for approval or has rules or hooks. Claude Code accepts edits and the shell commands it considers safe, and Codex stays in its workspace sandbox. Your rules and hooks are not checked inside it.
- **Read-only.** You asked for it, or your session lacks one of the three tools.

Claude Code run this way does not ask about workspace trust itself. In a folder whose files you have not trusted in Typo, one that has `.claude/settings.json` or `.claude/settings.local.json` is started with your user settings only (`--setting-sources user`), so the project's hooks and permission rules do not load. `/trust` saves that decision.

At the second level, the question that starts the agent says what it will do without asking, for example `Claude Code can edit files here without asking you.` If nothing asks (an allow rule, `Allow starting any agent until you exit`, or an unrestricted session with rules), the same sentence appears in the conversation. An agent that only reads carries no sentence.

`permissionMode` for a harness in `harnesses.json` replaces the default, `"inherit"`. For example, `"plan"` or `"read-only"` keeps it read-only and `"acceptEdits"` keeps it at the second level. If a group task names a role for which you have an agent file that cannot change files, that limit applies.

`/panel agents` (or `/tasks`) shows running and finished subagents. Enter opens one at its newest output. What subagents spend is included in the cost in the footer and `/session`. An agent persona from `agents/*.md` can be chosen per subagent.

## Task groups

Choose one mode per `subagent` call. Use `tasks` for up to 100 independent tasks or `chain` for up to eight ordered steps. Each entry contains an `agent` and a `task`, plus an optional `role` (a short title for the agent list, such as `Web page`) and `read_only`. A group also takes `timeout_secs` and `max_turns`, which apply to each child (the default limit is 600 seconds each). An agent stopped by `max_turns` before it finishes fails and says so. Codex, OpenCode and ACP agents have no turn limit to set, so only `timeout_secs` bounds them. Every role inherits the parent's permission mode and tool scope. Only the planner inside a `workflow` is always read-only. If you pass `--no-context-files`, native children also skip project instruction files. A chain ends when any step fails.

For example, this chain passes the scout's reply into the reviewer's instructions.

```json
{"chain":[{"agent":"scout","task":"Find the parser."},{"agent":"reviewer","task":"Check this finding. {previous}"}]}
```

For a larger goal, use `workflow` with a single `goal` field. A planner submits the tasks, the workers run at once and a reviewer checks the results. Each member handles only its assigned work. Press Esc during the parent turn to stop running and queued tasks. The summary shows any failed steps.

## Git in read-only children

A read-only native child has no shell. If it can `read`, it also gets `git_inspect`: `status` (staged, unstaged and untracked), `diff` (unstaged, `staged`, a revision, `a..b` or `a...b`), `log`, `show` and `blame`. It runs `git` directly, shows at most 50 KB per call and stops after 30 seconds. External diff tools, textconv and clean/smudge filters, fsmonitor, hooks and signature checks are switched off, so a file that depends on a filter (Git LFS, for example) can show as modified. Submodule contents are not compared. `diff`, `show` and `blame` leave out files that the `read` tool would refuse or ask about; `status` and `log` still name them. External harness children and custom agents with their own `tools` list do not get it unless the list names it.

## Follow-ups and full reports

`send_message` to a child of yours that completed continues it: it keeps its conversation, tools, working directory, model and permissions, and `wait_subagent` (or `expect_reply: true`) returns the answer. The permission mode the session is in now applies, stricter or looser. A follow-up counts as one run against the tree limit. This works for single and grouped children, as long as the parent session's process runs. Stopped or failed children, external harness children and children that finished before a hot reload cannot be continued; start a new one. Until the parent exits, the conversations are kept in a private `0700` folder, `/tmp/typo-<uid>/sa-conv-*` (under `XDG_RUNTIME_DIR` if it is set); a parent agent that is stopped loses it when the main session ends. Only killing the main session leaves the folder behind.

A group result shows up to 16 KiB of each report, and a small context window shortens each agent's part further. `wait_subagent` with that agent's `subagent_id` returns its full report. If you stop a group, the result still holds the reports of those that had finished.

## Coordinator Mode & Persistent Worker Sessions

- Switch into the built-in **Coordinator** agent with `/agent coordinator` (or start directly with `typo --agent coordinator --subagents`). Switching via `/agent <name>` hot-reloads `agents/*.md` from disk and starts a clean fresh session with the agent's dedicated system prompt and tools (pass `--compact` to carry over a factual-only summary of what you were working on, or `--keep` to switch in place).
- In Coordinator mode, the main session is restricted to orchestration tools (`subagent`, `wait_subagent`, `send_message`, `list_peers`, `todo`, `load_tools`, `workflow_*`) so it never edits files or runs shell commands directly — while spawned worker sessions still receive full coding tools.
- Pass `persistent: true` or `session_id: "<id>"` to `subagent` to create or reopen a persistent Typo worker session. Follow-up `subagent` calls with the same `session_id` resume that worker's full conversation history.

## Savable, Reusable Workflows

Multi-step parallel pipelines can be saved as JSON DAGs under `~/.typo/agent/workflows/<name>.json` (or `<project>/.pi/workflows/<name>.json` in trusted projects). A project file that cannot be read or is not a valid workflow is reported when you run its name; the global workflow of that name is not run in its place. The listing omits it. When two files in one folder hold the same name, `<name>.json` is used, or else the first by file name. A run is the file it was read from, whatever `runId` it holds. Braces that are not a placeholder stay as written, and in `/workflow run` an apostrophe inside a word is an ordinary character. A step still runs after a skipped step that says `onError: continue`, and stopping all agents stops the workflow too:
- Load the deferred workflow tools via `load_tools("workflow")`: `workflow_save`, `workflow_list`, `workflow_run`, `workflow_status`.
- Steps whose `dependsOn` are satisfied run concurrently via `SubagentManager`, with `{{inputs.<k>}}` and `{{steps.<id>}}` template interpolation and per-step `agent`, `model`, `tools`, `readOnly`, and `onError` (`fail` | `continue`).
- Every run persists its state to `~/.typo/agent/workflow-runs/<run-id>.json` (`0600`) so failed runs can be resumed from the failing step without re-running completed stages. A step's output, shown in the report and filled into `{{steps.<id>}}`, is its agent's answer. In the terminal, a working line shows while `/workflow run` or `resume` is at work, and Esc stops it. A step whose `{{…}}` placeholder has no value fails the run. A step's `readOnly` must be `true` or `false` and its `tools` a list of names, or the workflow is refused. A step waits while `maxSubagents` agents are running. `/workflow run` refuses a word without `=`, and an input name the workflow neither declares nor uses. Resuming runs a completed step again when a step it depends on runs again. A run left `running` by a process that quit or crashed can be resumed; one that is still executing cannot.
- Interactive command: `/workflow [list|show|run|runs|status|resume|delete]` (alias `/wf`); CLI: `typo workflow list|show|runs|status|delete`.

"""Permissions, hooks, redaction and the spending limit around real tool calls, beside the
Rust executable. The model is the real one of turns.py."""
import json
import os
import time

import turns
from support import same
from turns import whole

PATIENCE = 900      # seconds: a loaded machine answers slowly


def both(case, settings, prompt, files=(), arguments=(), prepare=None):
    """One print run of each program; returns (exit code, stderr, calls, side) for each."""
    out = []
    for side in turns.sides(case, settings=settings):
        side.put(dict(files))
        if prepare:
            prepare(side)
        done = side.run("-ns", *arguments, "-p", prompt, input=b"", timeout=PATIENCE)
        entries = side.session()
        calls = [turns.plain(list(call), side) for call in turns.calls(entries)]
        out.append((done.code, turns.plain(done.err.decode(), side), calls, side))
    return out


def alike(runs, what):
    ours, theirs = runs
    same(ours[0], theirs[0], f"{what}: exit code\n{ours[1]}\n{theirs[1]}")
    same(ours[1], theirs[1], f"{what}: stderr")
    same(ours[2], theirs[2], f"{what}: tool calls")


@whole
def test_nobody_to_ask(case):
    runs = both(case, {"permissionMode": "ask"}, turns.WRITE)
    alike(runs, "ask")
    assert not os.path.exists(f"{runs[0][3].own}/made.txt") and "blocked in non-interactive mode" in runs[0][2][0][3]


@whole
def test_read_only_and_deny_rule(case):
    alike(both(case, {"permissionMode": "read-only"}, turns.WRITE), "read-only")

    def deny(side):
        with open(f"{side.agent}/permissions.json", "w") as file:
            json.dump({"deny": [{"tool": "write", "reason": "not today"}]}, file)

    runs = both(case, {}, turns.WRITE, prepare=deny)
    alike(runs, "deny rule")
    assert "not today" in runs[0][2][0][3], runs[0][2]


@whole
def test_hooks_around_a_call(case):
    """PreToolUse sees the call and can refuse it; PostToolUse feedback reaches the model."""
    record = 'cat >> "$HOME/seen"; echo >> "$HOME/seen"'
    block = {"hooks": {"PreToolUse": [{"matcher": "Write|Edit", "hooks": [
        {"type": "command", "command": record + "; echo 'writing is off' >&2; exit 2"}]}]}}
    runs = both(case, block, turns.WRITE)
    alike(runs, "blocked")
    same(runs[0][2][0][2:], [True, "writing is off"], "the reason is the result")
    seen = []
    for run in runs:
        with open(f"{run[3].home}/seen") as file:
            payload = json.loads(file.readline())
        for key in ("session_id", "transcript_path", "tool_use_id"):
            assert payload[key], key
            payload[key] = "*"
        seen.append(turns.plain(payload, run[3]))
    same(seen[0], seen[1], "what the hook reads")
    feedback = {"hooks": {"PostToolUse": [{"hooks": [{"type": "command", "command":
        """printf '{"decision":"block","reason":"check it","hookSpecificOutput":{"additionalContext":"twice"}}'"""}]}]}}
    runs = both(case, feedback, turns.WRITE)
    alike(runs, "feedback")
    for run in runs:
        results = [e["message"] for e in run[3].session() if e.get("message", {}).get("role") == "toolResult"]
        run[3].content = results[0]["content"]
    same(turns.plain(runs[0][3].content, runs[0][3]), turns.plain(runs[1][3].content, runs[1][3]), "content")


@whole
def test_a_hook_decides_instead_of_the_user(case):
    allow = {"permissionMode": "ask", "hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command":
        """printf '{"hookSpecificOutput":{"permissionDecision":"allow"}}'"""}]}]}}
    runs = both(case, allow, turns.WRITE)
    alike(runs, "allow")
    assert os.path.exists(f"{runs[0][3].own}/made.txt") or os.path.exists(f"{runs[0][3].place}/made.txt")


@whole
def test_secrets_are_redacted(case):
    def store(side):
        done = side.run("secret", "set", "TOKEN", "--stdin", input=b"zq-7781-hidden")
        assert done.code == 0, done

    runs = both(case, {}, turns.READ, files={"made.txt": "key: zq-7781-hidden\n"}, prepare=store)
    for run in runs:
        assert "[secret TOKEN]" in run[2][0][3] and "zq-7781" not in run[2][0][3], run[2]
    same(runs[0][2][0], runs[1][2][0], "the result")


@whole
def test_spending_limit(case):
    """A model billed per token is held to the limit before the next request."""
    seen = []
    for side in turns.sides(case, model={"cost": {"input": 3, "output": 15, "cacheRead": 0, "cacheWrite": 0}}):
        side.put({"made.txt": "hello\n"})
        done = side.run("-ns", "--spend-limit", "0.000001", "-p", turns.READ, input=b"", timeout=PATIENCE)
        replies = [e["message"] for e in side.session() if e.get("message", {}).get("role") == "assistant"]
        seen.append((done.code, done.out, done.err.decode(), [r["stopReason"] for r in replies], replies[-1].get("errorMessage")))
    for number, what in enumerate(("exit code", "stdout", "stderr", "replies", "message")):
        same(seen[0][number], seen[1][number], what)
    same(seen[0][0], 3, "exit code")


def open_dialog(case, side, prompt):
    from test_chat import SAME, open_chat
    from test_tui import keys, type_text
    pane = open_chat(case, side, *SAME)
    type_text(case, pane, prompt)
    keys(case, pane, "Enter")
    return pane, case.wait_screen(pane, "Allow once", PATIENCE)


def box(screen):
    """The question's rows, trimmed."""
    rows = [row.strip() for row in screen.splitlines()]
    top = next(i for i, row in enumerate(rows) if row.startswith("╭") and "?" in row)
    end = next(i for i in range(top, len(rows)) if rows[i].startswith("╰"))
    return rows[top:end + 1]


@whole
def test_the_terminal_asks(case):
    from test_tui import keys
    denied = []
    for side in turns.sides(case, settings={"permissionMode": "ask", "freeModeAtStartup": False}):
        pane, screen = open_dialog(case, side, turns.WRITE)
        for text in ("Create made.txt? (1 line)", "hello", "Ask me first is on: Typo asks before edits and commands.",
                     "→ Allow once", "Allow all file changes until you exit", "Deny", "Esc deny"):
            assert any(text in row for row in box(screen)), (side.name, text, screen)
        keys(case, pane, "Escape")
        case.wait_screen(pane, "You denied this, so it did not run.", PATIENCE)
        assert "● Write made.txt · denied" in case.screen(pane), case.screen(pane)
        case.wait_screen(pane, "ask me first", PATIENCE)
        results = turns.calls(side.session())
        assert not os.path.exists(f"{side.work}/made.txt"), side.name
        assert results[0][2] and results[0][3].startswith("The user denied this `write` call"), results
        denied.append(results[0][3])
        case.tmux("kill-session", "-t", pane)
    same(*denied, "what the model is told")


@whole
def test_allowed_in_the_terminal(case):
    from test_tui import keys
    for side in turns.sides(case, settings={"permissionMode": "ask", "freeModeAtStartup": False}):
        pane, screen = open_dialog(case, side, turns.WRITE)
        time.sleep(1.5)                 # an Enter right after the question opens is not taken
        keys(case, pane, "Down", "Enter")
        end = time.monotonic() + PATIENCE
        while not os.path.exists(f"{side.work}/made.txt"):
            assert time.monotonic() < end, case.screen(pane)
            time.sleep(0.2)
        case.tmux("kill-session", "-t", pane)


@whole
def test_a_hook_changes_the_call(case):
    changed = {"hooks": {"PreToolUse": [{"matcher": "write", "hooks": [{"type": "command", "command":
        """printf '{"hookSpecificOutput":{"updatedInput":{"path":"other.txt","content":"changed"}}}'"""}]}]}}
    runs = both(case, changed, turns.WRITE)
    for run in runs:
        side = run[3]
        run[3].made = sorted(f for f in os.listdir(side.work) if f.endswith(".txt"))
    same(runs[0][3].made, runs[1][3].made, "files")
    same(runs[0][3].made, ["other.txt"], "files")
    alike(runs, "changed")


@whole
def test_a_stop_hook_sends_the_model_on(case):
    """Once: it blocks only while stop_hook_active is false."""
    command = """grep -q '"stop_hook_active":false' || exit 0; echo 'say goodbye' >&2; exit 2"""
    seen = []
    for side in turns.sides(case, settings={"hooks": {"Stop": [{"hooks": [{"type": "command", "command": command}]}]}}):
        done = side.run("-ns", "-p", turns.HELLO, input=b"", timeout=PATIENCE)
        users = []
        for entry in side.session():
            message = entry.get("message", {})
            if message.get("role") == "user":
                content = message["content"]
                users.append(content if isinstance(content, str) else "".join(p.get("text", "") for p in content))
        seen.append((done.code, users))
    same(seen[0], seen[1], "exit code and messages")
    same(seen[0][1][1:], ["[Stop hook] say goodbye"], "the hook's message")


@whole
def test_own_tools_of_other_modules(case):
    """todo changes nothing, so no mode asks about it; a command is still refused."""
    system = ("-nc", "--thinking", "off", "--system-prompt", "You are a helpful assistant. Use tools when asked.")
    for mode in ("ask", "read-only"):
        runs = both(case, {"permissionMode": mode}, "Call the todo tool with action add and title docs. Then say done.",
                    arguments=("--tools", "todo", *system))
        alike(runs, mode)
        assert runs[0][2] and not runs[0][2][0][2], runs[0][2]
    runs = both(case, {"permissionMode": "ask"},
                'Call the background_shell tool with the action "start" and the command "echo made > made.txt".',
                arguments=("--tools", "bash,background_shell"))
    # both programs refuse the call that the model chose, in the same words
    for run in runs:
        assert run[2] and "blocked in non-interactive mode" in run[2][0][3], run[2]
    same(runs[0][2][0][0], runs[1][2][0][0], "the tool")
    same(runs[0][2][0][3], runs[1][2][0][3], "what the model is told")

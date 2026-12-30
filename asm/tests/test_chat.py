"""The terminal interface in tmux, talking to the real server of turns.py."""
import json
import os
import shlex
import time

import turns
from support import same
from test_tui import editor_rows, keys, type_text


def sides(case):
    return turns.sides(case, settings={"freeModeAtStartup": False})


def open_chat(case, side, *arguments, columns=90, rows=40):
    env = " ".join(f"{name}={shlex.quote(value)}" for name, value in side.env.items() if name != "TMUX_TMPDIR")
    words = shlex.join([side.program, "--tui-mode", "regular", *arguments])
    pane = case.terminal(f"cd {side.work}; env -i {env} TERM=xterm-256color {words}; echo EXIT=$?", columns, rows)
    case.wait_screen(pane, "small")
    return pane


def ask(case, pane, text, answer):
    type_text(case, pane, text)
    keys(case, pane, "Enter")
    return case.wait_screen(pane, answer)


def branch(side):
    """What the session file says after the system prompt, which names the tools of later waves,
    without the parts that differ between runs."""
    kept = [e for e in side.session() if e.get("message", {}).get("role") != "system"]
    for entry in kept:
        usage = entry.get("message", {}).get("usage", {})
        for name in ("input", "totalTokens"):
            usage.pop(name, None)
    return turns.plain(kept, side)


def close(case, pane):
    keys(case, pane, "C-c", "C-d")
    case.wait_screen(pane, "EXIT=0")


def test_chat_and_tools(case):
    """Prompts, reasoning and every kind of tool row; the session file equals the Rust one."""
    seen = []
    for side in sides(case):
        pane = open_chat(case, side, "-ns")
        ask(case, pane, "hello", "Hello! I am a small model.")
        ask(case, pane, "think", "I thought about it.")
        for number, (prompt, row) in enumerate((("write it", "Write made.txt"), ("edit it", "Edit made.txt"),
                                                ("read it", "Read made.txt"), ("run ls", "Bash ls")), 3):
            ask(case, pane, prompt, row)
            end = time.monotonic() + 10
            while sum(e.get("message", {}).get("stopReason") == "stop" for e in side.session()) < number:
                assert time.monotonic() < end, case.screen(pane)
                time.sleep(0.05)
        time.sleep(0.2)
        close(case, pane)
        same(open(f"{side.work}/made.txt").read(), "one\nthree\n", f"{side.name}: file")
        seen.append(branch(side))
    same(json.dumps(seen[0], sort_keys=True), json.dumps(seen[1], sort_keys=True), "session")


def test_stop_returns_the_queue(case):
    """Esc puts waiting messages before the draft, and the next request tells of the stop."""
    seen = []
    for side in sides(case):
        pane = open_chat(case, side, "-ns")
        ask(case, pane, "sleep", "sleep 47")
        time.sleep(0.5)
        type_text(case, pane, "hello")
        keys(case, pane, "Enter", pause=0.4)
        same(editor_rows(case.screen(pane)), [""], f"{side.name}: editor")
        type_text(case, pane, "draft")
        keys(case, pane, "Escape", pause=1)
        same(editor_rows(case.screen(pane)), [" hello", "", " draft"], f"{side.name}: editor after Esc")
        keys(case, pane, "BSpace", "BSpace", "BSpace", "BSpace", "BSpace", "BSpace", "BSpace", pause=0.3)
        keys(case, pane, "Enter")
        case.wait_screen(pane, "Hello! I am a small model.")
        time.sleep(0.3)
        close(case, pane)
        seen.append([(e["type"], e.get("content"), e.get("customType"), e.get("display"),
                      e.get("message", {}).get("content"), e.get("message", {}).get("stopReason")) for e in branch(side)])
    same(json.dumps(seen[0]), json.dumps(seen[1]), "session")


def test_shell_entries(case):
    """! and !! commands, one that fails and one that is stopped, in the session file."""
    seen = []
    for side in sides(case):
        pane = open_chat(case, side, "-ns")
        for command, wait in (("!echo one; exit 4", 0.6), ("!!printf 'a\\033[1mb\\n'", 0.6), ("!sleep 9", 0.6)):
            type_text(case, pane, command)
            keys(case, pane, "Enter", pause=wait)
        keys(case, pane, "Escape", pause=0.6)
        ask(case, pane, "hello", "Hello! I am a small model.")
        time.sleep(0.3)
        close(case, pane)
        seen.append([e["message"] for e in branch(side) if e.get("message", {}).get("role") == "bashExecution"])
    same(len(seen[0]), 3, "entries")
    same(json.dumps(seen[0], sort_keys=True), json.dumps(seen[1], sort_keys=True), "shell entries")


def test_alt_up_takes_the_queue(case):
    side = sides(case)[0]
    pane = open_chat(case, side)
    ask(case, pane, "sleep", "sleep 47")
    type_text(case, pane, "one")
    keys(case, pane, "Enter")
    type_text(case, pane, "two")
    keys(case, pane, "M-Enter")
    case.wait_screen(pane, "Follow-up: two")
    keys(case, pane, "M-Up", pause=0.4)
    shown = case.screen(pane)
    same(editor_rows(shown), [" one", "", " two"], "editor")
    assert "Steering" not in shown and "Follow-up" not in shown and "sleep 47" in shown, shown
    keys(case, pane, "C-c", "Escape", pause=0.5)
    keys(case, pane, "C-d")
    case.wait_screen(pane, "EXIT=0")


def test_continue_rename_and_new(case):
    """-c shows the earlier messages and goes on in the same file; /new starts another."""
    side = sides(case)[0]
    side.run("-p", "hello", input=b"")
    pane = open_chat(case, side, "-c")
    shown = case.wait_screen(pane, "Hello! I am a small model.")
    assert "❯ hello" in shown, shown
    type_text(case, pane, "/name my own name")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "Session name set: my own name.")
    ask(case, pane, "run ls", "Done.")
    type_text(case, pane, "!echo one; exit 4")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "exited with code 4")
    entries = side.session()
    same([e["name"] for e in entries if e["type"] == "session_info"], ["my own name"], "name")
    shell = [e["message"] for e in entries if e.get("message", {}).get("role") == "bashExecution"]
    same([(m["command"], m["output"], m["exitCode"]) for m in shell], [("echo one; exit 4", "one\n", 4)], "shell entry")
    type_text(case, pane, "/new")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "New session started")
    ask(case, pane, "count", "small")
    time.sleep(1)
    close(case, pane)
    same(len(side.sessions()), 2, "session files")
    for path in side.sessions():
        same(oct(os.stat(path).st_mode & 0o777), "0o600", path)


def test_prompt_and_file_from_the_command_line(case):
    seen = []
    for side in sides(case):
        with open(f"{side.work}/note.txt", "w") as file:
            file.write("some text\n")
        pane = open_chat(case, side, "-ns", "@note.txt", "hello")
        end = time.monotonic() + 15
        while not side.sessions() or not any(e.get("message", {}).get("role") == "assistant" for e in side.session()):
            assert time.monotonic() < end, case.screen(pane)
            time.sleep(0.1)
        time.sleep(0.3)
        close(case, pane)
        seen.append([e["message"].get("content") for e in branch(side)
                     if e.get("message", {}).get("role") == "user"])
    same(json.dumps(seen[0]), json.dumps(seen[1]), "user message")


def test_command_names(case):
    """The commands with a second name, and the two that end the program."""
    side = sides(case)[0]
    for leave in ("/quit", "/exit"):
        pane = open_chat(case, side)
        ask(case, pane, "/rename other", "Session name set: other.")
        ask(case, pane, "/name", "Session name: other")
        for name in ("/shortcuts", "/keys", "/hotkeys"):
            ask(case, pane, name, "Ctrl+- undo")
        ask(case, pane, "/clear", "New session started")
        ask(case, pane, "/model small", "Model: small")
        ask(case, pane, "/thinking", "Thinking level: off")
        type_text(case, pane, leave)
        keys(case, pane, "Enter")
        case.wait_screen(pane, "EXIT=0")

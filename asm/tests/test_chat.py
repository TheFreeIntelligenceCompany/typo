"""The terminal interface in tmux, talking to the real server of turns.py."""
import json
import os
import re
import shlex
import time

import turns
from support import same
from test_tui import editor_rows, keys, type_text
from turns import WAIT, whole


def sides(case):
    return turns.sides(case, settings={"freeModeAtStartup": False})


# Rust offers more tools in the terminal than this build has; with the same ones, and without
# the skills, both send the same requests.
SAME = ("-ns", "-t", "read,bash,edit,write")


def open_chat(case, side, *arguments, columns=90, rows=40):
    env = " ".join(f"{name}={shlex.quote(value)}" for name, value in side.env.items() if name != "TMUX_TMPDIR")
    words = shlex.join([side.program, "--tui-mode", "regular", *arguments])
    pane = case.terminal(f"cd {side.work}; env -i {env} TERM=xterm-256color {words}; echo EXIT=$?", columns, rows)
    case.wait_screen(pane, "small")
    return pane


def ask(case, pane, text, shown):
    """Type a line and wait for what it shows."""
    type_text(case, pane, text)
    keys(case, pane, "Enter")
    return case.wait_screen(pane, shown, WAIT)


def answers(side):
    """The final answers in the newest session."""
    path = max(side.sessions(), key=os.path.getmtime, default=None)
    if not path:
        return []
    with open(path) as file:
        entries = [json.loads(line) for line in file if line.endswith("\n")]
    return [e for e in entries if e.get("message", {}).get("stopReason") == "stop"]


def answered(case, pane, side, number):
    """Wait for the answer of that number in the session and for its first words on the screen."""
    end = time.monotonic() + WAIT
    while len(answers(side)) < number:
        assert time.monotonic() < end, case.screen(pane)
        time.sleep(0.05)
    # the longest piece without markup, wherever the lines are broken
    words = " ".join(max(re.split(r"[`*_#\n]", turns.answer(answers(side)[number - 1:number])), key=len).split())
    assert words, answers(side)
    end = time.monotonic() + 10
    while words not in " ".join(case.screen(pane).split()):
        assert time.monotonic() < end, f"{words!r} did not appear on:\n{case.screen(pane)}"
        time.sleep(0.05)
    return case.screen(pane)


def branch(side):
    """The session file without its system prompt and the parts that differ between runs."""
    return turns.plain([e for e in side.session() if e.get("message", {}).get("role") != "system"], side)


def close(case, pane):
    keys(case, pane, "C-c", "C-d")
    case.wait_screen(pane, "EXIT=0")


@whole
def test_chat_and_tools(case):
    """Prompts, reasoning and every kind of tool row; the session file equals the Rust one."""
    seen = []
    for side in sides(case):
        pane = open_chat(case, side, *SAME)
        for number, (prompt, row) in enumerate(((turns.HELLO, "❯ " + turns.HELLO), (turns.WRITE, "Write made.txt"),
                                                (turns.EDIT.replace("two", "hello"), "Edit made.txt"),
                                                (turns.READ, "Read made.txt"), (turns.LIST, "● Bash")), 1):
            ask(case, pane, prompt, row)
            answered(case, pane, side, number)
        time.sleep(0.2)
        close(case, pane)
        same(open(f"{side.work}/made.txt").read(), "three", f"{side.name}: file")
        seen.append(branch(side))
    same([call[0] for call in turns.calls(seen[0])][:1], ["write"], "the first tool")
    turns.alike(seen[0], seen[1], "session")


@whole
def test_reasoning_is_shown(case):
    """A thought stands before the answer on the screen and in the session."""
    seen = []
    for side in turns.sides(case, settings={"freeModeAtStartup": False}, url=turns.server("auto"), model={"reasoning": True}):
        pane = open_chat(case, side, "-ns", "-nt", "--thinking", "high", "--system-prompt", "Be brief.")
        ask(case, pane, turns.SUM, "❯ " + turns.SUM)
        shown = answered(case, pane, side, 1)
        thought, text = side.session()[-1]["message"]["content"]
        same((thought["type"], text["type"]), ("thinking", "text"), "parts")
        if side.name == "asmb":
            assert " ".join(thought["thinking"].split()[:4]) in shown, shown
        close(case, pane)
        seen.append(branch(side))
    turns.alike(seen[0], seen[1], "session")


@whole
def test_stop_returns_the_queue(case):
    """Esc puts waiting messages before the draft, and the next request tells of the stop."""
    seen = []
    for side in sides(case):
        pane = open_chat(case, side, *SAME)
        ask(case, pane, turns.SLEEP, "● Bash")
        time.sleep(0.5)
        type_text(case, pane, turns.HELLO)
        keys(case, pane, "Enter", pause=0.4)
        same(editor_rows(case.screen(pane)), [""], f"{side.name}: editor")
        type_text(case, pane, "draft")
        keys(case, pane, "Escape", pause=1)
        same(editor_rows(case.screen(pane)), [" " + turns.HELLO, "", " draft"], f"{side.name}: editor after Esc")
        keys(case, pane, "BSpace", "BSpace", "BSpace", "BSpace", "BSpace", "BSpace", "BSpace", pause=0.3)
        keys(case, pane, "Enter")
        answered(case, pane, side, 1)
        close(case, pane)
        seen.append(branch(side))
    stops = [e.get("message", {}).get("stopReason") for e in seen[0] if e.get("message", {}).get("role") == "assistant"]
    same(stops, ["toolUse", "aborted", "stop"], "how the turns ended")
    turns.alike(seen[0], seen[1], "session")


@whole
def test_compact_waits_for_the_run(case):
    """/compact typed while a command runs is carried out once the reply is there, and a
    prompt typed right after a run is taken."""
    seen = []
    for side in sides(case):
        pane = open_chat(case, side, *SAME)
        ask(case, pane, 'Use the bash tool to run: sleep 3; echo slept', "● Bash")
        type_text(case, pane, "/compact")
        keys(case, pane, "Enter", pause=0.4)
        assert "Nothing to compact" not in case.screen(pane), case.screen(pane)
        answered(case, pane, side, 1)
        case.wait_screen(pane, "Nothing to compact (session too small)", WAIT)
        ask(case, pane, turns.HELLO, "❯ " + turns.HELLO)
        answered(case, pane, side, 2)
        close(case, pane)
        seen.append(branch(side))
    turns.alike(seen[0], seen[1], "session")


@whole
def test_shell_entries(case):
    """! and !! commands, one that fails and one that is stopped, in the session file."""
    seen = []
    for side in sides(case):
        pane = open_chat(case, side, *SAME)
        for command, wait in (("!echo one; exit 4", 0.6), ("!!printf 'a\\033[1mb\\n'", 0.6), ("!sleep 9", 0.6)):
            type_text(case, pane, command)
            keys(case, pane, "Enter", pause=wait)
        keys(case, pane, "Escape", pause=0.6)
        ask(case, pane, turns.HELLO, "❯ " + turns.HELLO)
        answered(case, pane, side, 1)
        close(case, pane)
        seen.append([e["message"] for e in branch(side) if e.get("message", {}).get("role") == "bashExecution"])
    same(len(seen[0]), 3, "entries")
    same(json.dumps(seen[0], sort_keys=True), json.dumps(seen[1], sort_keys=True), "shell entries")


@whole
def test_alt_up_takes_the_queue(case):
    side = sides(case)[0]
    pane = open_chat(case, side)
    ask(case, pane, turns.SLEEP, "● Bash")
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


@whole
def test_continue_rename_and_new(case):
    """-c shows the earlier messages and goes on in the same file; /new starts another."""
    side = sides(case)[0]
    side.run("-p", turns.HELLO, input=b"")
    pane = open_chat(case, side, "-c")
    shown = answered(case, pane, side, 1)
    assert "❯ " + turns.HELLO in shown, shown
    type_text(case, pane, "/name my own name")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "Session name set: my own name.")
    ask(case, pane, turns.LIST, "● Bash")
    answered(case, pane, side, 2)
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
    ask(case, pane, turns.GOODBYE, "❯ " + turns.GOODBYE)
    end = time.monotonic() + WAIT
    while len(side.sessions()) < 2:
        assert time.monotonic() < end, case.screen(pane)
        time.sleep(0.05)
    answered(case, pane, side, 1)
    close(case, pane)
    same(len(side.sessions()), 2, "session files")
    for path in side.sessions():
        same(oct(os.stat(path).st_mode & 0o777), "0o600", path)


@whole
def test_prompt_and_file_from_the_command_line(case):
    seen = []
    for side in sides(case):
        with open(f"{side.work}/note.txt", "w") as file:
            file.write("some text\n")
        pane = open_chat(case, side, *SAME, "@note.txt", turns.HELLO)
        answered(case, pane, side, 1)
        close(case, pane)
        seen.append([e["message"].get("content") for e in branch(side)
                     if e.get("message", {}).get("role") == "user"])
    same(json.dumps(seen[0]), json.dumps(seen[1]), "user message")


def test_command_names(case):
    """The commands with a second name, and the two that end the program."""
    side = turns.sides(case, url=turns.CLOSED["url"], settings={"freeModeAtStartup": False})[0]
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


@whole
def test_goal_goes_on(case):
    """A goal asks the model once more on its own, then ends; both sessions record the same."""
    seen = []
    for side in turns.sides(case, settings={"freeModeAtStartup": False}):
        pane = open_chat(case, side, "-ns", "-nt", "--system-prompt", "Be brief.")
        ask(case, pane, "/goal --max 1 Say hello.", "Goal mode started")
        case.wait_screen(pane, "Goal mode ended without a task list, so nothing was checked: Say hello.", WAIT)
        ask(case, pane, "/goal status", "No goal yet")
        close(case, pane)
        seen.append(branch(side))
    roles = [e["message"]["role"] for e in seen[0] if "message" in e]
    same(roles.count("assistant"), 2, "answers")
    turns.alike(seen[0], seen[1], "session")


@whole
def test_compact_in_the_terminal(case):
    """The notice after a compaction that a model summarized."""
    from test_context import seed
    for side in turns.sides(case, settings={"freeModeAtStartup": False, "retry": {"enabled": False},
                                            "compaction": {"keepRecentTokens": 600, "reserveTokens": 900}}):
        path = f"{side.home}/seeded.jsonl"
        seed(path, side.work, rounds=2)
        pane = open_chat(case, side, "-ns", "--session", path)
        ask(case, pane, "/compact", "Compacting")
        case.wait_screen(pane, "tokens to approximately", WAIT)
        shown = " ".join(case.screen(pane).split())
        assert re.search(r"Compacted [\d,.k]+ tokens to approximately [\d,.k]+", shown), shown
        close(case, pane)

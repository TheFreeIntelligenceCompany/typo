"""The terminal interface. Screens are compared with the Rust version in tmux; the renderer is
also given agent events in the shape `--mode json` writes them (build/tui events), and the
running program is fed hostile bytes through a pseudo terminal."""
import fcntl
import json
import os
import pty
import random
import re
import select
import shutil
import signal
import struct
import subprocess
import termios
import time

import turns
from support import ASM, RUST, TYPO, Skip, same

TUI = f"{ASM}/build/tui"
ANSI = re.compile(rb"\x1b\][^\x07]*\x07|\x1b\[[?>0-9;<]*[a-zA-Z]|\x1b[78=>]")
SETTINGS = {"theme": "obsidian", "freeModeAtStartup": False, "permissionMode": "ask", "tuiMode": "regular"}


def lines_of(screen):
    return [line.rstrip() for line in screen.rstrip("\n").split("\n")]


def editor_rows(screen):
    """The rows between the two rules of the editor."""
    lines = lines_of(screen)
    rules = [i for i, line in enumerate(lines) if line.startswith("─")]
    assert len(rules) >= 2, screen
    return lines[rules[-2] + 1:rules[-1]]


def open_tui(case, columns=80, rows=24, arguments="--tui-mode regular", env=""):
    pane = case.terminal(f"{env} {TYPO} {arguments}; echo EXIT=$?", columns, rows)
    case.wait_screen(pane, "Welcome to Typo!")
    return pane


def keys(case, pane, *names, pause=0.15):
    for name in names:
        case.tmux("send-keys", "-t", pane, name)
    time.sleep(pause)


def type_text(case, pane, text, pause=0.2):
    case.tmux("send-keys", "-t", pane, "-l", text)
    time.sleep(pause)


def test_widths(case):
    rows = [("abc", 3), ("漢字", 4), ("é", 1), ("é", 1), ("👨‍👩‍👧", 2), ("🇺🇸", 2), ("🇺", 2), ("👍🏽", 2),
            ("❤️", 2), ("\x1b[31mred\x1b[0m", 3), ("a\tb", 5), ("한글", 4), ("\x1b]8;;x\x07u\x1b]8;;\x07", 1)]
    result = case.run(TUI, "width", input="".join(text + "\n" for text, _ in rows))
    same([int(n) for n in result.out.split()], [n for _, n in rows], "widths")


def drawn(case, events, columns=70):
    path = case.write("events.jsonl", "".join(
        line if isinstance(line, str) else json.dumps(line) + "\n" for line in events))
    result = case.run(TUI, "events", str(columns), path)
    same(result.code, 0, repr(result))
    return result.out


def test_transcript_of_events(case):
    def delta(kind, text):
        return {"type": "message_update", "assistantMessageEvent": {"type": kind, "delta": text}}
    out = drawn(case, [
        {"type": "agent_start"},
        {"type": "message_start", "message": {"role": "user", "content": "fix \x1b]0;evil\x07it\x1b[2J"}},
        {"type": "message_start", "message": {"role": "assistant", "content": []}},
        delta("thinking_delta", "Hmm."),
        delta("text_delta", "I will read the file and then edit it, explaining each step at length "),
        delta("text_delta", "so that the line wraps."),
        {"type": "message_end", "message": {"role": "assistant", "content": [], "usage": {
            "input": 12345, "output": 678, "cacheRead": 0, "cacheWrite": 0, "cost": {"total": 0.0421}},
            "stopReason": "toolUse"}},
        {"type": "tool_execution_start", "toolCallId": "a", "toolName": "read", "args": {"path": "src/cart.py"}},
        {"type": "tool_execution_end", "toolCallId": "a", "toolName": "read", "isError": False,
         "result": {"content": [{"type": "text", "text": "hidden file text"}]}},
        {"type": "tool_execution_start", "toolCallId": "b", "toolName": "edit", "args": {"path": "src/cart.py"}},
        {"type": "tool_execution_end", "toolCallId": "b", "toolName": "edit", "isError": False,
         "result": {"content": [{"type": "text", "text": "ok"}], "details": {"diff": "-1 a\n+1 b"}}},
        {"type": "tool_execution_start", "toolCallId": "c", "toolName": "bash", "args": {"command": "pytest -q"}},
        {"type": "tool_execution_end", "toolCallId": "c", "toolName": "bash", "isError": True,
         "result": {"content": [{"type": "text", "text": "\n".join(f"row {i}" for i in range(30))}]}},
        {"type": "queue_update", "steering": ["also the docs"], "followUp": ["then commit"]},
        "not json\n",
        {"type": "message_end", "message": {"role": "assistant", "content": [], "stopReason": "error",
                                            "errorMessage": "Overloaded"}},
    ])
    assert b"evil" not in out and b"\x1b]0;" not in out, out
    shown = ANSI.sub(b"", out).decode()
    for text in ["❯ fix it", "Hmm.", "explaining each step at", "length so that the line wraps.",
                 "● Read src/cart.py", "● Edit src/cart.py", "    -1 a", "    +1 b", "● Bash pytest -q",
                 "row 29", "Overloaded", "Working", "Steering: also the docs", "Follow-up: then commit",
                 "↑12k ↓678 $0.042"]:
        assert text in shown, (text, shown)
    assert "hidden file text" not in shown, shown


def test_narrow_transcript_never_overflows(case):
    events = [{"type": "message_start", "message": {"role": "user", "content": "漢字 word " * 40}},
              {"type": "tool_execution_start", "toolCallId": "x", "toolName": "a-very-long-tool-name-indeed",
               "args": {"n": "v" * 300}},
              {"type": "agent_start"}]
    for columns in (1, 2, 5, 12, 33, 44, 45):
        out = drawn(case, events, columns)
        assert out, columns


def rust_and_asm(case, columns, send):
    """What each program shows after the same keys; `send` gets the pane."""
    if not os.path.exists(RUST):
        raise Skip(f"no Rust reference at {RUST}")
    os.makedirs(f"{case.home}/.typo/agent")
    with open(f"{case.home}/.typo/agent/settings.json", "w") as file:
        json.dump(SETTINGS, file)
    screens = []
    for program in (RUST, TYPO):
        pane = case.terminal(f"{program} --offline --tui-mode regular", columns, 40)
        case.wait_screen(pane, "ask me first", 20)
        time.sleep(0.5)
        send(pane)
        time.sleep(0.8)
        screens.append(case.screen(pane))
        case.tmux("kill-session", "-t", pane)
    return screens


def test_editor_wraps_like_rust(case):
    long = ("The quick brown fox jumps over the lazy dog and keeps running until the margin, "
            "supercalifragilisticexpialidociousantidisestablishmentarianism 漢字漢字漢字漢字漢字漢字漢字漢字漢字 "
            "👨‍👩‍👧 🇺🇸 café  double  spaces   end")
    spaces = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj      kkkk llll mmmm nnnn"
    mixed = "x 漢字かなカナ한글 mixed漢字text and-a-very-long-hyphenated-word-that-goes-on 1234567890"
    for columns, text in [(31, long), (50, long), (24, spaces), (26, spaces), (27, mixed), (40, mixed)]:
        rust, asm = rust_and_asm(case, columns, lambda pane: type_text(case, pane, text, 1.2))
        same(editor_rows(asm), editor_rows(rust), f"editor at {columns} columns: {text[:20]}")
        shutil.rmtree(f"{case.home}/.typo")


def test_command_list_like_rust(case):
    def block(screen):
        lines = lines_of(screen)
        first = next(i for i, line in enumerate(lines) if line.startswith(" → "))
        return lines[first:first + 4]
    rust, asm = rust_and_asm(case, 100, lambda pane: type_text(case, pane, "/th", 0.5))
    same(block(asm), block(rust), "completion rows")


def test_editing_keys(case):
    pane = open_tui(case)

    def expect(*rows):
        time.sleep(0.1)
        same(editor_rows(case.screen(pane)), list(rows), "editor")

    type_text(case, pane, "hello wörld 漢字 one two")
    keys(case, pane, "C-w", "C-w")
    expect(" hello wörld 漢字")
    keys(case, pane, "C-y")
    expect(" hello wörld 漢字 one two")
    keys(case, pane, "C-a", "M-f")
    type_text(case, pane, "!")
    expect(" hello! wörld 漢字 one two")
    keys(case, pane, "C--")
    expect(" hello wörld 漢字 one two")
    keys(case, pane, "C-k")
    expect(" hello")
    keys(case, pane, "C-u")
    expect("")
    type_text(case, pane, "first")
    keys(case, pane, "C-j")
    type_text(case, pane, "second\\")
    keys(case, pane, "Enter")
    type_text(case, pane, "third")
    expect(" first", " second", " third")
    keys(case, pane, "Up", "Up", "End")
    type_text(case, pane, ".")
    expect(" first.", " second", " third")
    keys(case, pane, "Down", "Home", "DC", "Right", "BSpace")
    expect(" first.", " cond", " third")
    keys(case, pane, "C-c")
    expect("")


def test_paste_collapses(case):
    pane = open_tui(case)
    case.tmux("set-buffer", "-b", "p", "\n".join(str(i) for i in range(100, 131)))
    case.tmux("paste-buffer", "-p", "-b", "p", "-t", pane)
    case.wait_screen(pane, "[paste #1 +31 lines]")
    keys(case, pane, "BSpace")
    same(editor_rows(case.screen(pane)), [""], "a marker is one unit")


def test_shell_commands_history_and_abort(case):
    pane = open_tui(case)
    type_text(case, pane, "!seq 1 20")
    keys(case, pane, "Enter")
    shown = case.wait_screen(pane, "(15 earlier lines")
    assert "\n     20" in shown, shown
    keys(case, pane, "Up")
    same(editor_rows(case.screen(pane)), [" !seq 1 20"], "history")
    keys(case, pane, "Down")
    same(editor_rows(case.screen(pane)), [""], "back to the draft")
    type_text(case, pane, "!sleep 30; touch done")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "sleep 30; touch done …")
    keys(case, pane, "Escape")
    case.wait_screen(pane, "(cancelled)")
    type_text(case, pane, "!printf 'a\\033[2Jb\\n'; false")
    keys(case, pane, "Enter")
    shown = case.wait_screen(pane, "(exit 1)")
    assert "\n     ab" in shown and "Welcome to Typo!" in case.screen(pane, "-S", "-"), shown
    # a command that leaves a writer behind holding the pipe must not hang the interface
    type_text(case, pane, "!timeout 0.5 yes & sleep 0.2")
    keys(case, pane, "Enter", pause=1.5)
    type_text(case, pane, "still here", 0.5)
    same(editor_rows(case.screen(pane)), [" still here"], "responsive")
    keys(case, pane, "C-c", "C-d")
    case.wait_screen(pane, "EXIT=0")


def test_long_shell_output_is_kept(case):
    """A !command keeps the end of a long output, says so, and names the file with all of it."""
    seen = []
    for side in turns.sides(case, **{**turns.CLOSED, "settings": {**SETTINGS, "retry": {"enabled": False}}}):
        program = side.program
        side.run("-ns", "-p", "hello", input=b"")       # a session is saved from its first message on
        pane = case.terminal(f"cd {side.work}; HOME={side.home} TMPDIR={side.home} {program} -c -ns --tui-mode regular; "
                             "echo EXIT=$?", 100, 30)
        case.wait_screen(pane, "────")
        time.sleep(1)

        def saved():
            return [e["message"] for e in side.session() if e.get("message", {}).get("role") == "bashExecution"]
        for number, (command, end) in enumerate((("seq 5000000", "Output truncated. Full output:"), ("seq 3000", "Output truncated."),
                                                 ("printf 'a\\rb\\tc\\n'; exit 4", "(exit 4)"))):
            type_text(case, pane, f"!{command}")
            keys(case, pane, "Enter")
            for _ in range(400):
                if len(saved()) > number:
                    break
                time.sleep(0.1)
            case.wait_screen(pane, end)
            time.sleep(0.3)
        entries = saved()
        same(len(entries), 3, f"entries of {program}")
        for entry in entries:
            entry.pop("timestamp")
            if "fullOutputPath" in entry:
                with open(entry["fullOutputPath"]) as file:
                    entry["fullOutputPath"] = file.read().count("\n")
        seen.append(entries)
        keys(case, pane, "C-c", "C-d")
    same(json.dumps(seen[0]), json.dumps(seen[1]), "the saved commands")
    same([e.get("fullOutputPath") for e in seen[0]], [5000000, 3000, None], "lines in the files")


def test_commands(case):
    pane = open_tui(case, 100, 40)
    type_text(case, pane, "/hotkeys")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "Ctrl+- undo")
    type_text(case, pane, "/theme")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "/theme is not available in the assembly build yet")
    type_text(case, pane, "/nosuchcommand")
    keys(case, pane, "Enter")
    case.wait_screen(pane, "Press Enter again to send it")
    type_text(case, pane, "")
    keys(case, pane, "C-c", "C-c")
    case.wait_screen(pane, "Press Ctrl+C again to exit")
    keys(case, pane, "C-c", "C-c")
    case.wait_screen(pane, "Bye from Typo!")
    case.wait_screen(pane, "EXIT=0")


def test_terminal_is_restored(case):
    for mode, how in [("regular", "keys"), ("fullscreen", "keys"), ("regular", signal.SIGTERM),
                      ("fullscreen", signal.SIGHUP), ("fullscreen", signal.SIGINT)]:
        name = f"{case.root}/{mode}-{int(how != 'keys') and int(how)}"
        pane = case.terminal(
            f"stty -g >{name}.0; {TYPO} --tui-mode {mode}; echo EXIT=$?; stty -g >{name}.1; echo END", 80, 24)
        case.wait_screen(pane, "Welcome to Typo!")
        if how == "keys":
            keys(case, pane, "C-d")
            case.wait_screen(pane, "EXIT=0")
        else:
            shell = case.tmux("display-message", "-p", "-t", pane, "#{pane_pid}").strip()
            children = subprocess.run(["pgrep", "-P", shell], capture_output=True, text=True).stdout.split()
            os.kill(int(children[0]), how)
            case.wait_screen(pane, f"EXIT={128 + how}")
        case.wait_screen(pane, "END")
        with open(f"{name}.0") as before, open(f"{name}.1") as after:
            same(after.read(), before.read(), f"stty after {mode} {how}")
        state = case.tmux("display-message", "-p", "-t", pane, "#{alternate_on}#{cursor_flag}").strip()
        same(state, "01", "main screen and a visible cursor")


def test_fullscreen_scroll_and_resize(case):
    pane = open_tui(case, 80, 20, "")
    same(case.tmux("display-message", "-p", "-t", pane, "#{alternate_on}").strip(), "1", "full screen")
    type_text(case, pane, "!seq 1 100")
    keys(case, pane, "Enter", pause=0.5)
    keys(case, pane, "C-o", pause=0.3)
    assert "     100" in case.screen(pane)
    keys(case, pane, "PageUp", "PageUp", pause=0.3)
    shown = case.screen(pane)
    assert "     100" not in shown and "     75" in shown, shown
    keys(case, pane, "PageDown", "PageDown", "PageDown", pause=0.3)
    assert "     100" in case.screen(pane)
    case.tmux("resize-window", "-t", pane, "-x", "40", "-y", "12")
    time.sleep(0.5)
    lines = lines_of(case.screen(pane))
    assert "─" * 40 in lines and any("run freely" in line for line in lines), lines


class Pty:
    """The program on a pseudo terminal of its own."""

    def __init__(self, case, arguments, columns=80, rows=24):
        self.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))
        self.process = case.start(TYPO, *arguments, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        self.output = b""

    def read(self, seconds=0.05):
        end = time.monotonic() + seconds
        while True:
            ready, _, _ = select.select([self.master], [], [], max(0, end - time.monotonic()))
            if not ready:
                return
            try:
                data = os.read(self.master, 65536)
            except OSError:
                return
            if not data:
                return
            self.output = (self.output + data)[-200000:]

    def send(self, data):
        while data:
            ready = select.select([self.master], [self.master], [], 5)
            if ready[0]:
                self.read(0)
            assert ready[1] or ready[0], "the program stopped reading"
            if ready[1]:
                data = data[os.write(self.master, data[:512]):]


def test_hostile_input(case):
    atoms = [b"a", b" ", b"/", b"\x1b", b"[", b"O", b";", b":", b"5", b"200", b"201", b"~", b"u", b"<", b"M",
             b"\x1b[200~", b"\x1b[201~", b"\x1b[", b"\x1b]", b"\x07", b"\x7f", b"\x08", b"\t", b"\r", b"\n",
             "漢".encode(), "é".encode(), "👨‍👩".encode(), b"\xff", b"\xc3", b"[paste #1 +31 lines]",
             b"\x1b[A", b"\x1b[B", b"\x1b[C", b"\x1b[D", b"\x1b[3~", b"\x1bb", b"\x1bf", b"\x1bd", b"\x1by"]
    atoms += [bytes([c]) for c in range(1, 32) if c not in (3, 4, 7, 26)]
    for seed, size in enumerate([(80, 24), (2, 2), (20, 6), (300, 4)]):
        rng = random.Random(seed)
        program = Pty(case, ["--tui-mode", "regular" if seed % 2 else "fullscreen"], *size)
        program.read(0.3)
        for _ in range(250):
            chunk = b"".join(rng.choice(atoms) for _ in range(rng.randint(1, 30)))
            # "!" would run a shell command, Ctrl+C / Ctrl+D quit, Ctrl+Z stops
            chunk = re.sub(rb"(?:\x1b\[(?:99|100|122)[;:0-9]*u)|!", b"", chunk)
            program.send(chunk)
            if rng.random() < 0.05:
                program.send(b"\x1b[200~" + b"x\n" * rng.randint(1, 500) + b"\x1b[201~")
        program.read(1)
        assert program.process.poll() is None, (size, program.process.returncode, program.output[-400:])
        program.process.send_signal(signal.SIGTERM)
        program.read(1)
        same(program.process.wait(10), 128 + signal.SIGTERM, "exit status")
        os.close(program.master)


def test_without_a_terminal(case):
    """Without a terminal there is no interface: what is piped in is the prompt."""
    ours, theirs = case.run(TYPO), case.rust()
    same((ours.code, ours.out, ours.err), (theirs.code, theirs.out, theirs.err), "no terminal")

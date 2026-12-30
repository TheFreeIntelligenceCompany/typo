"""What happens when the session cannot be written, or when another Typo works in it, and what
a signal or a resumed session leaves in the file. The Rust version gives the expected result."""
import json
import os
import signal
import time

import turns
from support import same

BUSY = b"Another Typo is still working in this session."
CONFLICT = {"type": "custom", "id": "abc", "parentId": None, "customType": "x"}


def saved(side):
    """The entries of the newest session, without random ids and times."""
    path = max(side.sessions(), key=os.path.getmtime)
    with open(path) as file:
        return turns.plain([json.loads(line) for line in file], side)


def seed(side, name, *entries):
    path = f"{side.work}/{name}.jsonl"
    head = {"type": "session", "version": 3, "id": "01a2c000-0000-7000-8000-000000000001", "timestamp": "2026-01-02T03:04:05.000Z", "cwd": side.work}
    asked = {"type": "message", "id": "u1", "parentId": None, "timestamp": "2026-01-02T03:04:05.000Z",
             "message": {"role": "user", "content": "hi", "timestamp": 1}}
    with open(path, "w") as file:
        file.writelines(json.dumps(entry) + "\n" for entry in (head, asked, *entries))
    return path


def events(out, side):
    return turns.plain([json.loads(line) for line in out.splitlines()], side)


def test_print_stops_when_nothing_can_be_saved(case):
    pair = turns.sides(case, **turns.CLOSED)
    for side in pair:
        open(f"{side.home}/file", "w").close()
    for flags in (["--session-dir", "/proc/x"], ["--session-dir", "{home}/file/x"], ["--session-id", "a" * 300]):
        for mode in ([], ["--mode", "json"]):
            ours, theirs = (side.run("-ns", *[f.format(home=side.home) for f in flags], *mode, "-p", "x", "y") for side in pair)
            assert (ours.code, theirs.code) == (1, 1), (flags, mode, ours, theirs)
            same(turns.plain(ours.err.decode(), pair[0]), turns.plain(theirs.err.decode(), pair[1]), flags)
            same(events(ours.out, pair[0]) if mode else ours.out, events(theirs.out, pair[1]) if mode else theirs.out, flags)


def test_rpc_says_what_was_not_saved(case):
    """A foreign line in the file: nothing may follow it."""
    seen = []
    pair = turns.sides(case, **turns.CLOSED)
    for side in pair:
        rpc = turns.Rpc(side, "-ns")
        rpc.ask("prompt", message="hi")
        rpc.settled()
        with open(side.sessions()[-1], "a") as file:
            file.write(json.dumps(CONFLICT) + "\n")
        rpc.lines.clear()
        assert rpc.ask("bash", command="echo hi")["error"] == "Session changed in another process"
        assert rpc.ask("set_model", provider="local", modelId="small")["error"] == "Session changed in another process"
        rpc.ask("prompt", message="again")
        rpc.settled()
        assert rpc.end() == 0
        assert rpc.process.stderr.read() == b"Session changed in another process\n"
        seen.append(turns.plain(rpc.lines, side))
        with open(side.sessions()[-1]) as file:
            assert json.loads(file.read().splitlines()[-1]) == CONFLICT
    same(*seen)


def test_rpc_needs_the_folder_it_was_told(case):
    for done in [side.run("--mode", "rpc", "-ns", "--session-dir", "/proc/x", input=b"") for side in turns.sides(case, **turns.CLOSED)]:
        assert (done.code, done.out, done.err) == (1, b"", b"No such file or directory (os error 2)\n"), done


def test_terminal_says_what_was_not_saved(case):
    side = turns.sides(case, **turns.CLOSED)[0]
    path = seed(side, "s")
    pane = case.terminal(f"cd {side.work} && HOME={side.home} {side.program} -ns --session {path}")
    case.wait_screen(pane, "hi")
    with open(path, "a") as file:
        file.write(json.dumps(CONFLICT) + "\n")
    case.tmux("send-keys", "-t", pane, "question", "Enter")
    case.wait_screen(pane, "Session changed in another process")
    case.tmux("send-keys", "-t", pane, "!echo ran", "Enter")
    case.wait_screen(pane, "ran\n")
    deadline = time.monotonic() + 5
    while case.screen(pane).count("Session changed in another process") < 2:
        assert time.monotonic() < deadline, case.screen(pane)
        time.sleep(0.05)


def test_one_typo_works_in_a_session(case):
    """Each program keeps the other, and a second copy of itself, out of a session it works in."""
    pair = turns.sides(case, **turns.CLOSED)
    for holder, other in ((pair[0], pair[0]), (pair[0], pair[1]), (pair[1], pair[0])):
        path = seed(holder, "s")
        before = open(path).read().splitlines()[:2]
        # the lock is in the agent folder: both must use the same one
        both = turns.Side.__new__(turns.Side)
        both.__dict__.update(holder.__dict__, program=other.program)
        first = turns.Rpc(holder, "-ns", "--session", path)
        first.send(type="bash", command="echo first; sleep 60", id="bash")
        first.until(lambda event: event["type"] == "bash_execution_update")
        for flags in ([], ["--mode", "json"]):
            done = both.run("-ns", "--session", path, *flags, "-p", "go")
            assert done.code == 1 and done.err.startswith(BUSY) and b"agent_start" not in done.out, done
        second = turns.Rpc(both, "-ns", "--session", path)
        for command in ({"message": "go"}, {"command": "echo > ran"}, {"provider": "local", "modelId": "small"}):
            kind = {"message": "prompt", "command": "bash"}.get(next(iter(command)), "set_model")
            assert second.ask(kind, **command)["error"].startswith(BUSY.decode()), second.lines
        assert not os.path.exists(f"{holder.work}/ran")
        first.ask("abort_bash")
        first.until(lambda event: event.get("command") == "bash")
        # now it is free, and the second one notices that it is behind
        assert first.end() == 0
        assert second.ask("bash", command="echo > ran")["success"] is False
        second.end()
        lines = open(path).read().splitlines()
        assert lines[:2] == before and json.loads(lines[-1])["message"]["output"] == "first\n", lines[-1]
        os.remove(f"{holder.work}/ran")


def test_terminal_shows_that_another_typo_works(case):
    side = turns.sides(case, **turns.CLOSED)[0]
    path = seed(side, "s")
    first = turns.Rpc(side, "-ns", "--session", path)
    first.send(type="bash", command="echo first; sleep 60", id="bash")
    first.until(lambda event: event["type"] == "bash_execution_update")
    pane = case.terminal(f"cd {side.work} && HOME={side.home} {side.program} -ns --session {path}")
    case.wait_screen(pane, "Another Typo is still working in this session.")
    case.tmux("send-keys", "-t", pane, "!echo > ran", "Enter")
    time.sleep(0.5)
    assert not os.path.exists(f"{side.work}/ran") and case.screen(pane).count("Another Typo is still working") == 2, case.screen(pane)
    first.end()


def test_session_change_waits_for_shell_commands(case):
    """The output of a command that new_session stops belongs to the session it ran in."""
    seen = []
    for side in turns.sides(case, **turns.CLOSED):
        rpc = turns.Rpc(side, "-ns")
        rpc.ask("prompt", message="hi")
        rpc.settled()
        rpc.send(type="bash", command="echo first; sleep 60", id="bash")
        rpc.until(lambda event: event["type"] == "bash_execution_update")
        rpc.lines.clear()
        assert rpc.ask("new_session")["success"]
        same([line["command"] for line in rpc.lines], ["bash", "new_session"])
        rpc.end()
        seen.append(saved(side))
    same(*seen)
    assert seen[0][-1]["message"]["cancelled"] is True


def test_signal_records_a_shell_command(case):
    pair = turns.sides(case, **turns.CLOSED)
    for number in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP, signal.SIGQUIT):
        seen = []
        for side in pair:
            rpc = turns.Rpc(side, "-ns")
            rpc.ask("prompt", message="hi")
            rpc.settled()
            rpc.send(type="bash", command="echo first; sleep 60", id="bash")
            rpc.until(lambda event: event["type"] == "bash_execution_update")
            rpc.process.send_signal(number)
            left = [json.loads(line)["type"] for line in rpc.process.stdout]
            seen.append((rpc.process.wait(10), left, saved(side)))
        same(*seen, number)
        assert seen[0][0] == 128 + number and seen[0][2][-1]["message"]["cancelled"] is True, seen[0]


@turns.whole
def test_signal_records_the_stopped_turn(case):
    for side in turns.sides(case):
        rpc = turns.Rpc(side, "-ns")
        rpc.ask("prompt", message=turns.COUNT)
        rpc.until(lambda event: event["type"] == "turn_start")
        rpc.process.send_signal(signal.SIGTERM)
        rpc.process.stdout.read()
        last = saved(side)[-1]["message"]
        assert rpc.process.wait(10) == 143 and (last["role"], last["stopReason"]) == ("assistant", "aborted"), (side.name, last)


def test_resume_adds_only_what_is_missing(case):
    answer = {"type": "message", "id": "a1", "parentId": "u1", "timestamp": "2026-01-02T03:04:06.000Z", "message": {
        "role": "assistant", "content": [{"type": "text", "text": "yes"}], "api": "openai-completions", "provider": "local", "model": "MODEL",
        "usage": {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2,
                  "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}}, "stopReason": "stop", "timestamp": 2}}
    level = {"type": "thinking_level_change", "id": "t1", "parentId": "a1", "timestamp": "2026-01-02T03:04:07.000Z", "thinkingLevel": "off"}
    model = {"type": "model_change", "id": "m1", "parentId": "t1", "timestamp": "2026-01-02T03:04:08.000Z", "provider": "gone", "modelId": "old"}
    pair = turns.sides(case, **turns.CLOSED)
    for name, entries, flags in (
            ("plain", [answer], []), ("level", [answer, level], []), ("same_level", [answer, level], ["--thinking", "off"]),
            ("model", [answer, level, model], []), ("other_branch", [answer, level, {**model, "parentId": "a1"}], []),
            ("flag", [answer, level], ["--model", "local/small"])):
        for unavailable in (False, True):
            seen = []
            for side in pair:
                lines = json.loads(json.dumps(entries).replace("MODEL", "gone" if unavailable else "small"))
                path = seed(side, name, *lines)
                done = side.run("--mode", "rpc", "-ns", "--session", path, *flags, input=b'{"type":"get_state","id":1}\n')
                with open(path) as file:
                    seen.append((done.code, done.err, turns.plain([json.loads(line) for line in file], side)))
            same(*seen, (name, unavailable))
            assert seen[0][1] == b"", seen


def test_terminal_names_the_model_it_could_not_restore(case):
    side = turns.sides(case, **turns.CLOSED)[0]
    path = seed(side, "s", {"type": "model_change", "id": "m1", "parentId": "u1", "timestamp": "2026-01-02T03:04:08.000Z", "provider": "gone", "modelId": "old"})
    pane = case.terminal(f"cd {side.work} && HOME={side.home} {side.program} -ns --session {path}")
    case.wait_screen(pane, "Could not restore model gone/old. Using local/small")
    assert case.screen(pane).count("Could not restore") == 1, case.screen(pane)

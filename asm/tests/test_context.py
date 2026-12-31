"""Context management (src/context*.asm): compaction, context budget, retry, todo, goal and
loop. Both programs are run on the same input. Tests marked @turns.whole need the model."""
import json
import os
import re
import shutil
import time

import turns
from support import RUST, TYPO, Skip

QUIET = {"retry": {"enabled": False}}


def usage(output=10):
    return {"input": 100, "output": output, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 100 + output,
            "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}}


def seed(path, cwd, rounds=5):
    """A session file with several turns that used a tool, to compact."""
    stamp = "2026-01-01T10:00:00.000Z"
    lines = [{"type": "session", "version": 3, "id": "01a2c87e-0a52-75b0-b41f-3870fe8c4b9a", "timestamp": stamp, "cwd": cwd}]
    parent = None

    def add(message):
        nonlocal parent
        identity = "e%07d" % len(lines)
        lines.append({"type": "message", "id": identity, "parentId": parent, "timestamp": stamp, "message": message})
        parent = identity

    def said(content, reason):
        add({"role": "assistant", "content": content, "api": "openai-completions", "provider": "local", "model": "small",
             "usage": usage(), "stopReason": reason, "timestamp": 1000 + len(lines)})

    for turn in range(rounds):
        add({"role": "user", "content": f"question {turn} " + "lorem ipsum dolor sit amet " * 60, "timestamp": 1000 + turn})
        said([{"type": "text", "text": f"I will look at file{turn}.txt " + "answer words here " * 40},
              {"type": "toolCall", "id": f"c{turn}", "name": "read", "arguments": {"path": f"file{turn}.txt"}}], "toolUse")
        add({"role": "toolResult", "toolCallId": f"c{turn}", "toolName": "read",
             "content": [{"type": "text", "text": "data\n" * 300}], "isError": False, "timestamp": 1002 + turn})
        said([{"type": "text", "text": "done " + "and more words " * 30}], "stop")
    with open(path, "w") as file:
        file.write("".join(json.dumps(line, separators=(",", ":")) + "\n" for line in lines))


def closed(case, settings):
    return turns.sides(case, url=turns.CLOSED["url"], settings=settings)


def told(events):
    """The events that the context module decides, without times and ids."""
    out = []
    for event in events:
        kind = event.get("type", "")
        if kind.startswith(("compaction_", "summarization_", "auto_retry_", "context_budget")) or kind == "response":
            # curl says how long it took to be refused
            out.append({key: re.sub(r"after \d+ ms", "after N ms", value) if isinstance(value, str) else value
                        for key, value in event.items() if key != "data"})
        elif kind == "agent_end":
            out.append((kind, event["willRetry"], len(event["messages"])))
        elif kind in ("agent_start", "turn_start", "turn_end", "agent_settled", "entry_appended"):
            out.append(kind)
    return out


def both(case, settings, commands, seeded=False):
    """Send the commands to both programs over RPC and return what each one told."""
    results = []
    for side in closed(case, settings):
        arguments = []
        if seeded:
            seed(f"{side.home}/seeded.jsonl", side.work)
            arguments = ["--session", f"{side.home}/seeded.jsonl"]
        rpc = turns.Rpc(side, "-ns", *arguments)
        for command in commands:
            answer = rpc.ask(command["type"], **{k: v for k, v in command.items() if k != "type"})
            if command["type"] == "prompt" and answer["success"]:
                rpc.settled()
        rpc.end()
        results.append(told(rpc.lines))
    return results


def test_compaction_too_small(case):
    ours, theirs = both(case, QUIET, [{"type": "compact"}])
    assert ours == theirs, (ours, theirs)
    assert ours[-1]["error"] == "Nothing to compact (session too small)", ours


def test_compaction_summary_fails(case):
    settings = {"retry": {"baseDelayMs": 20, "maxRetries": 1}, "compaction": {"keepRecentTokens": 600}}
    ours, theirs = both(case, settings, [{"type": "compact"}], seeded=True)
    assert ours == theirs, (ours, theirs)
    assert any(isinstance(e, dict) and e["type"] == "summarization_retry_scheduled" for e in ours), ours


def test_retry(case):
    ours, theirs = both(case, {"retry": {"baseDelayMs": 20, "maxRetries": 2}}, [{"type": "prompt", "message": "hi"}])
    assert ours == theirs, (ours, theirs)
    assert sum(isinstance(e, dict) and e["type"] == "auto_retry_start" for e in ours) == 2, ours


def test_budget_settings(case):
    for extra in (
        {"contextBudget": {"telemetry": True}},
        {"contextBudget": {"telemetry": True, "reserveTokens": -1}},
        {"compaction": {"reserveTokens": "a"}},
        {"contextBudget": {"telemetry": True, "outputHeadroomTokens": 0}},
        {"contextBudget": {"telemetry": True, "toolPreviewFraction": 2}},
        {"contextBudget": {"telemetry": True, "modelOverrides": {"local/small": {"safetyMarginFraction": 0.2}}}},
        {"contextBudget": {"telemetry": True, "taskRetention": "x"}},
        {"contextBudget": {"telemetry": 1}},
    ):
        ours, theirs = both(case, {**QUIET, **extra}, [{"type": "prompt", "message": "hi"}])
        assert ours == theirs, (extra, ours, theirs)


def screen(case, side, inputs):
    """Type each line into the terminal interface and return the notices that appeared."""
    name = side.name
    command = " ".join(f"{key}={value!r}" for key, value in side.env.items())
    case.tmux("new-session", "-d", "-s", name, "-x", "110", "-y", "200", "-c", side.work,
              f"env -i {command} {side.program} --model local/small; sleep 60")

    def shown():
        return case.tmux("capture-pane", "-p", "-t", name, "-S", "-500")

    def wait(check):
        for _ in range(200):
            if check(shown()):
                return
            time.sleep(0.1)
        raise AssertionError(shown())

    wait(lambda text: "small" in text)
    for line, expected in inputs:
        case.tmux("send-keys", "-t", name, "-l", line)
        time.sleep(0.2)
        case.tmux("send-keys", "-t", name, "Enter")
        wait(lambda text: re.search(expected, text))
    text = shown()
    case.tmux("kill-session", "-t", name)
    return text


COMMANDS = [
    ("/todo", "No todos yet"),
    ("/todo add write docs", r"Added \[t1\] write docs"),
    ("/todo", r"Todos \(0/1 done\)"),
    ("/goal status", "No goal yet"),
    ("/loop", "Nothing is scheduled"),
    ("/loop 5m check it", r"Loop cron-1 scheduled \[5m\] \(next in 5m\): check it"),
    ("/loop 0 9 * * 1 weekly report", r"Loop cron-2 scheduled \[0 9 \* \* 1\][^\n]*: weekly report"),
    ("/loop pause cron-1", r"Paused check it\."),
    ("/loop 2s x", "Minimum loop interval is 5s"),
    ("/loop bad thing", "Could not parse loop schedule from `bad thing`"),
    ("/loop delete all", r"Deleted 2 loop job\(s\)"),
    ("/context", r"Context: 0\.0% of 60k used"),
    ("/goal --max 3 tidy up", "Goal still active"),
    ("/goal status", r"Continuations used: 0/3"),
    ("/goal clear", "Goal cleared"),
    ("/goal --max x y", r"Usage: /goal \[--max N\]"),
    ("/loop 5s ping", r"\[loop cron-3\] ping"),
]


def test_commands(case):
    for side in closed(case, QUIET):
        text = screen(case, side, COMMANDS)
        assert "Objective: tidy up" in text or "Goal: tidy up" in text, text


@turns.whole
def test_loop_says_one_time(case):
    """The time to the next run is counted from when the job was made, however slow the clock is."""
    strace = shutil.which("strace")
    if not strace:
        raise Skip("strace is not installed")
    slow = f"{strace} -o /dev/null -e trace=clock_gettime -e inject=clock_gettime:delay_exit=1500"
    pane = case.terminal(f"{slow} {TYPO} -ns --no-session --tui-mode regular; echo EXIT=$?", 100, 30)
    case.wait_screen(pane, "Welcome to Typo!", 30)
    for number in range(1, 6):
        case.tmux("send-keys", "-t", pane, "-l", "/loop 5m x")
        time.sleep(0.5)
        case.tmux("send-keys", "-t", pane, "Enter")
        shown = case.wait_screen(pane, f"Loop cron-{number} scheduled", 20)
        assert f"Loop cron-{number} scheduled [5m] (next in 5m): x" in shown, shown


def test_todo_tool(case):
    """The model is told to call todo; both programs keep the same list in the session."""
    results = []
    for side in turns.sides(case, settings=QUIET):
        done = side.run("-p", "--tools", "todo", "-ne", "-ns", "-nc", "--thinking", "off", "--system-prompt",
                        "You are a helpful assistant. Use tools when asked.",
                        "Call the todo tool with action add and title docs. Then say done.", timeout=600)
        assert done.code == 0, done
        entries = side.session()
        results.append((turns.calls(entries), [e["data"] for e in entries if e.get("customType") == "typo.todos"]))
    assert results[0] == results[1], results
    assert results[0][0], "the model called no tool"


@turns.whole
def test_compaction(case):
    """A summary written by the model: the same events and the same kind of entry."""
    results = []
    for side in turns.sides(case, settings={**QUIET, "compaction": {"keepRecentTokens": 600, "reserveTokens": 900}}):
        seed(f"{side.home}/seeded.jsonl", side.work, rounds=2)
        rpc = turns.Rpc(side, "-ns", "--session", f"{side.home}/seeded.jsonl")
        rpc.send(type="compact", id="compact")
        answer = rpc.until(lambda e: e.get("type") == "response", 600)
        rpc.end()
        assert answer["success"], answer
        with open(f"{side.home}/seeded.jsonl") as file:
            entry = json.loads(file.read().splitlines()[-1])
        results.append((entry, answer["data"]))
    (ours, our_data), (theirs, their_data) = results
    assert list(ours) == list(theirs), (list(ours), list(theirs))
    assert list(our_data) == list(their_data), (our_data, their_data)
    for key in ("firstKeptEntryId", "tokensBefore", "details", "fromHook"):
        assert ours[key] == theirs[key], (key, ours[key], theirs[key])


def test_overflow_and_threshold(case):
    """A full window, an overflow error, too much input and a reply cut at the window."""
    def change(mode, message):
        if mode == "full":
            message["usage"].update(input=59000, totalTokens=59010)
        elif mode == "overflow":
            message.update(stopReason="error", content=[],
                           errorMessage="400: request (70000 tokens) exceeds the available context size (60000 tokens)")
        elif mode == "silent":
            message["usage"].update(input=61000, totalTokens=61010)
        else:
            message.update(stopReason="length")
            message["usage"].update(input=59900, output=0)

    settings = {**QUIET, "compaction": {"keepRecentTokens": 600}}
    for mode in ("full", "overflow", "silent", "cut"):
        results = []
        for side in closed(case, settings):
            path = f"{side.home}/seeded.jsonl"
            seed(path, side.work)
            with open(path) as file:
                lines = [json.loads(line) for line in file]
            change(mode, lines[-1]["message"])
            with open(path, "w") as file:
                file.write("".join(json.dumps(line, separators=(",", ":")) + "\n" for line in lines))
            rpc = turns.Rpc(side, "-ns", "--session", path)
            rpc.ask("prompt", message="hi")
            rpc.settled()
            rpc.end()
            results.append(told(rpc.lines))
        assert results[0] == results[1], (mode, results)


def test_spending_limit_stops_compaction(case):
    """A full window is compacted before the next prompt, but not past the spending limit."""
    for limit, compacts in (("0.5", False), ("5", True)):
        results = []
        settings = {**QUIET, "compaction": {"keepRecentTokens": 600}, "sessionSpendLimit": float(limit)}
        for side in turns.sides(case, url=turns.CLOSED["url"], settings=settings,
                                model={"cost": {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0}}):
            path = f"{side.home}/seeded.jsonl"
            seed(path, side.work)
            with open(path) as file:
                lines = [json.loads(line) for line in file]
            lines[-1]["message"]["usage"].update(input=59000, totalTokens=59010)
            lines[-1]["message"]["usage"]["cost"].update(input=1, total=1)
            with open(path, "w") as file:
                file.write("".join(json.dumps(line, separators=(",", ":")) + "\n" for line in lines))
            rpc = turns.Rpc(side, "-ns", "--session", path)
            rpc.ask("prompt", message="hi")
            rpc.settled()
            rpc.end()
            results.append(told(rpc.lines))
        assert results[0] == results[1], (limit, results)
        assert compacts == any(isinstance(e, dict) and e["type"] == "compaction_start" for e in results[0]), results[0]


def test_switches(case):
    """set_auto_retry, abort_retry and set_auto_compaction do what they say."""
    retry = {"retry": {"baseDelayMs": 20, "maxRetries": 2}}
    ours, theirs = both(case, retry, [{"type": "set_auto_retry", "enabled": False}, {"type": "prompt", "message": "hi"}])
    assert ours == theirs, (ours, theirs)
    assert not any(isinstance(e, dict) and e["type"] == "auto_retry_start" for e in ours), ours

    results = []
    for side in closed(case, {"retry": {"baseDelayMs": 60000, "maxRetries": 2}}):
        rpc = turns.Rpc(side, "-ns")
        rpc.send(type="prompt", id="prompt", message="hi")
        rpc.until(lambda event: event.get("type") == "auto_retry_start")
        rpc.send(type="abort_retry", id="abort")
        rpc.settled()
        rpc.end()
        # the answer to the command and the end of the wait race with each other
        results.append(sorted(json.dumps(event) for event in told(rpc.lines) if isinstance(event, dict)))
    assert results[0] == results[1], results
    assert any("auto_retry_end" in event for event in results[0]), results[0]

    results = []
    for side in closed(case, {**QUIET, "compaction": {"keepRecentTokens": 600}}):
        path = f"{side.home}/seeded.jsonl"
        seed(path, side.work)
        with open(path) as file:
            lines = [json.loads(line) for line in file]
        lines[-1]["message"]["usage"].update(input=59000, totalTokens=59010)
        with open(path, "w") as file:
            file.write("".join(json.dumps(line, separators=(",", ":")) + "\n" for line in lines))
        rpc = turns.Rpc(side, "-ns", "--session", path)
        rpc.ask("set_auto_compaction", enabled=False)
        rpc.ask("prompt", message="hi")
        rpc.settled()
        rpc.end()
        results.append(told(rpc.lines))
    assert results[0] == results[1], results
    assert not any(isinstance(e, dict) and e["type"] == "compaction_start" for e in results[0]), results[0]

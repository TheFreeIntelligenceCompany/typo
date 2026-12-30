"""Whole turns with a model: both programs talk to a real llama.cpp server that runs the small
trained model of model_train.py (see turns.py for what must be set). Events, results and
session files are compared after removing times and random ids."""
import json
import os
import signal
import subprocess
import time

import turns
from support import same


def events(result):
    return [json.loads(line) for line in result.out.decode().split("\n") if line.startswith("{")]


def compare(case, prompts, api="openai-completions", options=(), files=None):
    """The same prompts to both in json mode; returns the assembly side and its events."""
    pair = turns.sides(case, api)
    seen = []
    for side in pair:
        for name, content in (files or {}).items():
            with open(f"{side.work}/{name}", "w") as file:
                file.write(content)
        done = side.run("--mode", "json", "-ns", *options, *prompts)
        seen.append((done, turns.joined(turns.plain(events(done), side)), turns.plain(side.session(), side)))
    (ours, our_events, our_file), (theirs, their_events, their_file) = seen
    same((ours.code, ours.err), (theirs.code, theirs.err), f"{prompts} code and stderr")
    same([e["type"] for e in our_events], [e["type"] for e in their_events], f"{prompts} event types")
    for number, (a, b) in enumerate(zip(our_events, their_events)):
        same(json.dumps(a), json.dumps(b), f"{prompts} event {number}")
    for number, (a, b) in enumerate(zip(our_file, their_file)):
        same(json.dumps(a), json.dumps(b), f"{prompts} session line {number}")
    same(len(our_file), len(their_file), f"{prompts} session lines")
    return pair[0], our_events


def all_kinds(case, api):
    root = case.root
    for number, (prompt, files) in enumerate([
            ("hello", {}), ("think", {}), ("table", {}), ("count", {}), ("run ls", {"a.txt": "x"}),
            ("say and run", {}), ("write it", {}), ("edit it", {"made.txt": "one\ntwo\n"}),
            ("read it", {"made.txt": "one\ntwo\n"}), ("read missing", {})]):
        case.root = f"{root}/{number}"
        os.mkdir(case.root)
        side, seen = compare(case, [prompt], api, files=files)
        last = seen[-2]["messages"][-1]
        same(last["stopReason"], "stop", prompt)
        if prompt == "edit it":
            with open(f"{side.work}/made.txt") as file:
                same(file.read(), "one\nthree\n", "the edited file")
    case.root = root


def test_openai_completions_turns(case):
    all_kinds(case, "openai-completions")


def test_openai_responses_turns(case):
    all_kinds(case, "openai-responses")


def test_anthropic_messages_turns(case):
    all_kinds(case, "anthropic-messages")


def test_print_mode_answers(case):
    pair = turns.sides(case)
    for arguments, text in ((["-p", "hello"], b""), (["hello"], b""), (["-p", "say and run"], b""), (["-p"], b"hello"),
                            (["-p", "hello", "count"], b""), (["--mode", "text", "table"], b"")):
        ours, theirs = (side.run(*arguments, input=text) for side in pair)
        same((ours.code, ours.out, ours.err), (theirs.code, theirs.out, theirs.err), str(arguments))
        assert ours.out, ours


def test_tools_run_in_parallel(case):
    side = turns.sides(case)[0]
    started = time.monotonic()
    done = side.run("--mode", "json", "twice")
    took = time.monotonic() - started
    results = [e["result"]["content"][0]["text"] for e in events(done) if e["type"] == "tool_execution_end"]
    same(sorted(results), ["first\n", "second\n"], "results")
    # each command sleeps one second
    assert took < 1.9, took
    said = [e["message"]["content"][0]["text"] for e in side.session()
            if e.get("message", {}).get("role") == "toolResult"]
    same(said, ["first\n", "second\n"], "results stay in the order of the calls")


def rpc_both(case, script):
    pair = turns.sides(case)
    seen = []
    for side in pair:
        rpc = side.rpc()
        answers = script(rpc, side)
        same(rpc.end(), 0, f"{side.name} exit code")
        seen.append(turns.plain(answers, side))
    for number, (ours, theirs) in enumerate(zip(*seen)):
        same(json.dumps(ours), json.dumps(theirs), f"answer {number}")
    same(len(seen[0]), len(seen[1]), "answers")


def messages(rpc):
    """The conversation without the system prompt (its skills section belongs to a later part)."""
    return [m for m in rpc.ask("get_messages")["data"]["messages"] if m["role"] != "system"]


def test_rpc_conversation(case):
    def script(rpc, side):
        out = [rpc.ask("prompt", message="hello")]
        rpc.settled()
        out += [messages(rpc), rpc.ask("get_last_assistant_text"), rpc.ask("get_state")]
        out.append(rpc.ask("prompt", message="run ls"))
        rpc.settled()
        stats = rpc.ask("get_session_stats")
        out += [messages(rpc), {k: v for k, v in stats["data"].items() if k not in ("sessionFile", "sessionId", "contextUsage")}]
        out.append(rpc.ask("set_session_name", name="My chat"))
        out.append(rpc.ask("get_fork_messages"))
        return out
    rpc_both(case, script)


def test_rpc_answers(case):
    """The exact answers, member order included, before, between and after two turns."""
    commands = [
        {"type": "get_state"}, {"type": "set_model", "provider": "local", "modelId": "small"},
        {"type": "set_model", "provider": "x", "modelId": "y"}, {"type": "cycle_model"},
        {"type": "set_thinking_level", "level": "high"}, {"type": "set_thinking_level", "level": "zz"},
        {"type": "cycle_thinking_level"}, {"type": "get_available_thinking_levels"}, "hello", {"type": "get_state"},
        {"type": "get_messages"}, {"type": "get_entries"}, {"type": "get_tree"}, {"type": "get_last_assistant_text"},
        {"type": "get_fork_messages"}, {"type": "set_steering_mode", "mode": "all"},
        {"type": "set_steering_mode", "mode": "q"}, {"type": "set_follow_up_mode", "mode": "all"},
        {"type": "set_auto_retry", "enabled": True}, {"type": "set_auto_compaction", "enabled": False},
        {"type": "abort_retry"}, {"type": "abort"}, {"type": "clear_queue"},
        {"type": "bash", "command": "echo hi; exit 3"}, {"type": "get_messages"}, "run ls",
        {"type": "set_session_name", "name": " a\nb "}, {"type": "set_session_name", "name": ""}, {"type": "get_state"},
        {"type": "fork", "entryId": "zz"}, {"type": "fork", "entryId": "zz", "position": "at"},
        {"type": "fork", "entryId": "LEAF", "position": "up"}, {"type": "fork", "entryId": "LEAF", "position": "at"},
        {"type": "get_messages"}, {"type": "clone"}, {"type": "get_state"}, {"type": "new_session"},
        {"type": "get_entries"}, {"type": "get_state"}, {"type": "clone"}, {"type": "get_last_assistant_text"},
        {"type": "switch_session"}, {"type": "prompt"}]
    seen = []
    for side in turns.sides(case):
        rpc, answers = turns.Rpc(side, "-ns"), []
        for number, command in enumerate(commands):
            if isinstance(command, str):
                rpc.ask("prompt", message=command)
                rpc.settled()
                continue
            if command.get("entryId") == "LEAF":
                leaf = [e for e in rpc.lines if e.get("command") == "get_entries"][-1]["data"]["leafId"]
                command = {**command, "entryId": leaf}
            rpc.send(id=number, **command)
            before = len(rpc.lines)
            rpc.until(lambda e: e.get("type") == "response" and e.get("id") == number)
            answers.append(turns.plain(rpc.lines[before:], side))
        same(rpc.end(), 0, "exit code")
        seen.append(answers)
    for ours, theirs in zip(*seen):
        same(json.dumps(ours), json.dumps(theirs), "answer")


def test_rpc_session_change_ends_the_run(case):
    def script(rpc, side):
        rpc.ask("prompt", message="sleep")
        rpc.until(lambda e: e.get("type") == "tool_execution_update")
        out = [rpc.ask("new_session"), messages(rpc)]
        same(children_of(rpc.process.pid), [], f"{side.name}: children")
        ended = [json.loads(line) for line in open(side.sessions()[0])]
        out.append([e["message"].get("stopReason", e["message"].get("isError")) for e in ended if e.get("type") == "message"])
        return out
    rpc_both(case, script)


def test_rpc_fork_clone_new_and_switch(case):
    def script(rpc, side):
        rpc.ask("prompt", message="hello")
        rpc.settled()
        rpc.ask("prompt", message="count")
        rpc.settled()
        first = rpc.ask("get_state")["data"]["sessionFile"]
        entries = rpc.ask("get_fork_messages")["data"]["messages"]
        out = [rpc.ask("fork", entryId=entries[1]["entryId"]), messages(rpc)]
        out += [rpc.ask("clone"), messages(rpc)]
        out += [rpc.ask("new_session"), messages(rpc)]
        out += [rpc.ask("switch_session", sessionPath=first), messages(rpc)]
        out.append(rpc.ask("prompt", message="hello"))
        rpc.settled()
        out.append(messages(rpc))
        return out
    rpc_both(case, script)


def test_rpc_queues_during_a_run(case):
    def script(rpc, side):
        rpc.ask("prompt", message="twice")
        rpc.until(lambda e: e.get("type") == "tool_execution_start")
        out = [rpc.ask("prompt", message="hello"), rpc.ask("steer", message="hello"), rpc.ask("follow_up", message="count")]
        rpc.settled()
        out.append(messages(rpc))
        return out
    rpc_both(case, script)


def children_of(pid):
    with open(f"/proc/{pid}/task/{pid}/children") as file:
        return file.read().split()


def test_rpc_abort_stops_the_command(case):
    def script(rpc, side):
        rpc.ask("prompt", message="sleep")
        rpc.until(lambda e: e.get("type") == "tool_execution_update")
        time.sleep(0.2)
        out = [rpc.ask("abort")]
        if not any(e.get("type") == "agent_settled" for e in rpc.lines):
            rpc.settled()
        same(children_of(rpc.process.pid), [], f"{side.name}: children after the abort")
        out.append(messages(rpc))
        return out
    rpc_both(case, script)


def test_interrupt_in_print_mode(case):
    codes = []
    for side in turns.sides(case):
        process = case.start(side.program, "--mode", "json", "sleep", env=side.env, cwd=side.work, stdin=subprocess.DEVNULL)
        for line in process.stdout:
            if b"tool_execution_update" in line:
                break
        time.sleep(0.2)
        started = time.monotonic()
        process.send_signal(signal.SIGINT)
        process.stdout.read()
        codes.append(process.wait(10))
        assert time.monotonic() - started < 5
    same(codes[0], codes[1], "exit code")


def test_each_program_continues_the_others_session(case):
    ours, theirs = turns.sides(case)
    for first, second in ((ours, theirs), (theirs, ours)):
        first.run("-p", "hello")
        path = first.sessions()[-1]
        done = second.run("-p", "--session", path, "run ls")
        same(done.code, 0, done)
        with open(path) as file:
            entries = [json.loads(line) for line in file]
        roles = [e["message"]["role"] for e in entries if e.get("type") == "message"]
        same([r for r in roles if r != "system"], ["user", "assistant", "user", "assistant", "toolResult", "assistant"], "roles")
        for path in ours.sessions() + theirs.sessions():
            os.unlink(path)


def test_continue_keeps_the_conversation(case):
    pair = turns.sides(case)
    for side in pair:
        same(side.run("-p", "-ns", "hello").code, 0, "first run")
        same(side.run("-p", "-ns", "-c", "run ls").code, 0, "second run")
    ours, theirs = (turns.plain(side.session(), side) for side in pair)
    for a, b in zip(ours, theirs):
        same(json.dumps(a), json.dumps(b), "session line")
    same(len(ours), len(theirs), "lines")


def test_key_is_not_in_the_process_list(case):
    """While a request runs, no argument list holds the key of the provider."""
    side = turns.sides(case)[0]
    with open(f"{side.agent}/models.json") as file:
        text = file.read().replace('"unused"', '"sk-visible-0123456789"')
    with open(f"{side.agent}/models.json", "w") as file:
        file.write(text)
    process = case.start(side.program, "-p", "count", env=side.env, cwd=side.work, stdin=subprocess.DEVNULL)
    seen = 0
    while process.poll() is None:
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open(f"/proc/{pid}/cmdline", "rb") as file:
                    line = file.read()
            except OSError:
                continue
            assert b"sk-visible" not in line, line
            seen += line.startswith(b"curl\0") or b"/curl\0" in line
    same(process.returncode, 0, "exit code")
    assert seen, "curl was not seen running"


def test_unenforceable_rules_stop_the_tools(case):
    """Until the policy module exists, limits it would enforce refuse every tool."""
    side = turns.sides(case)[0]
    rules = {"permission": ({"permissionMode": "ask"}, None), "hooks": (
        {"hooks": {"PreToolUse": [{"matcher": "bash", "hooks": [{"type": "command", "command": "exit 2"}]}]}}, None),
        "rules": ({}, f"{side.agent}/permissions.json"), "project": ({}, f"{side.work}/.pi/permissions.json")}
    for name, (settings, path) in rules.items():
        with open(f"{side.agent}/settings.json", "w") as file:
            json.dump(settings, file)
        if path:
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as file:
                file.write('{"deny":["bash"]}')
        done = side.run("--mode", "json", "write it", input=b"")
        ends = [json.loads(line) for line in done.out.splitlines() if b'"tool_execution_end"' in line]
        same([e["isError"] for e in ends], [True], name)
        assert not os.path.exists(f"{side.work}/made.txt"), name
        if path:
            os.remove(path)

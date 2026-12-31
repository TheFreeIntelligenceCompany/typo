"""Whole turns with a model: both programs talk to a real llama.cpp server that runs a published
model (turns.py says what must be set). Events, results and session files are compared
after removing times and random ids; where the model may choose its words, turns.alike says
what must still be the same."""
import json
import os
import signal
import subprocess
import time

import turns
from support import same
from turns import alike, whole


def events(result):
    return [json.loads(line) for line in result.out.decode().split("\n") if line.startswith("{")]


def compare(case, prompt, api="openai-completions", options=(), files=None, **sides):
    """One prompt to both in json mode; returns the assembly side."""
    pair = turns.sides(case, api, **sides)
    seen = []
    for side in pair:
        side.put(files or {})
        done = side.run("--mode", "json", "-ns", *options, prompt)
        ids = {}
        told, kept = turns.plain(turns.joined(events(done)), side, ids), turns.plain(side.session(), side, ids)
        turns.account(told, kept, f"{side.name} {prompt}")
        same(kept[-1]["message"]["stopReason"], "stop", prompt)
        seen.append(((done.code, done.err.decode()), told, kept))
    (ours, our_events, our_file), (theirs, their_events, their_file) = seen
    same(ours, theirs, f"{prompt}: code and stderr")
    alike([our_events, our_file], [their_events, their_file], f"{api} {prompt}: ")
    return pair[0]


THINK = {"options": ("--thinking", "high", "-nt", "--system-prompt", "Be brief."),
         "model": {"reasoning": True}}


def some_kinds(case, api):
    """What each API writes differently: text, reasoning, a call after a text, results and errors."""
    compare(case, turns.HELLO, api)
    side = compare(case, turns.SUM, api, url=turns.server("auto"), **THINK)
    parts = side.session()[-1]["message"]["content"]
    same([part["type"] for part in parts], ["thinking", "text"], "a thought and an answer")
    assert parts[0]["thinking"].strip() and "5" in parts[1]["text"], parts
    side = compare(case, turns.LOOK, api)
    first = next(e["message"] for e in side.session() if e.get("message", {}).get("role") == "assistant")
    same([part["type"] for part in first["content"]], ["text", "toolCall"], "a text and a call")
    assert first["content"][0]["text"].strip() == "I will look now.", first
    name, arguments, failed, text = turns.calls(side.session())[0]
    same((name, arguments["command"], failed, text), ("bash", "echo looked", False, "looked\n"), "the call")
    side = compare(case, turns.EDIT, api, files={"made.txt": "one\ntwo\n"})
    same(turns.calls(side.session())[0][0], "edit", "the tool")
    with open(f"{side.work}/made.txt") as file:
        same(file.read(), "one\nthree\n", "the edited file")
    side = compare(case, turns.READ_MISSING, api)
    name, arguments, failed, text = turns.calls(side.session())[0]
    same((name, failed, text[:7]), ("read", True, "ENOENT:"), "the call that fails")
    entries = compare(case, turns.UNICODE, api).session()
    name, arguments, failed, text = turns.calls(entries)[0]
    same((name, arguments["command"], failed, text), ("bash", 'echo "naïve 日本語 😀"', False, "naïve 日本語 😀\n"), "a call with other letters")
    assert "日本語 😀" in turns.answer(entries), turns.answer(entries)


@whole
def test_openai_completions_turns(case):
    some_kinds(case, "openai-completions")
    side = compare(case, turns.COUNT)
    assert " ".join(map(str, range(1, 41))) in turns.answer(side.session()), turns.answer(side.session())
    side = compare(case, turns.WRITE)
    same(turns.calls(side.session())[0][0], "write", "the tool")
    with open(f"{side.work}/made.txt") as file:
        same(file.read(), "hello", "the written file")
    side = compare(case, turns.READ, files={"made.txt": "one\ntwo\n"})
    same(turns.calls(side.session())[0][::3], ("read", "one\ntwo\n"), "the read file")


@whole
def test_openai_responses_turns(case):
    some_kinds(case, "openai-responses")


@whole
def test_anthropic_messages_turns(case):
    some_kinds(case, "anthropic-messages")


@whole
def test_print_mode_answers(case):
    """What -p prints is the answer that the session keeps, laid out as Rust does."""
    pair = turns.sides(case)
    for arguments, text in ((["-p", turns.HELLO], b""), ([turns.HELLO], b""), (["-p", turns.LOOK], b""), (["-p"], turns.HELLO.encode()),
                            (["-p", turns.HELLO, turns.GOODBYE], b""),
                            (["--mode", "text", "Write a Markdown list with two short items."], b"")):
        seen = []
        for side in pair:
            before = set(side.sessions())
            done = side.run("-ns", *arguments, input=text)
            with open((set(side.sessions()) - before).pop()) as file:
                answer = turns.answer([json.loads(line) for line in file])
            assert answer and answer in done.out.decode(), (answer, done)
            seen.append((done.code, done.out.decode().replace(answer, "ANSWER"), done.err))
        same(seen[0], seen[1], str(arguments))


@whole
def test_tools_run_in_parallel(case):
    side = turns.sides(case)[0]
    rpc = turns.Rpc(side)
    rpc.ask("prompt", message=turns.TWICE)
    ends = [rpc.until(lambda e: e["type"] == "tool_execution_start") and time.monotonic()]
    results = []
    for _ in range(2):
        results.append(rpc.until(lambda e: e["type"] == "tool_execution_end")["result"]["content"][0]["text"])
        ends.append(time.monotonic())
    rpc.settled()
    same(rpc.end(), 0, "exit code")
    took = ends[-1] - ends[0]       # without the time the model takes
    same(sorted(results), ["first\n", "second\n"], "results")
    # each command sleeps one second
    assert took < 1.9, took
    said = [text for _, _, _, text in turns.calls(side.session())]
    same(said[:2], ["first\n", "second\n"], "results stay in the order of the calls")


def rpc_both(case, script):
    pair = turns.sides(case)
    seen = []
    for side in pair:
        rpc = side.rpc()
        answers = script(rpc, side)
        same(rpc.end(), 0, f"{side.name} exit code")
        seen.append(turns.plain(answers, side))
    same(len(seen[0]), len(seen[1]), "answers")
    alike(seen[0], seen[1], "answers")


def messages(rpc):
    """The conversation without the system prompt (its skills section belongs to a later part)."""
    return [m for m in rpc.ask("get_messages")["data"]["messages"] if m["role"] != "system"]


@whole
def test_rpc_conversation(case):
    def script(rpc, side):
        out = [rpc.ask("prompt", message=turns.HELLO)]
        rpc.settled()
        out += [messages(rpc), rpc.ask("get_last_assistant_text"), rpc.ask("get_state")]
        out.append(rpc.ask("prompt", message=turns.LIST))
        rpc.settled()
        stats = rpc.ask("get_session_stats")
        out += [messages(rpc), {k: v for k, v in stats["data"].items() if k not in ("sessionFile", "sessionId", "contextUsage")}]
        out.append(rpc.ask("set_session_name", name="My chat"))
        out.append(rpc.ask("get_fork_messages"))
        return out
    rpc_both(case, script)


@whole
def test_rpc_answers(case):
    """The exact answers, member order included, before, between and after two turns."""
    rpc_answers(turns.sides(case))


def test_rpc_answers_without_a_server(case):
    """The same when both turns fail because nothing listens."""
    rpc_answers(turns.sides(case, **turns.CLOSED))


def rpc_answers(both):
    commands = [
        {"type": "get_state"}, {"type": "set_model", "provider": "local", "modelId": "small"},
        {"type": "set_model", "provider": "x", "modelId": "y"}, {"type": "cycle_model"},
        {"type": "set_thinking_level", "level": "high"}, {"type": "set_thinking_level", "level": "zz"},
        {"type": "cycle_thinking_level"}, {"type": "get_available_thinking_levels"}, turns.HELLO, {"type": "get_state"},
        {"type": "get_messages"}, {"type": "get_entries"}, {"type": "get_tree"}, {"type": "get_last_assistant_text"},
        {"type": "get_fork_messages"}, {"type": "set_steering_mode", "mode": "all"},
        {"type": "set_steering_mode", "mode": "q"}, {"type": "set_follow_up_mode", "mode": "all"},
        {"type": "set_auto_retry", "enabled": True}, {"type": "set_auto_compaction", "enabled": False},
        {"type": "abort_retry"}, {"type": "abort"}, {"type": "clear_queue"},
        {"type": "bash", "command": "echo hi; exit 3"}, {"type": "get_messages"}, turns.LIST,
        {"type": "set_session_name", "name": " a\nb "}, {"type": "set_session_name", "name": ""}, {"type": "get_state"},
        {"type": "fork", "entryId": "zz"}, {"type": "fork", "entryId": "zz", "position": "at"},
        {"type": "fork", "entryId": "LEAF", "position": "up"}, {"type": "fork", "entryId": "LEAF", "position": "at"},
        {"type": "get_messages"}, {"type": "clone"}, {"type": "get_state"}, {"type": "new_session"},
        {"type": "get_entries"}, {"type": "get_state"}, {"type": "clone"}, {"type": "get_last_assistant_text"},
        {"type": "switch_session"}, {"type": "prompt"}]
    seen = []
    for side in both:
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
    alike(seen[0], seen[1], "answers")


@whole
def test_rpc_session_change_ends_the_run(case):
    def script(rpc, side):
        rpc.ask("prompt", message=turns.SLEEP)
        rpc.until(lambda e: e.get("type") == "tool_execution_update")
        out = [rpc.ask("new_session"), messages(rpc)]
        same(children_of(rpc.process.pid), [], f"{side.name}: children")
        ended = [json.loads(line) for line in open(side.sessions()[0])]
        out.append([e["message"].get("stopReason", e["message"].get("isError")) for e in ended if e.get("type") == "message"])
        return out
    rpc_both(case, script)


@whole
def test_rpc_fork_clone_new_and_switch(case):
    def script(rpc, side):
        rpc.ask("prompt", message=turns.HELLO)
        rpc.settled()
        rpc.ask("prompt", message=turns.GOODBYE)
        rpc.settled()
        first = rpc.ask("get_state")["data"]["sessionFile"]
        entries = rpc.ask("get_fork_messages")["data"]["messages"]
        out = [rpc.ask("fork", entryId=entries[1]["entryId"]), messages(rpc)]
        out += [rpc.ask("clone"), messages(rpc)]
        out += [rpc.ask("new_session"), messages(rpc)]
        out += [rpc.ask("switch_session", sessionPath=first), messages(rpc)]
        out.append(rpc.ask("prompt", message=turns.HELLO))
        rpc.settled()
        out.append(messages(rpc))
        return out
    rpc_both(case, script)


@whole
def test_rpc_queues_during_a_run(case):
    def script(rpc, side):
        rpc.ask("prompt", message=turns.TWICE)
        rpc.until(lambda e: e.get("type") == "tool_execution_start")
        out = [rpc.ask("prompt", message=turns.HELLO), rpc.ask("steer", message=turns.HELLO), rpc.ask("follow_up", message=turns.GOODBYE)]
        rpc.settled()
        out.append(messages(rpc))
        return out
    rpc_both(case, script)


def children_of(pid):
    with open(f"/proc/{pid}/task/{pid}/children") as file:
        return file.read().split()


@whole
def test_rpc_abort_stops_the_command(case):
    def script(rpc, side):
        rpc.ask("prompt", message=turns.SLEEP)
        rpc.until(lambda e: e.get("type") == "tool_execution_update")
        time.sleep(0.2)
        out = [rpc.ask("abort")]
        if not any(e.get("type") == "agent_settled" for e in rpc.lines):
            rpc.settled()
        same(children_of(rpc.process.pid), [], f"{side.name}: children after the abort")
        out.append(messages(rpc))
        return out
    rpc_both(case, script)


@whole
def test_interrupt_in_print_mode(case):
    codes = []
    for side in turns.sides(case):
        process = case.start(side.program, "--mode", "json", turns.SLEEP, env=side.env, cwd=side.work, stdin=subprocess.DEVNULL)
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


@whole
def test_each_program_continues_the_others_session(case):
    ours, theirs = turns.sides(case)
    for first, second in ((ours, theirs), (theirs, ours)):
        first.run("-p", turns.HELLO)
        path = first.sessions()[-1]
        done = second.run("-p", "--session", path, turns.LIST)
        same(done.code, 0, done)
        with open(path) as file:
            entries = [json.loads(line) for line in file]
        roles = [e["message"]["role"] for e in entries if e.get("type") == "message"]
        roles = [r for r in roles if r != "system"]
        same(roles[:5], ["user", "assistant", "user", "assistant", "toolResult"], "roles")
        same(roles[-1], "assistant", "the last message")
        same(turns.calls(entries)[0][0], "bash", "the tool")
        for path in ours.sessions() + theirs.sessions():
            os.unlink(path)


@whole
def test_continue_keeps_the_conversation(case):
    pair = turns.sides(case)
    for side in pair:
        same(side.run("-p", "-ns", turns.HELLO).code, 0, "first run")
        same(side.run("-p", "-ns", "-c", turns.LIST).code, 0, "second run")
    ours, theirs = (turns.plain(side.session(), side) for side in pair)
    same(turns.calls(ours)[0][0], "bash", "the tool")
    alike(ours, theirs, "session")


@whole
def test_key_is_not_in_the_process_list(case):
    """While a request runs, no argument list holds the key of the provider."""
    side = turns.sides(case)[0]
    process = case.start(side.program, "-p", turns.HELLO, env=side.env, cwd=side.work, stdin=subprocess.DEVNULL)
    seen = 0
    while process.poll() is None:
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open(f"/proc/{pid}/cmdline", "rb") as file:
                    line = file.read()
            except OSError:
                continue
            assert turns.KEY.encode() not in line, line
            seen += line.startswith(b"curl\0") or b"/curl\0" in line
        time.sleep(0.01)
    same(process.returncode, 0, "exit code")
    assert seen, "curl was not seen running"


@whole
def test_unenforceable_rules_stop_the_tools(case):
    """A mode, a hook or a deny rule that limits `write` keeps the file from being written, in
    both programs."""
    hook = {"hooks": {"PreToolUse": [{"matcher": "write", "hooks": [{"type": "command", "command": "exit 2"}]}]}}
    for side in turns.sides(case):
        rules = {"permission": ({"permissionMode": "ask"}, None), "hooks": (hook, None),
                 "rules": ({}, f"{side.agent}/permissions.json"), "project": ({}, f"{side.work}/.pi/permissions.json")}
        for name, (settings, path) in rules.items():
            with open(f"{side.agent}/settings.json", "w") as file:
                json.dump(settings, file)
            if path:
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "w") as file:
                    file.write('{"deny":["write"]}')
            trust = ["--approve"] if name == "project" else []      # a project's rules need trust
            process = case.start(side.program, "--mode", "json", *trust, turns.WRITE, env=side.env, cwd=side.work,
                                 stdin=subprocess.DEVNULL)
            ended = next(json.loads(line) for line in process.stdout if b'"tool_execution_end"' in line)
            process.kill()              # a small model may repeat a refused call for long
            process.communicate()
            assert ended["isError"], (side.name, name, ended)
            assert not os.path.exists(f"{side.work}/made.txt"), (side.name, name)
            if path:
                os.remove(path)


# Command lines whose answer or request differs. Those that only change what is written before
# the request, or name the same thing in another way, are in test_flags_without_a_server;
# several prompts, piped ones and --mode are in test_print_mode_answers.
ANSWERED = [
    ["-p", "--model", "local/small:high", "hello"], ["-p", "--thinking", "high", "hello"], ["-p", "--no-session", "hello"], ["-p", "--name", "a name", "hello"],
    ["-p", "-nt", "hello"], ["-p", "-t", "read,ls", "hello"], ["-p", "-xt", "bash,edit", "hello"], ["-p", "-nc", "hello"],
    ["-p", "--system-prompt", "Be brief.", "hello"], ["-p", "--append-system-prompt", "More.", "hello"],
    ["-p", "--permission-mode", "unrestricted", turns.LIST], ["-p", "@note.txt", "hello"], ["-p", "@folder", "hello"],
    ["-p", "--", "-hello"], ["-p", "/model small"], ["-p", "/quit"],
]


@whole
def test_a_path_that_is_refused(case):
    """The model names a file URL with a host: the call fails, and the run goes on."""
    name, arguments, failed, text = turns.calls(compare(case, turns.READ_URL).session())[0]
    same((name, arguments, failed, text), ("read", {"path": "file://notes.txt"}, True, "Invalid file URL path or host"), "the call")


@whole
def test_flags_in_a_turn(case):
    """Command lines of -p and json mode: the answer, the exit code and what the session keeps,
    with the number of tokens in each request."""
    flags(turns.sides(case), [(line, b"") for line in ANSWERED] + [(["-p", "-nt", "@note.txt", "hello"], b"piped \r\n text\n\n")])


def test_flags_without_a_server(case):
    """The same command lines when nothing listens: prompt, model, tools and session."""
    lines = [
        ["-p", "hello"], ["--print", "hello"], ["--mode", "text", "-p", "hello"], ["-p", "hello", "table"],
        ["-p", "--model", "small", "hello"], ["-p", "--provider", "local", "--model", "small", "hello"],
        ["-p", "--models", "local/*", "hello"], ["-p", "--model", "nothing", "hello"],
        ["-p", "--model", "local/small:high", "hello"], ["-p", "--thinking", "off", "hello"],
        ["-p", "--thinking", "high", "hello"], ["-p", "--api-key", "k", "hello"],
        ["-p", "--api-key", "k", "--model", "small", "hello"], ["-p", "--no-session", "hello"],
        ["-p", "--new", "hello"], ["-p", "--name", "a name", "hello"], ["-p", "-n", "b", "hello"],
        ["-p", "--no-tools", "hello"], ["-p", "-nt", "hello"], ["-p", "--no-builtin-tools", "hello"],
        ["-p", "-nbt", "hello"], ["-p", "--tools", "read,ls", "hello"], ["-p", "-t", "read", "hello"],
        ["-p", "--exclude-tools", "bash", "hello"], ["-p", "-xt", "bash,edit", "hello"],
        ["-p", "--no-context-files", "hello"], ["-p", "-nc", "hello"], ["-p", "hello"],
        ["-p", "--system-prompt", "Be brief.", "hello"], ["-p", "--append-system-prompt", "More.", "hello"],
        ["-p", "--offline", "hello"], ["-p", "--permission-mode", "unrestricted", "run ls"],
        ["-p", "--", "hello"], ["-p", "--", "-hello"], ["-p", "@note.txt", "hello"], ["-p", "@missing", "hello"],
        ["-p", "@empty", "hello"], ["-p", "@folder", "hello"], ["-p", "-a", "hello"], ["-p", "-na", "hello"],
        ["-p", "--approve", "hello"], ["-p", "--no-approve", "hello"], ["-p", "/model small"], ["-p", "/quit"], ["-p"],
        ["-p", ""], ["-p", "--unknown-flag", "hello"], ["-p", "--one", "1", "--two=2", "--model=x", "--name=y", "hello"],
    ]
    inputs = [(line, b"") for line in lines] + [(["-p"], b"hello\n"), (["-p", "hello"], b"  piped \r\n text\n\n"),
                                                (["-p", "@note.txt", "hello"], b"piped")]
    flags(turns.sides(case, **turns.CLOSED), inputs)


def flags(both, inputs):
    for side in both:
        for name, text in (("note.txt", "a note\n"), ("empty", ""), ("AGENTS.md", "Be kind.\n"), (".pi/settings.json", "{}")):
            os.makedirs(os.path.dirname(f"{side.work}/{name}"), exist_ok=True)
            with open(f"{side.work}/{name}", "w") as file:
                file.write(text)
        os.makedirs(f"{side.work}/folder")
    problems = []
    for line, piped in inputs:
        seen = []
        for side in both:
            before = set(side.sessions())
            done = side.run(*line, "-ns", input=piped) if "--" not in line else side.run("-ns", *line, input=piped)
            sessions = []
            for path in sorted(set(side.sessions()) - before):
                with open(path) as file:
                    sessions.append(turns.plain([json.loads(x) for x in file], side))
            out = turns.plain(done.out.decode(), side)
            words = turns.answer(sessions[0]) if sessions else ""
            assert words in out, (line, words, out)
            if words:               # the words of the model may differ, not where they are printed
                out = out.replace(words, "ANSWER")
            elif both[0].place and out.strip() and not sessions:
                out = "an answer that is not kept"
            seen.append((done.code, out, turns.plain(done.err.decode(), side), sessions))
        try:
            for what, ours, theirs in zip(("exit code", "stdout", "stderr"), *seen):
                same(ours, theirs, f"{line} {piped}: {what}")
            turns.alike(seen[0][3], seen[1][3], f"{line} {piped}: session")
        except AssertionError as error:
            problems.append(str(error))
    assert not problems, "\n".join(problems)


@whole
def test_session_flags_in_a_turn(case):
    """Which file each session flag writes, and what it then holds."""
    session_flags(turns.sides(case))


def test_session_flags_without_a_server(case):
    session_flags(turns.sides(case, **turns.CLOSED))


def session_flags(both):
    results = []
    for side in both:
        def run(*flags):
            before = {path: os.path.getsize(path) for path in side.sessions()}
            done = side.run("-p", "-ns", *flags, "hello", input=b"")
            out = done.out.decode()
            changed = [path for path in side.sessions() if before.get(path) != os.path.getsize(path)]
            entries = []
            for path in changed:
                with open(path) as file:
                    lines = [json.loads(line) for line in file]
                entries.append([(e["type"], e.get("message", {}).get("role"), bool(e.get("parentSession"))) for e in lines])
                words = turns.answer(lines)
                assert words in out, (flags, words, out)
                out = out.replace(words, "ANSWER") if words else out
            if done.code == 0 and not changed:
                assert out.strip(), done
                out = "an answer that is not kept"
            return done.code, out, turns.plain(done.err.decode(), side), len(before), entries
        out = [run(), run("--continue"), run("-c")]
        first = side.sessions()[0]
        out += [run("--session", first), run("--session", os.path.basename(first).split("_")[1][:13]),
                run("--session-id", "my-id"), run("--session-id", "my-id"), run("--fork", first), run("--session", "no-such"),
                run("--new"), run("--no-session"), run("--session-dir", f"{side.agent}/sessions/other"),
                run("-c", "--session-dir", f"{side.agent}/sessions/other")]
        results.append(out)
    for number, (ours, theirs) in enumerate(zip(*results)):
        same(json.dumps(ours), json.dumps(theirs), f"run {number}")

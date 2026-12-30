"""Background shells and the workflow tool: build/agents calls them directly (tests/agents.asm),
with real processes and files; RPC answers are compared with the Rust program; whole turns
run with the published model."""
import json
import os
import time

import turns
from support import ASM, RUST, TYPO, Skip, same
from turns import whole


def steps(case, *calls, env=None):
    done = case.run(f"{ASM}/build/agents", input=json.dumps({"calls": list(calls)}), env=env)
    same(done.code, 0, repr(done))
    return [json.loads(line) for line in done.out.decode().splitlines()], done.err.decode()


def shell(action, **more):
    return {"name": "background_shell", "args": {"action": action, **more}}


def said(result):
    return result["result"] if isinstance(result["result"], str) else result["result"]["content"][0]["text"]


def alive(pid):
    try:
        with open(f"/proc/{pid}/stat") as file:
            return file.read().rsplit(")", 1)[1].split()[0] != "Z"
    except FileNotFoundError:
        return False


def test_shell_life(case):
    command = "echo one; echo two >&2; sleep 0.3; printf '\\033[31mred\\033[0m\\n'; printf 'a\\377b'; exit 3"
    out, err = steps(case,
        shell("start", command=command, label="  my \x1b[1mjob "), shell("wait", id="sh-1"), shell("list"),
        shell("stop", id="sh-1"), shell("status", id="sh-1", tail_lines=2))
    same(out[0]["result"]["details"], {"shellId": "sh-1", "label": "my job", "status": "running"}, "started")
    text = said(out[1])
    assert text.startswith(f"Shell sh-1 (my job) — status: exited (3) · elapsed: 0s · total lines: 4\nCommand: {command}\n\n"), text
    assert text.endswith("Last 4 line(s):\none\ntwo\nred\na�b"), text
    assert said(out[2]).startswith("Background commands (1):\n- sh-1 [exited (3)] my job (0s) · 4 lines — "), out[2]
    same(said(out[3]), "Background command sh-1 was not running.", "stop of an ended one")
    assert said(out[4]).endswith("Last 2 line(s):\nred\na�b"), out[4]
    same(err, "", "stderr")


def test_refused(case):
    out, _ = steps(case, shell("nap"), shell("start"), shell("status"), shell("stop", id="sh-7"),
                   {"name": "bash", "args": {"command": "true", "background": True, "timeout": -1}},
                   shell("start", command="true"), shell("status", id="sh-01"))
    same([said(r) for r in out[:5]], [
        "Unknown background_shell action `nap` (expected start, list, status, wait, or stop)",
        'background_shell(action: "start") requires a non-empty `command`',
        'background_shell(action: "status") requires `id`',
        "Background command `sh-7` not found.",
        "Invalid timeout: must be a finite number of seconds"], "errors")
    same(said(out[6]), "Background command `sh-01` not found.", "not the id")


def test_stop_ends_the_group(case):
    out, err = steps(case,
        shell("start", command="sleep 60 & echo $! > child; wait"), {"sleep": 300},
        shell("stop", id="sh-1"), shell("status", id="sh-1"),
        shell("start", command="sleep 61 & echo $! > child2; exit 0"), {"sleep": 300},
        shell("status", id="sh-2"), {"command": "stop 2"}, {"command": "stop 2"})
    same(said(out[1]), "Stopped background command sh-1.", "stop")
    assert "status: stopped" in said(out[2]), out[2]
    # the shell has exited, but its child holds the output: still running, and stop reaches it
    assert "status: running" in said(out[4]), out[4]
    same([said(out[5]), said(out[6])],
         ["Stopped background command 2.", "No background command 2 is running."], "/shells stop")
    for name in ("child", "child2"):
        with open(case.path(name)) as file:
            assert not alive(int(file.read())), f"{name} outlived the stop"


def test_timeout_and_exit(case):
    out, err = steps(case,
        {"name": "bash", "args": {"command": "echo marker; sleep 5", "background": True, "timeout": 0.2}},
        {"command": "start sleep 62 & echo $! > child; wait"}, shell("wait", id="sh-1"))
    same(out[0]["result"]["details"], {"shellId": "sh-1", "label": "echo marker; sleep 5", "background": True}, "details")
    text = said(out[2])
    assert "status: failed (timed out after 0.200s)" in text and text.endswith("marker"), text
    same(err, "Stopped background command 2 (sleep 62 & echo $! > child; wait) because typo is exiting.\n", "exit")
    time.sleep(0.2)
    if os.path.exists(case.path("child")):
        with open(case.path("child")) as file:
            assert not alive(int(file.read() or 0) or 10 ** 9), "the command outlived typo"


def test_wait_times_out_and_output_is_capped(case):
    out, _ = steps(case,
        shell("start", command="sleep 30"), shell("wait", id="sh-1", timeout_secs=1),
        shell("start", command="head -c 5000000 /dev/zero | tr '\\0' x; echo END; i=0; while [ $i -lt 2500 ]; do "
                               "head -c 700 /dev/zero | tr '\\0' y; echo; i=$((i+1)); done; echo done"),
        shell("wait", id="sh-2"), shell("status", id="sh-2", tail_lines=9999),
        shell("start", command="head -c 100000 /dev/zero | tr '\\0' x; echo END"),
        shell("wait", id="sh-3"), shell("stop", id="sh-1"))
    assert said(out[1]).endswith("\n(Wait timed out — shell is still running in the background.)"), out[1]
    capped = said(out[4])
    assert "total lines: 2502\n" in capped and "[Output cut to the last 50.0KB]\n" in capped, capped[:300]
    assert len(capped) < 52 * 1024 and capped.endswith("y\ndone"), len(capped)
    line = said(out[6]).split("Last 1 line(s):\n")[1]
    assert line.startswith("[… 83619 bytes cut] x") and line.endswith("xEND"), line[:60]


def test_workflow_tool(case):
    spec = {"action": "save", "name": "w", "description": "d", "steps": [{"id": "a", "prompt": "go"}]}
    call = lambda **args: {"name": "workflow", "args": args}
    out, _ = steps(case, {"name": "workflow", "args": spec}, call(action="save", name="p", scope="project", steps=spec["steps"]),
                   call(action="list"), call(action="status"), call(action="status", runId="x"),
                   call(action="save", name="build", steps=spec["steps"]), call(action="save", name="w"),
                   call(action="save", name="w", steps=spec["steps"], scope="else"), call(action="run", name="w"), call())
    path = f"{case.home}/.typo/agent/workflows/w.json"
    summary = "Workflow: w\n  d\n  Steps:\n    - a (start): go"
    same(said(out[0]), f"Saved workflow `w` (global) to {path}\n{summary}", "saved")
    same(out[0]["result"]["details"], {"name": "w", "path": path, "scope": "global"}, "details")
    with open(path) as file:
        same(file.read(), json.dumps({"name": "w", "description": "d", "inputs": {}, "steps": spec["steps"]}, indent=2), "file")
    same(os.stat(path).st_mode & 0o777, 0o600, "mode")
    assert os.path.exists(case.path(".pi/workflows/p.json"))
    assert "[global] " + summary in said(out[2]), out[2]
    same(said(out[3]), "No workflow runs recorded yet.", "status")
    same([said(r) for r in out[4:8]], [
        'Workflow run "x" not found', "`build` is built in. Save this workflow under another name.",
        "workflow `save` needs `name` and `steps`.", 'Invalid workflow scope "else" (expected global or project)'], "refused")
    assert out[8]["error"] and "not implemented" in said(out[8]), out[8]
    same(said(out[9]), "workflow needs `action`: run, save, list or status.", "no action")


RPC = [
    {"type": "list_subagents", "id": "1"}, {"type": "list_peers", "id": "2"}, {"type": "poll_bus_inbox", "id": "3"},
    {"type": "abort_subagent", "id": "4", "subagentId": "x"}, {"type": "abort_subagent", "id": "5"},
    {"type": "send_bus_message", "id": "6", "message": "hi"}, {"type": "send_bus_message", "id": "7", "to": "parent"},
]


def test_rpc_without_agents(case):
    if not os.path.exists(RUST):
        raise Skip(f"no Rust reference at {RUST}")
    lines = "".join(json.dumps(c) + "\n" for c in RPC)
    for options in ((), ("--max-subagent-depth", "7")):
        ours, theirs = (case.run(p, "--mode", "rpc", "--no-session", *options, input=lines) for p in (TYPO, RUST))
        read = lambda done: [json.loads(line) for line in done.out.decode().splitlines() if '"response"' in line]
        same(read(ours), read(theirs), f"rpc {options}")


def turn(case, prompt, tools):
    """One prompt to both; the tool results of each, which the model caused."""
    pair = turns.sides(case, "openai-completions", settings={"subagents": True})
    seen = []
    for side in pair:
        done = side.run("--mode", "json", "-ns", "--tools", tools, prompt)
        same(done.code, 0, f"{side.name}: {done.err.decode()}")
        entries = side.session()
        usage = [e["message"]["usage"]["input"] + e["message"]["usage"]["cacheRead"] for e in entries
                 if e.get("message", {}).get("role") == "assistant"]
        seen.append((turns.calls(entries), usage[0]))
    return seen


@whole
def test_background_turn(case):
    (ours, our_tokens), (theirs, their_tokens) = turn(
        case, 'Call the background_shell tool with the action "start" and the command "echo made > made.txt".',
        "bash,background_shell")
    same(our_tokens, their_tokens, "the size of the first request: the same tools are declared")
    for calls in (ours, theirs):
        name, arguments, failed, text = calls[0]
        same((name, arguments["action"], failed), ("background_shell", "start", False), "the call")
        assert text.startswith("Started background command sh-1 ("), text
    same(ours[0][3], theirs[0][3], "the result")


@whole
def test_workflow_turn(case):
    (ours, our_tokens), (theirs, their_tokens) = turn(
        case, 'Call the workflow tool with the action "list".', "workflow")
    same(our_tokens, their_tokens, "the size of the first request")
    for calls in (ours, theirs):
        same((calls[0][0], calls[0][1]["action"], calls[0][2]), ("workflow", "list", False), "the call")
    same(ours[0][3], theirs[0][3], "the result")


@whole
def test_background_bash_turn(case):
    """A background command of bash declares background_shell for the next request."""
    pair = turns.sides(case, "openai-completions")
    seen = []
    for side in pair:
        done = side.run("--mode", "json", "-ns", 'Call the bash tool with the command "echo made > made.txt" and background set to true.')
        same(done.code, 0, f"{side.name}: {done.err.decode()}")
        entries = side.session()
        name, arguments, failed, text = turns.calls(entries)[0]
        same((name, arguments.get("background"), failed), ("bash", True, False), f"{side.name}: the call")
        seen.append((text, [e["message"]["usage"]["input"] + e["message"]["usage"]["cacheRead"] for e in entries
                            if e.get("message", {}).get("role") == "assistant"][:2]))
    same(seen[0], seen[1], "the result and the size of both requests")


def test_slash_commands(case):
    pane = case.terminal(f"{TYPO} --no-session -a", rows=40)
    case.wait_screen(pane, "Welcome to Typo")
    for command, answer in (("/shells start sleep 40", "Started background command 1: sleep 40."),
                            ("/shells", "1  [running]"),
                            ("/shells stop sh-1", "Stopped background command 1."),
                            ("/shells stop zz", "No background command zz is running."),
                            ("/workflow show build", "Workflow: build (built-in)")):
        case.tmux("send-keys", "-t", pane, "-l", command)
        case.tmux("send-keys", "-t", pane, "Escape")        # close the suggestions
        time.sleep(0.2)
        case.tmux("send-keys", "-t", pane, "Enter")
        case.wait_screen(pane, answer, 30)

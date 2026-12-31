"""Module "mcp": typo mcp add/remove/list/logout, the MCP clients against real servers, and
what a session tells the model, each compared with the Rust program.

The servers are real ones: the Rust program's own `typo mcp serve` over stdio, and the
reference server @modelcontextprotocol/server-everything (stdio and streamable HTTP) when
it is installed:
  npm install --prefix asm/build/everything @modelcontextprotocol/server-everything
or set MCP_EVERYTHING to its dist/index.js. Without it (or node) those tests are skipped.
"""
import json
import os
import shutil
import signal
import socket
import threading
import time

from support import ASM, RUST, TYPO, Skip
from turns import CLOSED, plain, sides, whole

EVERYTHING = os.environ.get(
    "MCP_EVERYTHING",
    f"{ASM}/build/everything/node_modules/@modelcontextprotocol/server-everything/dist/index.js")


def everything():
    node = shutil.which("node")
    if not node or not os.path.exists(EVERYTHING):
        raise Skip("needs node and @modelcontextprotocol/server-everything (see the file's header)")
    return node, EVERYTHING


def rust():
    if not os.path.exists(RUST):
        raise Skip(f"no Rust reference at {RUST}")


class Two:
    """Both programs, each with its own HOME and project folder."""

    def __init__(self, case):
        rust()
        self.case = case
        self.places = {}
        for name in ("asm", "rust"):
            home = f"{case.root}/{name}/home"
            os.makedirs(f"{home}/w")
            self.places[name] = home

    def run(self, name, *arguments, path=None):
        program = TYPO if name == "asm" else RUST
        home = self.places[name]
        env = {"HOME": home, "NO_PROXY": "127.0.0.1"}
        if path:
            env["PATH"] = path
        done = self.case.run(program, *arguments, env=env, cwd=f"{home}/w", timeout=120)
        return (done.code, done.out.decode().replace(home, "HOME"),
                done.err.decode().replace(home, "HOME"))

    def same(self, *arguments, **options):
        ours = self.run("asm", *arguments, **options)
        theirs = self.run("rust", *arguments, **options)
        assert ours == theirs, f"typo {' '.join(arguments)}\nasm:  {ours}\nrust: {theirs}"
        return ours

    def file(self, name, path):
        try:
            with open(f"{self.places[name]}/{path}", "rb") as file:
                return file.read().replace(self.places[name].encode(), b"HOME")
        except FileNotFoundError:
            return None

    def same_file(self, path):
        ours, theirs = self.file("asm", path), self.file("rust", path)
        assert ours == theirs, f"{path}\nasm:  {ours}\nrust: {theirs}"
        return ours

    def put(self, path, text):
        for home in self.places.values():
            os.makedirs(os.path.dirname(f"{home}/{path}"), exist_ok=True)
            with open(f"{home}/{path}", "w") as file:
                file.write(text)


GLOBAL = ".typo/agent/mcp.json"
PROJECT = "w/.pi/mcp.json"


def test_help(case):
    both = Two(case)
    for words in (["mcp"], ["mcp", "--help"], ["mcp", "help"], ["mcp", "add", "-h"]):
        both.same(*words)


def test_add_and_remove_write_what_rust_writes(case):
    both = Two(case)
    for words in (
        ["a", "--", "echo", "hi"],
        ["a", "--env", "A=1", "--env", "B=x=y", "--cwd", "/tmp", "--exposure", "direct",
         "--description", "d é \"q\"", "--", "echo", "a b", "-x", "--y", "--"],
        ["h", "https://example.invalid/x", "--header", "X=1", "--bearer-token-env-var", "TOK"],
        ["o", "--url", "http://127.0.0.1:1/mcp", "--oauth-client-id", "c", "--oauth-callback-port",
         "8080", "--oauth-client-name", "n", "--oauth-client-secret", "${S}"],
        ["d", "--exposure", "codemode-deferred", "--", "true"],
        ["p", "-l", "--", "cat"],
        ["p-x", "--local", "--", "cat"],
        ["p_x", "--", "cat"],                    # the same tool names as p-x
    ):
        both.same("mcp", "add", *words)
        both.same_file(GLOBAL)
        both.same_file(PROJECT)
    for words in (["a"], ["a"], ["p"], ["p", "-l"], ["h", "--local"]):
        both.same("mcp", "remove", *words)
        both.same_file(GLOBAL)
        both.same_file(PROJECT)


def test_add_keeps_the_file_and_its_indentation(case):
    both = Two(case)
    both.put(GLOBAL, '\ufeff{\n\t"other": [1, {"a": null}],\n\t"mcpServers": {\n\t\t"z": {"command": "z", "note": 1}\n\t}\n}\n')
    both.same("mcp", "add", "a", "--", "true")
    both.same_file(GLOBAL)


def test_rejections(case):
    both = Two(case)
    for words in (
        ["add"], ["add", "x"], ["add", "x", "--url", "u", "--", "c"], ["add", "x", "--bogus"],
        ["add", "x", "--env"], ["add", "x", "--env", "novalue", "--", "c"],
        ["add", "x", "--header", "A=1", "--", "c"], ["add", "x", "--cwd", "/", "--url", "http://a"],
        ["add", "bad name", "--", "c"], ["add", "x", "--exposure", "nope", "--", "c"],
        ["add", "x", "--url", "ftp://x"], ["add", "x", "--url", "http://x", "--oauth-callback-port", "abc"],
        ["list", "extra"], ["list", "--url", "x"], ["frob"], ["remove"], ["remove", "x", "y"],
        ["logout"], ["login", "x", "y", "z", "--bogus"],
    ):
        ours = both.run("asm", "mcp", *words)
        theirs = both.run("rust", "mcp", *words)
        if words[0] == "login":
            assert ours[0] == 1 and "not implemented" in ours[2], ours
        else:
            assert ours == theirs, f"{words}\nasm:  {ours}\nrust: {theirs}"
    both.same_file(GLOBAL)


def test_bad_files_are_reported(case):
    both = Two(case)
    for text in ("{", "[]", '{"mcpServers": 3}', '{"mcpServers": {"a": 1, "b": {}, "c": {"command": 2}, '
                 '"d": {"url": "http://h", "type": "x"}, "e": {"command": "c", "timeout": -1}}}'):
        both.put(GLOBAL, text)
        both.same("mcp", "list")
        both.same("mcp", "list", "--json")
        both.same("mcp", "add", "n", "--", "true")
        both.same_file(GLOBAL)


def test_list_and_logout_without_a_server(case):
    both = Two(case)
    both.same("mcp", "list")
    both.same("mcp", "list", "--json")
    both.same("mcp", "logout", "zz")
    both.same("mcp", "add", "h", "http://127.0.0.1:1/mcp")
    both.same("mcp", "add", "a", "--", "echo")
    both.same("mcp", "add", "p", "-l", "--", "echo")
    both.same("mcp", "logout", "a")
    both.same("mcp", "logout", "h")
    both.same("mcp", "logout", "zz")
    store = {"mcp__h|http://127.0.0.1:1/mcp": {"tokens": {"access_token": "t"}}, "other": {"x": 1}}
    both.put(".typo/agent/mcp-auth.json", json.dumps(store))
    both.same("mcp", "logout", "h")
    both.same_file(".typo/agent/mcp-auth.json")


def test_list_stdio_servers(case):
    both = Two(case)
    both.same("mcp", "add", "typo", "--exposure", "direct", "--", RUST, "mcp", "serve", "--no-session")
    both.same("mcp", "add", "bad", "--", "/nonexistent/prog")
    both.same("mcp", "add", "cwd", "--cwd", "/nope", "--", "cat")
    both.same("mcp", "add", "err", "--", "sh", "-c", "echo boom >&2; exit 3")
    both.same("mcp", "add", "junk", "--", "sh", "-c", "echo not json; sleep 0.2")
    both.same("mcp", "add", "env", "--env", "A=${UNSET_VARIABLE}", "--", "true")
    both.put(PROJECT, '{"mcpServers": {"p": {"command": "true"}}}')
    code, out, _ = both.same("mcp", "list")
    assert code == 1 and "connected, " in out and "boom" in out and "is ignored" in out, out
    both.same("mcp", "list", "--json")


def test_nul_in_a_server_command(case):
    """No part of a command with a NUL byte runs."""
    both = Two(case)
    servers = {"program": {"command": "touch\0x", "args": ["program-ran"]},
               "argument": {"command": "touch", "args": ["argument-ran\0x"]},
               "variable": {"command": "touch", "args": ["variable-ran"], "env": {"A": "b\0c"}},
               "folder": {"command": "touch", "args": ["folder-ran"], "cwd": ".\0x"}}
    both.put(GLOBAL, json.dumps({"mcpServers": servers}))
    code, _, _ = both.same("mcp", "list")
    assert code == 1
    for home in both.places.values():
        assert os.listdir(f"{home}/w") == [], home


def test_list_time_limit(case):
    both = Two(case)
    both.put(GLOBAL, '{"mcpServers": {"slow": {"command": "sleep", "args": ["5"], "timeout": 0.3}}}')
    code, out, _ = both.same("mcp", "list")
    assert code == 1 and "timed out after 300ms" in out, out


def test_stdio_processes_are_ended(case):
    """A server that ignores the end of its input, with a child of its own, leaves nothing."""
    both = Two(case)
    marker = f"{case.root}/pids"
    script = f"trap '' TERM; sleep 60 & echo $$ $! >> {marker}; cat >/dev/null; wait"
    both.put(GLOBAL, json.dumps({"mcpServers": {"s": {"command": "sh", "args": ["-c", script], "timeout": 0.3}}}))
    both.run("asm", "mcp", "list")
    with open(marker) as file:
        pids = [int(pid) for pid in file.read().split()]
    assert len(pids) == 2
    for _ in range(50):
        alive = [pid for pid in pids if os.path.exists(f"/proc/{pid}")
                 and open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()[0] != "Z"]
        if not alive:
            break
        time.sleep(0.1)
    assert not alive, alive


def test_list_the_reference_server(case):
    node, script = everything()
    both = Two(case)
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    server = case.start(node, script, "streamableHttp", env={"PORT": str(port)}, stdin=None)
    for _ in range(200):
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            break
        except OSError:
            assert server.poll() is None, "the server ended"
            time.sleep(0.05)
    both.same("mcp", "add", "stdio", "--exposure", "direct", "--", node, script, "stdio")
    both.same("mcp", "add", "http", "--url", f"http://127.0.0.1:{port}/mcp")
    both.same("mcp", "add", "missing", "--url", f"http://127.0.0.1:{port}/nothing")
    path = os.path.dirname(node) + ":" + os.environ["PATH"]
    code, out, _ = both.same("mcp", "list", path=path)
    assert out.count("connected, ") == 2 and "resources: " in out, out
    both.same("mcp", "list", "--json", path=path)


def test_log_messages_and_rotation(case):
    both = Two(case)
    lines = [
        {"jsonrpc": "2.0", "method": "notifications/message", "params": {"level": "error", "logger": "db", "data": "a\nb\r\nc"}},
        {"jsonrpc": "2.0", "method": "notifications/message", "params": {"data": {"k": [1, "é"]}}},
        {"jsonrpc": "2.0", "method": "notifications/message"},
    ]
    case.write("lines", "".join(json.dumps(line) + "\n" for line in lines))
    both.put(GLOBAL, json.dumps({"mcpServers": {"l": {"command": "sh", "args": ["-c", f"cat {case.path('lines')}; sleep 0.3"]}}}))
    both.run("asm", "mcp", "list")
    both.run("rust", "mcp", "list")
    strip = lambda text: [line.split("] ", 1)[1] if line.startswith("2") else line for line in text.decode().split("\n")]
    ours, theirs = both.file("asm", ".typo/agent/mcp.log"), both.file("rust", ".typo/agent/mcp.log")
    assert ours and strip(ours) == strip(theirs), (ours, theirs)
    assert os.stat(f"{both.places['asm']}/.typo/agent/mcp.log").st_mode & 0o777 == 0o600


# ---- what a session tells the model ----

def declared(side):
    """The system message of the run's session: its sections' MCP part and the tools."""
    for entry in side.session():
        message = entry.get("message", {})
        if message.get("role") == "system":
            sections = message.get("sections", {})
            return {"mcp_servers": sections.get("mcp_servers"),
                    "tools": [tool for tool in message.get("toolsAdded", [])
                              if tool["name"] not in ("read", "bash", "edit", "write", "grep", "find", "ls")
                              and (tool["name"].startswith(("mcp__", "list_mcp", "read_mcp")) or tool["name"] == "tool_search")]}
    raise AssertionError("no system message")


def session_case(case, servers, *arguments):
    """Run both against a closed provider port and compare what they declared."""
    node, _ = everything()
    ours, theirs = sides(case, url=CLOSED["url"], settings=CLOSED["settings"])
    results = []
    for side in (ours, theirs):
        with open(f"{side.agent}/mcp.json", "w") as file:
            json.dump({"mcpServers": servers}, file)
        side.env["PATH"] = os.path.dirname(node) + ":" + side.env["PATH"]
        done = side.run("-p", "--exclude-tools", "codemode", *arguments, "hi")
        results.append(declared(side))
    assert results[0] == results[1], f"asm:  {json.dumps(results[0])[:3000]}\nrust: {json.dumps(results[1])[:3000]}"
    return results[0]


def test_session_direct_tools(case):
    node, script = everything()
    found = session_case(case, {"e": {"command": node, "args": [script, "stdio"], "exposure": "direct",
                                      "toolExposure": {"get-*": "hidden", "echo": "direct"}}})
    names = [tool["name"] for tool in found["tools"]]
    assert "mcp__e__echo" in names and "list_mcp_resources" in names, names


def test_session_deferred_servers(case):
    node, script = everything()
    servers = {
        "zed-server": {"command": node, "args": [script, "stdio"], "exposure": "deferred",
                       "description": "  Reference things.\nSecond line."},
        "a": {"command": node, "args": [script, "stdio"], "exposure": "deferred", "description": "x" * 400},
        "off": {"command": "true", "enabled": False, "exposure": "deferred"},
    }
    found = session_case(case, servers)
    assert [tool["name"] for tool in found["tools"]] == ["tool_search"], found
    assert "mcp__zed_server (tool_search): Reference things." in found["mcp_servers"], found


def test_session_selection(case):
    node, script = everything()
    server = {"e": {"command": node, "args": [script, "stdio"], "exposure": "direct"}}
    found = session_case(case, server, "--tools", "read,mcp__e__echo")
    assert [tool["name"] for tool in found["tools"]] == ["mcp__e__echo"], found


def test_session_long_names(case):
    node, script = everything()
    found = session_case(case, {"a-very-long-server-name-that-makes-every-tool-name-too-long": {
        "command": node, "args": [script, "stdio"], "exposure": "direct"}})
    assert all(len(tool["name"]) <= 64 for tool in found["tools"]), found


# ---- whole turns ----

def results_of(side):
    out = []
    for entry in side.session():
        message = entry.get("message", {})
        if message.get("role") == "toolResult":
            out.append({"name": message["toolName"], "error": message.get("isError"),
                        "content": message["content"], "details": message.get("details")})
    return out


def turn_case(case, servers, prompt, tools="mcp__e__echo,tool_search"):
    node, _ = everything()
    ours, theirs = sides(case)
    found = []
    for side in (ours, theirs):
        with open(f"{side.agent}/mcp.json", "w") as file:
            json.dump({"mcpServers": servers}, file)
        side.env["PATH"] = os.path.dirname(node) + ":" + side.env["PATH"]
        # Only the MCP tool and tool_search: the small local model is slow with more.
        # A short system prompt: the small model on a CPU reads the usual one slowly.
        # naming a tool in --tools declares it at once; None keeps a deferred one for tool_search
        chosen = ["--tools", tools] if tools else ["--exclude-tools", "read,bash,edit,write,grep,find,ls,codemode"]
        side.run("-p", *chosen, "--thinking", "off", "-ns", "-nc",
                 "--system-prompt", "You call the tool you are asked to call, once, then answer briefly.",
                 prompt, timeout=900)
        found.append(plain(results_of(side), side))
    return found


@whole
def test_turn_direct_tool(case):
    node, script = everything()
    ours, theirs = turn_case(case, {"e": {"command": node, "args": [script, "stdio"], "exposure": "direct"}},
                             'Call the mcp__e__echo tool with the message "hello". Then say done.')
    assert ours and ours[0]["name"] == "mcp__e__echo" and not ours[0]["error"], ours
    assert ours[0] == theirs[0], (ours, theirs)


@whole
def test_turn_tool_search(case):
    node, script = everything()
    ours, theirs = turn_case(case, {"e": {"command": node, "args": [script, "stdio"], "exposure": "deferred"}},
                             'Call the tool_search tool with the query "echo message back". Then say done.')
    assert ours and ours[0]["name"] == "tool_search", ours
    assert ours[0] == theirs[0], (ours, theirs)


def one_call(case, tool, prompt, exposure="direct"):
    """One call of one tool by the model, stored the same by both programs."""
    node, script = everything()
    ours, theirs = turn_case(case, {"e": {"command": node, "args": [script, "stdio"], "exposure": exposure}},
                             prompt, tools=tool)
    assert ours and ours[0]["name"] == tool, ours
    assert ours[0] == theirs[0], (ours, theirs)
    return ours[0]


@whole
def test_turn_image_result(case):
    found = one_call(case, "mcp__e__get_tiny_image", "Call the mcp__e__get_tiny_image tool once. Then say done.")
    assert "image" in [block["type"] for block in found["content"]], found


@whole
def test_turn_resource_links(case):
    one_call(case, "mcp__e__get_resource_links",
             "Call the mcp__e__get_resource_links tool with count 2. Then say done.")


@whole
def test_turn_list_resources(case):
    found = one_call(case, "list_mcp_resources", 'Call list_mcp_resources with server "e". Then say done.')
    assert not found["error"], found


@whole
def test_turn_read_resource(case):
    found = one_call(case, "read_mcp_resource",
                     'Call read_mcp_resource with server "e" and uri '
                     '"demo://resource/static/document/features.md". Then say done.')
    assert not found["error"], found


@whole
def test_turn_search_then_call(case):
    """A tool that tool_search loads is declared and can be called, also after resuming."""
    node, script = everything()
    # only echo is left, so that the search finds it
    server = {"command": node, "args": [script, "stdio"], "exposure": "deferred",
              "toolExposure": {name: "hidden" for name in ("get-*", "toggle-*", "gzip-*", "trigger-*", "simulate-*")}}
    options = ["--exclude-tools", "read,bash,edit,write,grep,find,ls,codemode,list_mcp_resources,"
               "list_mcp_resource_templates,read_mcp_resource", "--thinking", "off", "-ns", "-nc",
               "--system-prompt", "You call the tool you are asked to call, once, then answer briefly."]
    found = []
    for side in sides(case):
        with open(f"{side.agent}/mcp.json", "w") as file:
            json.dump({"mcpServers": {"e": server}}, file)
        side.env["PATH"] = os.path.dirname(node) + ":" + side.env["PATH"]
        side.run("-p", *options, 'Call tool_search with the query "echo".', timeout=900)
        side.run("-p", "-c", *options, 'Call the mcp__e__echo tool with the message "hello".', timeout=900)
        declared = [[tool["name"] for tool in entry["message"].get("toolsAdded", [])]
                    for entry in side.session() if entry.get("message", {}).get("role") == "system"]
        found.append((plain(results_of(side), side), [names for names in declared if names]))
    (results, declared), theirs = found
    assert results and "mcp__e__echo" in results[0]["details"]["loaded"], results
    assert any("mcp__e__echo" in names for names in declared), (declared, theirs[1])
    assert (results, declared) == theirs, f"asm:  {(results, declared)}\nrust: {theirs}"


@whole
def test_turn_progress_updates(case):
    node, script = everything()
    tool = "mcp__e__trigger_long_running_operation"
    server = {"command": node, "args": [script, "stdio"], "exposure": "direct"}
    found = []
    for side in sides(case):
        with open(f"{side.agent}/mcp.json", "w") as file:
            json.dump({"mcpServers": {"e": server}}, file)
        side.env["PATH"] = os.path.dirname(node) + ":" + side.env["PATH"]
        done = side.run("-p", "--mode", "json", "--tools", tool, "--thinking", "off", "-ns", "-nc",
                        "--system-prompt", "You call the tool you are asked to call, once, then answer briefly.",
                        f"Call the {tool} tool with duration 1 and steps 2.", timeout=900)
        events = [json.loads(line) for line in done.out.decode().splitlines()]
        found.append([(event["toolName"], plain(event["partialResult"], side))
                      for event in events if event.get("type") == "tool_execution_update"])
    assert found[0] and found[0] == found[1], f"asm:  {found[0]}\nrust: {found[1]}"


# ---- typo mcp serve ----

class Client:
    """A running `typo mcp serve` of one side, spoken to as an MCP client does."""

    def __init__(self, case, program, home, *arguments, env=None):
        os.makedirs(f"{home}/w", exist_ok=True)
        self.home = home
        self.process = case.start(program, "mcp", "serve", *arguments,
                                  env={"HOME": home, **(env or {})}, cwd=f"{home}/w")
        self.frames = []

    def send(self, message):
        line = message if isinstance(message, str) else json.dumps(message)
        self.process.stdin.write(line.encode() + b"\n")
        self.process.stdin.flush()

    def request(self, ident, method, **params):
        self.send({"jsonrpc": "2.0", "id": ident, "method": method, **({"params": params} if params else {})})

    def call(self, ident, name, **arguments):
        self.request(ident, "tools/call", name=name, arguments=arguments)

    def reply(self, ident, seconds=120):
        for frame in self.frames:
            if frame.get("id") == ident and ("result" in frame or "error" in frame):
                return frame
        timer = threading.Timer(seconds, self.process.kill)
        timer.start()
        try:
            for line in self.process.stdout:
                frame = json.loads(line)
                self.frames.append(frame)
                if frame.get("id") == ident and ("result" in frame or "error" in frame):
                    return frame
        finally:
            timer.cancel()
        raise AssertionError(f"no reply to {ident}; got {self.frames[-3:]}")

    def end(self, seconds=30):
        self.process.stdin.close()
        self.frames += [json.loads(line) for line in self.process.stdout]
        return self.process.wait(seconds)


def rq(ident, method, **params):
    return json.dumps({"jsonrpc": "2.0", "id": ident, "method": method, **({"params": params} if params else {})})


def call(ident, name, **arguments):
    return rq(ident, "tools/call", name=name, arguments=arguments)


PROTOCOL = [
    rq(1, "initialize", protocolVersion="2025-06-18"), rq(2, "initialize", protocolVersion="1999"),
    '{"jsonrpc":"2.0","method":"notifications/initialized"}', "nonsense", "[1," + rq(3, "ping") + "]", "[]",
    '{"id":4}', '{"id":5,"result":{}}', rq("six", "nope"), '{"jsonrpc":"2.0","method":"nope"}',
    rq(7, "logging/setLevel", level="debug"), rq(8, "logging/setLevel", level="x"),
    rq(9, "resources/templates/list"), rq(10, "resources/list"), rq(11, "resources/read", uri="typo://permissions"),
    rq(12, "resources/read", uri="zz"), rq(13, "prompts/list"), rq(14, "prompts/get", name="typo_goal"),
    rq(15, "prompts/get", name="typo_goal", arguments={"objective": " do é \n it "}), rq(16, "prompts/get", name="q"),
    call(17, "write", path="a", content="x\ny\n"), call(18, "read", path="a"),
    call(19, "edit", path="a", edits=[{"oldText": "x", "newText": "z"}]), call(20, "ls"),
    call(21, "grep", pattern="z"), call(22, "find", pattern="*"), call(23, "bash", command="echo hi; exit 3"),
    call(24, "bash", command="true", background=True), call(25, "read"), call(26, "ls", path="/nonexist"),
    call(27, "nope"), call(28, "typo_sessions"), call(29, "typo_sessions", action="read"),
    call(30, "typo_sessions", action="read", session_id="zz"), call(31, "typo_prompt"),
    call(32, "typo_prompt", prompt="hi", thinking="huge"), call(33, "typo_prompt", prompt="hi", session_id=3),
    call(34, "typo_prompt", prompt="hi", session_id="zz"), call(35, "typo_prompt", prompt="hi", session_id="-x"),
    rq(36, "completion/complete", ref={"type": "ref/prompt"}, argument={"value": ""}),
    call(37, "bash", command="echo ok"),
]


def conversation(case, both, arguments):
    """Every PROTOCOL line to both, the replies by id."""
    found = []
    for name, program in (("asm", TYPO), ("rust", RUST)):
        client = Client(case, program, both.places[name], *arguments)
        for line in PROTOCOL:
            client.send(line)
        client.request("end", "prompts/list")
        client.reply("end")
        assert client.end() == 0
        replies = {}
        for frame in client.frames:
            replies.setdefault(json.dumps(frame.get("id")), []).append(frame)
        for frames in replies.values():
            frames.sort(key=lambda frame: json.dumps(frame, sort_keys=True))
        found.append(json.loads(json.dumps(replies).replace(both.places[name], "HOME")))
        os.remove(f"{both.places[name]}/w/a") if os.path.exists(f"{both.places[name]}/w/a") else None
    return found


def protocol_case(case, arguments, differ=()):
    both = Two(case)
    ours, theirs = conversation(case, both, arguments)
    assert ours.keys() == theirs.keys(), (ours.keys(), theirs.keys())
    for ident in ours:
        if ident in ("1", "2"):     # the instructions name only the tools this build has
            for frame in ours[ident] + theirs[ident]:
                frame["result"].pop("instructions")
        if ident in differ:
            assert all(frame["result"]["isError"] for frame in ours[ident] + theirs[ident]), ident
            continue
        assert ours[ident] == theirs[ident], f"{ident}\nasm:  {ours[ident]}\nrust: {theirs[ident]}"
    return ours


def test_serve_protocol(case):
    ours = protocol_case(case, [])
    assert ours["18"][0]["result"]["content"][0]["text"].startswith("x"), ours["18"]


def test_serve_protocol_ask(case):
    ours = protocol_case(case, ["--permission-mode", "ask"])
    assert "Ask mode is on" in ours["17"][0]["result"]["content"][0]["text"]


def test_serve_protocol_read_only(case):
    protocol_case(case, ["--read-only"])


def test_serve_protocol_allowlist(case):
    protocol_case(case, ["--tools", "read, nope,zz,typo_models"])


def test_serve_tool_definitions(case):
    both = Two(case)
    for arguments in ([], ["--read-only"], ["--tools", "read,typo_models,typo_prompt,typo_sessions"]):
        found = []
        for name, program in (("asm", TYPO), ("rust", RUST)):
            client = Client(case, program, both.places[name], *arguments)
            client.request(1, "tools/list")
            tools = {tool["name"]: tool for tool in client.reply(1)["result"]["tools"]}
            client.end()
            found.append(tools)
        ours, theirs = found
        # not in this build, so not offered
        for name in ("typo_classify", "typo_todo"):
            theirs.pop(name, None)
        assert list(ours) == list(theirs), (list(ours), list(theirs))
        for name in ours:
            if name == "typo_prompt":
                wanted = theirs[name]["inputSchema"]["properties"]
                del wanted["read_only"], wanted["goal_max_continuations"]
                assert ours[name]["inputSchema"] == theirs[name]["inputSchema"], name
            else:
                assert ours[name] == theirs[name], name


def test_serve_options(case):
    both = Two(case)
    for words in (["--help"], ["--bogus"], ["--cwd", "/nonexist"], ["--cwd"], ["--permission-mode", "zz"],
                  ["--model"], ["--tools"], ["--thinking"], ["--provider"]):
        both.same("mcp", "serve", *words)


RULES = ".typo/agent/permissions.json"
SETTINGS = ".typo/agent/settings.json"


def test_serve_rules(case):
    """Rules, modes and files a rule or the safety floor protects, as the Rust program decides."""
    for number, (arguments, files) in enumerate((
            ([], {RULES: '{"deny":[{"tool":"read"}]}'}),
            ([], {RULES: '{"deny":[{"tool":"read","path":"**/hidden/**"},{"tool":"grep","path":"*.key"}]}'}),
            ([], {RULES: '{"deny":[{"tool":"bash","command":"echo*"}],"ask":[{"tool":"ls"}],"mode":"ask"}'}),
            ([], {RULES: '{"allow":[{"tool":"write","path":"**/made"},{"tool":"bash","command":"true"}],"mode":"auto"}'}),
            (["--permission-mode", "auto"], {RULES: '{"mode":"read-only"}'}),
            (["--permission-mode", "unrestricted"], {SETTINGS: '{"permissionMode":"bogus"}'}),
            ([], {SETTINGS: '{"permissionMode":"bogus"}'}),
            ([], {SETTINGS: '{"permissionMode":"read-only"}'}),
            ([], {SETTINGS: '{"permissionMode":3}'}),
            (["--read-only"], {SETTINGS: '{"permissionMode":3}'}),
            ([], {RULES: '{broken'}),
            (["--approve"], {"w/.pi/permissions.json": '{"mode":"ask","deny":[{"tool":"find"}]}'}),
            ([], {"w/.pi/permissions.json": '{"mode":"ask"}'}),
            ([], {SETTINGS: '{"hooks":{"PreToolUse":[{"command":"exit 2"}]}}'}))):
        found = []
        for name, program in (("asm", TYPO), ("rust", RUST)):
            home = f"{case.root}/{number}/{name}"
            for path, text in {**files, "w/open.txt": "needle\n", "w/hidden/a": "needle\n", "w/b.key": "needle\n",
                               ".typo/agent/auth.json": '{"needle":1}'}.items():
                os.makedirs(os.path.dirname(f"{home}/{path}"), exist_ok=True)
                with open(f"{home}/{path}", "w") as file:
                    file.write(text)
            client = Client(case, program, home, *arguments)
            client.request(1, "resources/read", uri="typo://permissions")
            for ident, (tool, words) in enumerate((
                    ("write", {"path": "made", "content": "1"}), ("ls", {}), ("read", {"path": "open.txt"}),
                    ("read", {"path": "hidden/a"}), ("grep", {"pattern": "needle", "context": 1}),
                    ("grep", {"pattern": "needle", "path": home}), ("bash", {"command": "echo made > by-shell"}),
                    ("bash", {"command": "true"}), ("bash", {"command": "cat ~/.typo/agent/auth.json"}),
                    ("read", {"path": f"{home}/.typo/agent/auth.json"}), ("find", {"pattern": "*.txt"})), 2):
                client.call(ident, tool, **words)
            answers = []
            for ident in range(1, 13):
                answer = client.reply(ident)["result"]
                for block in answer.get("content", []):
                    # ripgrep names the files of a folder in any order
                    block["text"] = sorted(block["text"].replace(home, "HOME").split("\n"))
                answers.append(answer)
            client.end()
            answers.append(sorted(os.listdir(f"{home}/w")))
            answers.append(sorted(client.process.stderr.read().decode().replace(home, "HOME").splitlines()))
            found.append(answers)
        for ident, (ours, theirs) in enumerate(zip(*found)):
            assert ours == theirs, f"{files} {ident}\nasm:  {ours}\nrust: {theirs}"


def gone(pid):
    try:
        with open(f"/proc/{pid}/stat") as file:
            return file.read().rsplit(")", 1)[1].split()[0] == "Z"
    except FileNotFoundError:
        return True


def started(path):
    for _ in range(200):
        if os.path.exists(path) and open(path).read().strip():
            return int(open(path).read())
        time.sleep(0.05)
    raise AssertionError("the command did not start")


def ended(pid):
    for _ in range(200):
        if gone(pid):
            return
        time.sleep(0.05)
    raise AssertionError(f"process {pid} is still running")


def test_serve_cancel(case):
    both = Two(case)
    for name, program in (("asm", TYPO), ("rust", RUST)):
        client = Client(case, program, both.places[name])
        client.call(1, "bash", command="echo $$ > pid; sleep 30")
        client.call(2, "bash", command="echo never > never")
        client.call(3, "ls")
        pid = started(f"{both.places[name]}/w/pid")
        client.send({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 2}})
        client.request(4, "ping")
        assert client.reply(4)["result"] == {}, name
        client.send({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}})
        client.reply(3)
        ended(pid)
        assert client.end() == 0
        assert [frame["id"] for frame in client.frames] == [4, 3], (name, client.frames)
        assert not os.path.exists(f"{both.places[name]}/w/never"), name


def test_serve_end_of_input_and_signal(case):
    both = Two(case)
    for name, program in (("asm", TYPO), ("rust", RUST)):
        # end of input: a short call is still answered, a long one is cancelled after 2 s
        client = Client(case, program, both.places[name])
        client.call(1, "bash", command="echo quick")
        client.call(2, "bash", command="echo $$ > pid; sleep 30")
        client.process.stdin.close()
        began = time.time()
        assert client.end() == 0, name
        assert 1.5 < time.time() - began < 15, (name, time.time() - began)
        assert [frame["id"] for frame in client.frames] == [1], (name, client.frames)
        ended(started(f"{both.places[name]}/w/pid"))
        os.remove(f"{both.places[name]}/w/pid")
        # SIGTERM stops the running command and ends with 128 + 15
        client = Client(case, program, both.places[name])
        client.call(1, "bash", command="echo $$ > pid; sleep 30")
        pid = started(f"{both.places[name]}/w/pid")
        client.process.send_signal(signal.SIGTERM)
        assert client.process.wait(15) == 143, name
        ended(pid)


@whole
def test_serve_prompt_and_sessions(case):
    ours, theirs = sides(case)
    found = []
    for side in (ours, theirs):
        work = side.work
        client = Client(case, side.program, side.home, "--cwd", work, env=side.env)
        client.call(1, "typo_models", kind="chat")
        models = client.reply(1)["result"]["structuredContent"]["chat"]
        client.request(2, "tools/call", name="typo_prompt", _meta={"progressToken": "p"},
                       arguments={"prompt": "Use the bash tool to run: echo marker", "thinking": "off"})
        first = client.reply(2, 600)["result"]
        assert not first["isError"], first
        ident = first["structuredContent"]["sessionId"]
        progress = [frame["params"] for frame in client.frames if frame.get("method") == "notifications/progress"]
        client.call(3, "typo_prompt", prompt="Say hello.", session_id=ident, model="local/small")
        second = client.reply(3, 600)["result"]
        assert not second["isError"] and second["structuredContent"]["sessionId"] == ident, second
        client.call(4, "typo_prompt", prompt="Say hello.", model="local/none")
        missing = client.reply(4)["result"]
        client.call(5, "typo_sessions")
        listed = client.reply(5)["result"]["structuredContent"]["sessions"]
        client.call(6, "typo_sessions", action="read", session_id=ident)
        read = client.reply(6)["result"]["structuredContent"]
        client.request(7, "resources/read", uri=f"typo://session/{ident}")
        resource = json.loads(client.reply(7)["result"]["contents"][0]["text"])
        client.request(8, "completion/complete", ref={"type": "ref/resource"}, argument={"value": ident[:12]})
        completion = client.reply(8)["result"]["completion"]["values"]
        client.request(9, "resources/list")
        uris = [item["uri"] for item in client.reply(9)["result"]["resources"]]
        client.end()
        roles = [message["role"] for message in read["messages"]]
        assert read["sessionId"] == ident == resource["sessionId"], (side.name, ident, read["sessionId"])
        assert resource["messages"] == read["messages"], (side.name, resource, read)
        assert ident in completion, (side.name, ident, completion)
        assert f"typo://session/{ident}" in uris, (side.name, uris)
        assert ident in [item["id"] for item in listed if item["active"]], (side.name, ident, listed)
        # the Rust program also lists claude-code models when the `claude` command is installed
        found.append({"models": [(m["provider"], m["id"], m["contextWindow"]) for m in models
                                 if m["provider"] == "local"],
                      "progress": [(note["progressToken"], note["progress"], note["message"]) for note in progress],
                      "stop": first["structuredContent"]["stopReason"], "keys": sorted(first["structuredContent"]),
                      "missing": missing["content"], "roles": [r for r in roles if r != "system"]})

        # a second server continues the saved conversation
        again = Client(case, side.program, side.home, "--cwd", work, env=side.env)
        again.call(1, "typo_prompt", prompt="Say goodbye.", session_id=ident[:])
        third = again.reply(1, 600)["result"]
        again.call(2, "typo_sessions", action="read", session_id=ident)
        count = len(again.reply(2)["result"]["structuredContent"]["messages"])
        again.end()
        assert not third["isError"] and count > len(read["messages"]), third
    assert found[0] == found[1], f"asm:  {found[0]}\nrust: {found[1]}"

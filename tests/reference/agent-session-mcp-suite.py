#!/usr/bin/env python3
"""Differential CLI adapter for packages/coding-agent/test/suite/agent-session-mcp.test.ts.

The upstream suite drives AgentSession in-process.  This adapter runs the same
observable assertions through the shipped CLI surface: a fixture MCP stdio
server, a loopback OpenAI-completions provider that records the declared tools,
and an observation extension that reads the extension API's active/tool lists.
"""
import argparse
import http.server
import json
import os
import pathlib
import signal
import subprocess
import sys
import tempfile
import threading
import time


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FIXTURE = ROOT / "tests/fixtures/mcp_session_fixture.py"
OBSERVE = str(ROOT / "tests/fixtures/mcp_observe.mjs")
REPORT = HERE / "upstream-suites/Sd49d3da59a.json"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/coding-agent/test/suite/agent-session-mcp.test.ts"
TINY_PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg=="
PLUGINS = tempfile.TemporaryDirectory(prefix="mcp-suite-plugins-")


def plugin(name, source):
    path = pathlib.Path(PLUGINS.name) / name
    path.write_text(source)
    return str(path)


OTHER_CODEMODE = plugin("other_codemode.mjs", """
export default function extension(pi) {
  pi.registerTool({name: "codemode", label: "codemode",
    description: "Another extension's codemode tool.", parameters: {},
    defaultActive: false, execute: async () => ({content: [], details: undefined})});
}
""")
PLUGIN_REG = plugin("plugin_reg.mjs", """
export default function extension(pi) {
  pi.registerMcpServer(process.env.PLUGIN_NAME, {
    command: process.env.PLUGIN_PY, args: [process.env.PLUGIN_FIXTURE],
    env: {FIXTURE_MODE: process.env.PLUGIN_EXPOSURE ?? "direct",
          FIXTURE_CALLS: process.env.PLUGIN_CALLS ?? ""},
    exposure: process.env.PLUGIN_EXPOSURE ?? "direct"});
}
""")
PLUGIN_LATE = plugin("plugin_late.mjs", """
export default function extension(pi) {
  pi.on("session_start", () => pi.registerMcpServer("late", {
    command: process.env.PLUGIN_PY, args: [process.env.PLUGIN_FIXTURE],
    env: {FIXTURE_MODE: "codemode"}, exposure: "codemode"}));
  pi.registerCommand("unreg", {handler: async () => pi.unregisterMcpServer("late")});
}
""")
PLUGIN_REJECT_A = plugin("plugin_reject_a.mjs", """
export default function extension(pi) {
  pi.registerMcpServer("taken", {url: process.env.MCP_FIXTURE_URL + "/x"});
  pi.registerMcpServer("taken", {url: process.env.MCP_FIXTURE_URL + "/y"});
  pi.registerMcpServer("my-server", {url: process.env.MCP_FIXTURE_URL + "/x"});
}
""")
PLUGIN_REJECT_B = plugin("plugin_reject_b.mjs", """
export default function extension(pi) {
  for (const name of ["taken", "my_server"]) {
    try { pi.registerMcpServer(name, {url: process.env.MCP_FIXTURE_URL + "/z"}); }
    catch (error) { console.error(String(error)); }
  }
}
""")
PLUGIN_ORPHAN = plugin("plugin_orphan.mjs", """
export default function extension(pi) {
  pi.registerCommand("mcp", {description: "replacement", handler: async () => {}});
  pi.registerMcpServer("orphan", {url: process.env.MCP_FIXTURE_URL + "/orphan"});
}
""")
PLUGIN_CONFIG = plugin("plugin_config.mjs", """
export default function extension(pi) {
  pi.registerMcpServer(process.env.PLUGIN_NAME, {url: process.env.MCP_FIXTURE_URL + "/plugin", exposure: "direct"});
}
""")
PLUGIN_ACTIVATE = plugin("plugin_activate.mjs", """
export default function extension(pi) {
  let starts = 0;
  pi.on("before_agent_start", () => {
    if (++starts === 2) pi.setActiveTools(process.env.MCP_ACTIVATE.split(","));
  });
}
""")
PLUGIN_RELOAD = plugin("plugin_reload.mjs", """
export default function extension(pi) {
  pi.registerCommand("rr", {description: "reload", handler: async (_a, ctx) => { await ctx.reload(); }});
}
""")


def scenario(name, exposure="direct", *, requests=((),), timeout=10, args=(), extra=None,
             mcp_env=None, extensions=(OBSERVE,), phase=False, tool_exposure=None,
             description=None, instructions=None, resources=False, init_delay=None,
             server_name="docs", settings=None, prompts=("hello",), phase_steps=(),
             configured=True, env_extra=None, turn_delay=None, init_gate=False,
             release_after_request=None, wait_ready=False, wait_tool=None,
             wait_timeout=15000, release_file=False, idle=False):
    cfg = {"command": sys.executable, "args": [str(FIXTURE)]}
    env = {"FIXTURE_MODE": exposure}
    if resources:
        env["FIXTURE_RESOURCES"] = "1"
    if description:
        cfg["description"] = description
    if tool_exposure:
        cfg["toolExposure"] = tool_exposure
    if init_delay is not None:
        env["FIXTURE_INIT_DELAY"] = str(init_delay)
    if instructions:
        env["FIXTURE_INSTRUCTIONS"] = instructions
    if mcp_env:
        env.update(mcp_env)
    cfg["env"] = env
    cfg["exposure"] = exposure
    return {"cfg": cfg, "requests": requests, "timeout": timeout, "args": list(args),
            "extra": extra or {}, "extensions": list(extensions), "phase": phase,
            "name": server_name, "settings": settings or {}, "nbt": settings is None,
            "prompts": list(prompts), "phase_steps": list(phase_steps),
            "configured": configured, "env_extra": env_extra or {},
            "turn_delay": turn_delay, "init_gate": init_gate,
            "release_after_request": release_after_request, "wait_ready": wait_ready,
            "wait_tool": wait_tool, "wait_timeout": wait_timeout,
            "release_file": release_file, "idle": idle}


def run(binary, spec, *, rpc=False, save_session=False, resume=None, cwd=None):
    temporary = tempfile.TemporaryDirectory(prefix="mcp-suite-")
    root = pathlib.Path(temporary.name)
    agent = root / "agent"
    agent.mkdir()
    observe, phase, call_log = root / "observed.jsonl", root / "phase", root / "calls"
    init_gate, ready = root / "init-gate", root / "ready"
    requests = []
    gated_requests = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            if self.path.startswith("/unavailable/"):
                self.send_error(404)
                return
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            requests.append(request)
            release_after = spec.get("release_after_request")
            if init_gate.exists() and init_gate.read_text().strip() == "hold":
                gated_requests.append(len(requests))
            if release_after and len(requests) >= release_after:
                init_gate.write_text("release")
            calls = spec["requests"][len(requests) - 1] if len(requests) <= len(spec["requests"]) else []
            if calls:
                tool_calls = [{"index": i, "id": cid, "type": "function",
                               "function": {"name": fn, "arguments": json.dumps(arg)}}
                              for i, (cid, fn, arg) in enumerate(calls)]
                chunk = {"choices": [{"index": 0, "delta": {"tool_calls": tool_calls},
                                      "finish_reason": "tool_calls"}]}
            else:
                chunk = {"choices": [{"index": 0, "delta": {"content": "done"},
                                      "finish_reason": "stop"}]}
            body = ("data: " + json.dumps(chunk) + "\n\ndata: [DONE]\n\n").encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    began = time.monotonic()
    try:
        model = {"providers": {"local": {
            "api": "openai-completions",
            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
            "apiKey": "fixture-token",
            "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}]}}}
        if "compat" in spec:
            model["providers"]["local"]["models"][0]["compat"] = spec["compat"]
        (agent / "models.json").write_text(json.dumps(model))
        cfg = dict(spec["cfg"])
        cfg.setdefault("env", {})["FIXTURE_CALLS"] = str(call_log)
        if spec["init_gate"]:
            cfg["env"]["FIXTURE_INIT_GATE"] = str(init_gate)
        if spec["wait_ready"]:
            cfg["env"]["FIXTURE_READY"] = str(ready)
        if spec["phase"]:
            phase.write_text("full")
            cfg["env"]["FIXTURE_PHASE"] = str(phase)
        mcp = {"mcpServers": {spec["name"]: cfg} if spec.get("configured", True) else {}}
        mcp.update(spec["extra"])
        (agent / "mcp.json").write_text(json.dumps(mcp))
        if spec["settings"]:
            (agent / "settings.json").write_text(json.dumps(spec["settings"]))
        env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(agent),
                   PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1", MCP_OBSERVE=str(observe))
        if spec["phase_steps"]:
            env.update(MCP_PHASE=str(phase), MCP_PHASE_STEPS=",".join(spec["phase_steps"]))
        if spec["turn_delay"] is not None:
            env["MCP_TURN_DELAY"] = str(spec["turn_delay"])
        if spec["init_gate"]:
            init_gate.write_text("hold")
        if spec["wait_ready"]:
            env["MCP_WAIT_READY"] = str(ready)
        if spec["release_file"]:
            # The observe extension writes "release" into the same gate the
            # fixture reads, at the start of the first agent_end hook.
            env["MCP_RELEASE_FILE"] = str(init_gate)
        if spec["wait_tool"]:
            env["MCP_WAIT_TIMEOUT"] = str(spec["wait_timeout"])
            env["MCP_IDLE_WAIT_TOOL" if spec["idle"] else "MCP_WAIT_TOOL"] = spec["wait_tool"]
        env["MCP_FIXTURE_URL"] = f"http://127.0.0.1:{server.server_port}/unavailable"
        env.update(spec["env_extra"])
        session = root / "session.jsonl"
        if resume is not None:
            session.write_text(resume)
            save_session = True
        argv = [binary, "--mode", "rpc" if rpc else "json", "--provider", "local", "--model", "test"]
        argv += ["--session", str(session)] if save_session else ["--no-session"]
        if spec["nbt"]:
            argv.append("-nbt")
        for extension in spec["extensions"]:
            argv += ["-e", extension]
        argv += spec["args"]
        if not rpc:
            argv += spec["prompts"]
        with tempfile.TemporaryFile(mode="w+") as errors:
            process = subprocess.Popen(argv, cwd=cwd or root, env=env, stdin=subprocess.PIPE if rpc else subprocess.DEVNULL,
                                       stdout=subprocess.PIPE, stderr=errors, text=True, start_new_session=True)
            lines = []
            prompt_at = None
            def submit_prompt():
                nonlocal prompt_at
                (prompt,) = spec["prompts"]
                prompt_at = time.monotonic() - began
                process.stdin.write(json.dumps({"type": "prompt", "id": "request", "message": prompt}) + "\n")
                process.stdin.flush()
            if rpc:
                if spec.get("wait_for_rpc_ready"):
                    process.stdin.write('{"type":"get_state","id":"ready"}\n')
                    process.stdin.flush()
                else:
                    submit_prompt()
            def collect_stdout():
                with process.stdout:
                    for line in process.stdout:
                        lines.append((time.monotonic() - began, line))
                        if rpc:
                            event = json.loads(line)
                            if event.get("id") == "ready" and event.get("success"):
                                submit_prompt()
                            elif event["type"] == "agent_end":
                                if spec["idle"]:
                                    deadline = time.monotonic() + spec["timeout"]
                                    while time.monotonic() < deadline:
                                        seen = observe.read_text() if observe.exists() else ""
                                        if '"label":"idle_wait"' in seen:
                                            break
                                        time.sleep(0.02)
                                process.stdin.close()
            reader = threading.Thread(target=collect_stdout)
            reader.start()
            try:
                process.wait(timeout=spec["timeout"])
                finished = True
            except subprocess.TimeoutExpired:
                finished = False
            finally:
                # A deliberately stalled fixture can outlive its CLI parent.
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                process.wait()
                reader.join()
            errors.seek(0)
            stderr = errors.read()
        events = [json.loads(line) for _, line in lines if line.strip()]
        results = [{"id": e["message"].get("toolCallId"), "error": e["message"].get("isError"),
                    "tool": e["message"].get("toolName"), "content": e["message"].get("content")}
                   for e in events if e["type"] == "message_end"
                   and e["message"].get("role") == "toolResult"]
        wire_order = [[t["function"]["name"] for t in request.get("tools", [])] for request in requests]
        declared = [sorted(names) for names in wire_order]
        descriptions = [{t["function"]["name"]: t["function"].get("description", "")
                         for t in request.get("tools", [])} for request in requests]
        systems = ["\n".join(m.get("content", "") if isinstance(m.get("content"), str)
                             else json.dumps(m.get("content"))
                             for m in request.get("messages", []) if m.get("role") == "system")
                   for request in requests]
        calls = call_log.read_text().splitlines() if call_log.exists() else []
        observed = [json.loads(line) for line in observe.read_text().splitlines() if line.strip()] if observe.exists() else []
        assistant_at = next((round(t, 2) for t, line in lines
                             if '"role":"assistant"' in line or '"role": "assistant"' in line), None)
        startup_notice_delay = None
        if spec.get("wait_for_rpc_ready") and prompt_at is not None:
            startup_notice_delay = next((t - prompt_at for (t, _), event in zip(lines, events)
                                         if event.get("method") == "notify" and event.get("message", "")
                                         .startswith("MCP servers are still connecting")), None)
        saved = []
        if session.exists():
            for line in session.read_text().splitlines():
                entry = json.loads(line)
                if entry.get("type") == "message":
                    saved.append(entry["message"])
        anchored = [[[tool["function"]["name"] for tool in message["tools"]]
                     for message in request["messages"] if "tools" in message] for request in requests]
        return {"anchored": anchored, "session": session.read_text() if session.exists() else None,
                "saved": saved, "results": results, "wire_order": wire_order, "declared": declared, "descriptions": descriptions,
                "systems": systems, "calls": calls, "observed": observed,
                "stderr": stderr[-3000:], "assistant_at": assistant_at, "startup_notice_delay": startup_notice_delay,
                "events": events, "exited": finished, "returncode": process.returncode, "request_count": len(requests),
                "gated_requests": gated_requests,
                "seconds": round(time.monotonic() - began, 3)}
    finally:
        server.shutdown()
        server.server_close()
        temporary.cleanup()


def text(result):
    return "\n".join(c.get("text", "") for c in (result.get("content") or [])
                     if c.get("type") == "text")


def last_text(result):
    return text(result).splitlines()[-1] if text(result).splitlines() else ""


def tool_names(observed, label="agent_end"):
    for entry in reversed(observed):
        if entry["label"] == label:
            return [tool["name"] for tool in entry["tools"]]
    return []


def section(system):
    start, end = system.find("<mcp_servers>"), system.find("</mcp_servers>")
    return system[start:end + len("</mcp_servers>")] if start >= 0 else ""


def event_types(observed):
    return [event.get("type") for event in observed["events"]]


def notification_types(observed):
    return [kind for kind in event_types(observed)
            if kind.startswith(("session", "agent_", "turn_"))]


PI = RUST = None
CACHE = {}


def pair(key, spec, **options):
    if key not in CACHE:
        CACHE[key] = (run(PI, spec, **options), run(RUST, spec, **options))
    return CACHE[key]


def check(key):
    def register(function):
        CHECKS[key] = function
        return function
    return register


CHECKS = {}


@check("codemode_full")
def codemode_full():
    code = '''
      const [a, b] = await Promise.allSettled([tools.mcp__docs__search({query:"mcp"}), tools.mcp__docs__search({query:"pi"})]);
      const failure = await tools.mcp__docs__fail({});
      const shot = await tools.mcp__docs__shot({});
      image(shot.content[0]);
      text(JSON.stringify({hits:[...a.value.structuredContent.hits,...b.value.structuredContent.hits],
        failed:failure.isError, failure:failure.content[0].text,
        found:ALL_TOOLS.filter(t=>t.name.includes("search")).map(t=>t.name), nested:ALL_TOOLS.map(t=>t.name)}));'''
    spec = scenario("codemode", "codemode", settings={"defaultTools": []},
                    requests=((("c", "codemode", {"code": code}),), ()))
    pi, rust = pair("codemode_full", spec)
    expected = {"hits": ["mcp guide", "mcp faq", "pi guide", "pi faq"], "failed": True,
                "failure": "server exploded", "found": ["mcp__docs__search"],
                "nested": ["mcp__docs__search","mcp__docs__fail","mcp__docs__shot"]}
    def matches(o):
        result = o["results"][0]
        active = next(item["active"] for item in o["observed"] if item["label"] == "agent_end")
        return (active == ["codemode"] and o["declared"][0] == ["codemode"]
                and all(t not in o["descriptions"][0]["codemode"] for t in ("Shared MCP Types:", "mcp__docs"))
                and result["error"] is False and len(result["content"]) == 3
                and result["content"][1] == {"type":"image","data":TINY_PNG,"mimeType":"image/png"}
                and json.loads(result["content"][2]["text"]) == expected
                and o["calls"] == ['search:{"query":"mcp"}', 'search:{"query":"pi"}', "fail:{}", "shot:{}"])
    ok = all(matches(o) for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "tests/fixtures/mcp_session_fixture.py::search/fail/shot -> Rust codemode result and call log equal the upstream assertions; direct declarations stay [codemode]")


@check("tree_navigation")
def tree_navigation():
    return ("blocked", "This adapter has no tree-navigation driver. Exercise an extension calling navigateTree and inspect the tools on each restored branch.")


@check("dash_reverse")
def dash_reverse():
    code = 'for (const q of ["dashed", "underscored"]) await tools[(await searchTools(q))[0].name]({});'
    for reverse in (False, True):
        spec = scenario("dash", "codemode", mcp_env={"FIXTURE_DASH":"1", "FIXTURE_REVERSE":str(int(reverse))},
                        settings={"defaultTools":["codemode"]}, requests=((("c","codemode",{"code":code}),), ()))
        for observed in pair(f"dash-{reverse}", spec):
            if observed["calls"] != ["read-file:{}", "read_file:{}"]:
                return "divergent", f"Reverse {reverse}: {observed['calls']}"
    return "verified", "tests/reference/agent-session-mcp-suite.py::dash_reverse exercises both server declaration orders"


@check("reject_direct")
def reject_direct():
    spec = scenario("codemode", "codemode", settings={"defaultTools": ["codemode"]},
                    requests=((("c", "mcp__docs__search", {"query": "x"}),), ()))
    pi, rust = pair("reject_direct", spec)
    ok = all(o["results"][0]["error"] is True and text(o["results"][0]) == "Tool mcp__docs__search not found" and o["calls"] == [] for o in (pi, rust))
    return ("verified" if ok else "divergent",
            f"src/mcp/registry.rs::active_names/definitions; Rust result {text(rust['results'][0])!r}")


@check("direct_declare")
def direct_declare():
    spec = scenario("direct", "direct", settings={"defaultTools": ["mcp__docs__search"]},
                    requests=((("s", "mcp__docs__search", {"query": "direct"}),), ()))
    pi, rust = pair("direct_declare", spec)
    def matches(o):
        observed = next(entry for entry in o["observed"] if entry["label"] == "agent_end")
        tools = {t["name"]: t for t in observed["tools"]}
        return (o["wire_order"][0] == ["mcp__docs__search", "mcp__docs__fail", "mcp__docs__shot"]
                and "codemode" not in observed["active"] and text(o["results"][0]) == "direct guide\ndirect faq"
                and tools["mcp__docs__fail"].get("annotations") == {"destructiveHint": True, "readOnlyHint": False}
                and "annotations" not in tools["mcp__docs__search"])
    return ("verified" if all(matches(o) for o in (pi,rust)) else "divergent",
            "src/mcp/registry.rs::declaration -> declared search/fail/shot, fail annotations {destructiveHint:true,readOnlyHint:false}")


@check("withdraw_direct")
def withdraw_direct():
    spec = scenario("withdraw-direct", "direct", phase=True, phase_steps=("no-fail", "full"), settings={},
                    prompts=("one", "two", "three"), requests=((), (), ()))
    pi, rust = pair("withdraw_direct", spec)
    got = [any(n.endswith("__fail") for n in d) for d in rust["declared"][:3]]
    ok = got == [True, False, True] and got == [any(n.endswith("__fail") for n in d) for d in pi["declared"][:3]]
    return ("verified" if ok else "divergent",
            f"src/mcp/registry.rs::refresh/sync_registered; Rust declarations fail {got}")


@check("withdraw_codemode")
def withdraw_codemode():
    code = 'text(JSON.stringify(ALL_TOOLS.map(t=>t.name)))'
    # CLI clients poll list_changed between prompts. Give the codemode script
    # a turn with no tool call after each phase change so the refreshed catalog
    # is visible to the next script, matching the in-process assertion.
    spec = scenario("withdraw-codemode", "codemode", phase=True, phase_steps=("no-fail", "full"),
                    settings={"defaultTools": ["codemode"]}, prompts=("one", "two", "three", "four", "five"),
                    requests=((("c", "codemode", {"code": code}),), (), (("c", "codemode", {"code": code}),), (),
                              (("c", "codemode", {"code": code}),)))
    pi, rust = pair("withdraw_codemode", spec)
    lists = [json.loads(last_text(r)) for r in rust["results"]]
    ok = lists == [["mcp__docs__search", "mcp__docs__fail", "mcp__docs__shot"],
                   ["mcp__docs__search", "mcp__docs__shot"],
                   ["mcp__docs__search", "mcp__docs__fail", "mcp__docs__shot"]]
    # The upstream assertion reads getCallableToolNames() synchronously 10ms
    # after the notification. The CLI has no idle/mid-session callable-tool
    # query; both Pi and Rust refresh at the next prompt boundary instead, so
    # the exact immediate assertion is not observable through the CLI surface.
    return ("blocked" if ok else "divergent",
            f"src/mcp/registry.rs::script_tools order/refresh; prompt-boundary ALL_TOOLS {lists}; "
            "immediate getCallableToolNames() after list_changed is not exposed by the CLI")


@check("resources")
def resources():
    calls = (("l","list_mcp_resources",{}), ("t","list_mcp_resource_templates",{"server":"docs"}),
             ("r","read_mcp_resource",{"server":"docs","uri":"docs://pages/setup"}))
    spec = scenario("resources","direct",resources=True,settings={"defaultTools":[]},
                    requests=(calls, (("missing","read_mcp_resource",{"server":"nope","uri":"docs://x"}),), ()))
    def matches(o):
        listing, templates, read, missing = o["results"]
        end = next(entry for entry in o["observed"] if entry["label"] == "agent_end")
        annotations = next(tool.get("annotations") for tool in end["tools"] if tool["name"] == "read_mcp_resource")
        return ({"list_mcp_resources","list_mcp_resource_templates","read_mcp_resource"} <= set(end["active"])
                and json.loads(text(listing)) == {"resources":[{"server":"docs","uri":"docs://intro","name":"intro","mimeType":"text/markdown"}]}
                and json.loads(text(templates)) == {"server":"docs","resourceTemplates":[{"server":"docs","uriTemplate":"docs://pages/{slug}","name":"page"}]}
                and text(read) == "# docs://pages/setup" and missing["error"] is True
                and text(missing) == 'MCP server "nope" has no resources. Servers with resources: docs'
                and o["calls"] == ["read:docs://pages/setup"] and annotations == {"readOnlyHint":True})
    return ("verified" if all(matches(o) for o in pair("resources",spec)) else "divergent",
            "tests/reference/agent-session-mcp-suite.py::resources compares active names, resource metadata, unknown server error, calls and annotations")


@check("resources_codemode")
def resources_codemode():
    code = '''const l=await tools.list_mcp_resources({server:"docs"});
      const r=await tools.read_mcp_resource({server:"docs",uri:l.resources[0].uri});
      return {uris:l.resources.map(x=>x.uri),text:r.contents[0].text};'''
    spec = scenario("resources-codemode", "codemode", resources=True,
                    settings={"defaultTools": []}, requests=((("c", "codemode", {"code": code}),), ()))
    pi, rust = pair("resources_codemode", spec)
    expected = {"uris": ["docs://intro"], "text": "# docs://intro"}
    if pi["results"][0]["error"]:
        return "blocked", "The official CLI first script could not use this resource, while the upstream in-process harness could: " + last_text(pi["results"][0])
    ok = all(next(entry["active"] for entry in o["observed"] if entry["label"] == "agent_end") == ["codemode"]
             and json.loads(last_text(o["results"][0])) == expected and o["calls"] == ["read:docs://intro"] for o in (pi,rust))
    return ("verified" if ok else "divergent", "tests/reference/agent-session-mcp-suite.py::resources_codemode checks activation, values and resource calls")


@check("override")
def override():
    code = '''const names=ALL_TOOLS.map(t=>t.name).filter(n=>n.startsWith("mcp__docs__"));
const shot=await tools.mcp__docs__shot({});
let fail=false; try { await tools.mcp__docs__fail({}); } catch(e) { fail=true; }
text(JSON.stringify({names, image: shot.content[0].type, fail}));'''
    spec = scenario("override", "hidden", tool_exposure={"search": "direct", "s*": "codemode"},
                    settings={"defaultTools": ["codemode", "mcp__docs__search"]},
                    requests=((("c", "codemode", {"code": code}),), ()))
    pi, rust = pair("override", spec)
    expected = {"names":["mcp__docs__search","mcp__docs__shot"], "image":"image", "fail":True}
    ok = all(o["wire_order"][0] == ["codemode","mcp__docs__search"] and json.loads(last_text(o["results"][0])) == expected
             and all(name not in o["descriptions"][0]["codemode"] for name in ("mcp__docs__shot","mcp__docs__fail")) for o in (pi,rust))
    return ("verified" if ok else "divergent", "tests/reference/agent-session-mcp-suite.py::override checks exposure in the wire request, tool description and script")


@check("describe")
def describe():
    code = '''const docs=await describeNamespace("mcp__docs");
      const aliases=await Promise.all(["docs","mcp__docs"].map(n=>describeNamespace(n)));
      return {docs,sameForAliases:aliases.every(a=>JSON.stringify(a)===JSON.stringify(docs)),none:await describeNamespace("mcp__nope")};'''
    spec = scenario("describe", "codemode", description="Search the product docs",
                    instructions="Always search before reading.", settings={"defaultTools": ["tool_search"]},
                    requests=((("c", "codemode", {"code": code}),), ()))
    pi, rust = pair("describe", spec)
    expected = {"docs": {"name": "mcp__docs", "description": "Search the product docs",
                         "instructions": "Always search before reading.",
                         "tools": ["mcp__docs__search", "mcp__docs__fail", "mcp__docs__shot"]},
                "sameForAliases": True}
    # The pinned upstream test compares the literal TOOL_SEARCH_DESCRIPTION.
    search_description = (
        "# Tool discovery\n\nSearches over deferred tool metadata with BM25 and exposes matching tools "
        "for the next model call.\n\nSome of the tools, such as tools of MCP servers, may not have "
        "been provided to you upfront, and you should use this tool (`tool_search`) to search for "
        "the required tools. For MCP tool discovery, always use `tool_search`."
    )
    ok = all(
        json.loads(last_text(o["results"][0])) == expected
        and o["descriptions"][0].get("tool_search") == search_description
        and "mcp__docs" not in o["descriptions"][0]["codemode"]
        and "Always search" not in o["descriptions"][0]["codemode"]
        and "- mcp__docs (codemode): Search the product docs" in section(o["systems"][0])
        for o in (pi, rust)
    )
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::script_tools order/declaration -> configured description, instructions, server order")


@check("instructions")
def instructions():
    spec = scenario("instructions", "deferred", instructions="Docs search.\nLong guidance.",
                    settings={}, requests=((),))
    pi, rust = pair("instructions", spec)
    sections = [section(o["systems"][0]) for o in (pi,rust)]
    correct = ["- mcp__docs (tool_search): Docs search.\n" in sec and "Long guidance" not in sec for sec in sections]
    if not correct[0]:
        return "blocked", "Official CLI started the prompt before it received server instructions. The upstream in-process assertion waits for discovery."
    return ("verified" if correct[1] else "divergent", "tests/reference/agent-session-mcp-suite.py::instructions compares the single-line server summary")


@check("auto_false")
def auto_false():
    spec = scenario("auto-false", "codemode", extra={"autoEnableCodemode": False},
                    settings={"defaultTools": []}, requests=((),))
    pi, rust = pair("auto_false", spec, rpc=True)
    expected = [("warning", "MCP tools are only reachable from the codemode or tool_search tool, but neither is active (autoEnableCodemode is false); they cannot be called.")]
    observed = all(o["declared"] == [[]] and final_active(o) == [] and ui_notices(o) == expected for o in (pi, rust))
    if not observed:
        return "divergent", "RPC warnings or active tools differ when autoEnableCodemode is false."
    # A model-only probe can inspect and invoke the session's nested tools without
    # activating either built-in discovery tool. The first turn waits for tools/list.
    probe = plugin("callable-probe.mjs", """
export default pi => pi.registerTool({
    name: "probe", label: "Probe", description: "Report and call the nested search tool.",
    exposure: "model-only", parameters: {type: "object", properties: {}},
    async execute(_id, _args, _signal, _update, ctx) {
        const names = ctx.tools.map(tool => tool.name);
        const result = await ctx.executeTool("mcp__docs__search", {query: "nested"});
        return {content: [{type: "text", text: JSON.stringify({
            names, error: result.isError, content: result.result.content
        })}], details: {}};
    }
});
""")
    nested = scenario("auto-false-callable", "codemode", extra={"autoEnableCodemode": False},
                      extensions=(OBSERVE, probe), settings={"defaultTools": ["probe"]},
                      prompts=("wait", "call"), wait_ready=True, turn_delay=250,
                      requests=((), (("p", "probe", {}),), ()))
    for o in pair("auto_false_callable", nested):
        result = next(r for r in o["results"] if r["id"] == "p")
        if result["error"]:
            return "divergent", f"Nested call failed: {text(result)}"
        body = json.loads(text(result))
        if ("mcp__docs__search" not in body["names"] or body["error"]
                or text(body) != "nested guide\nnested faq" or o["declared"] != [["probe"]] * 3):
            return "divergent", f"Unexpected nested search or declarations: {body}, {o['declared']}"
    return "verified", "tests/reference/agent-session-mcp-suite.py::auto_false checks the RPC warning and empty active tools; a model-only tool lists and calls the nested MCP search."


def final_active(observed):
    return next(e["active"] for e in reversed(observed["observed"]) if e["label"] == "agent_end")


def ui_notices(observed):
    return [(e["notifyType"], e["message"]) for e in observed["events"] if e.get("method") == "notify"]


@check("reachable")
def reachable():
    spec = scenario("reachable", "codemode", extra={"autoEnableCodemode": False},
                    settings={"defaultTools": ["tool_search"]},
                    requests=((("s", "tool_search", {"query": "search the docs", "limit": 1}),),
                              (("c", "mcp__docs__search", {"query": "loaded"}),), ()))
    pi, rust = pair("reachable", spec, rpc=True)
    ok = all(text(o["results"][1]) == "loaded guide\nloaded faq"
             and final_active(o) == ["tool_search", "mcp__docs__search"]
             and ui_notices(o) == [] for o in (pi, rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::activate/search -> tool_search load then direct call succeeds")


@check("deferred_codemode")
def deferred_codemode():
    code = 'text(JSON.stringify(ALL_TOOLS.map(t=>t.name)))'
    spec = scenario("deferred-codemode", "deferred", args=("-xt", "tool_search"),
                    settings={"defaultTools": ["codemode"]},
                    requests=((("c", "codemode", {"code": code}),), ()))
    pi, rust = pair("deferred_codemode", spec, rpc=True)
    ok = all("mcp__docs__search" in json.loads(last_text(o["results"][0]))
             and final_active(o) == ["codemode"] and ui_notices(o) == [] for o in (pi, rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::script_tools -> deferred tools callable through codemode without tool_search")


@check("warn_neither")
def warn_neither():
    spec = scenario("warn-neither", "deferred", args=("-xt", "tool_search"),
                    settings={"defaultTools": []}, requests=((),))
    pi, rust = pair("warn_neither", spec, rpc=True)
    expected = [("warning", "MCP tools are only reachable from the codemode or tool_search tool, but neither is active; they cannot be called.")]
    ok = all(o["exited"] and o["request_count"] == 1 and final_active(o) == []
             and ui_notices(o) == expected for o in (pi, rust))
    return ("verified" if ok else "divergent",
            "tests/reference/agent-session-mcp-suite.py::warn_neither checks the RPC warning count, severity, text and empty final active tool list.")


@check("other_codemode")
def other_codemode():
    spec = scenario("other-codemode", "codemode", extensions=(OBSERVE, OTHER_CODEMODE),
                    settings={"defaultTools": []}, requests=((),))
    pi, rust = pair("other_codemode", spec)
    ok = all(o["declared"][0] == [] and any(e["label"] == "agent_end" for e in o["observed"]) and all(e["active"] == [] for e in o["observed"]) for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/extensions/host.cjs::mcpReplacement -> another extension's defaultActive:false codemode is not activated")


@check("slow_never")
def slow_never():
    # The provider releases initialize only after it sees the first wire
    # request, so a request while the gate is held proves Pi did not wait.
    spec = scenario("slow-never", "codemode", init_gate=True, release_after_request=1,
                    timeout=12, settings={"defaultTools": ["codemode"]}, requests=((),))
    pi, rust = pair("slow_never", spec)
    def matches(observed):
        return (observed["exited"] and observed["request_count"] == 1
                and observed["gated_requests"] == [1]
                and observed["assistant_at"] is not None
                and observed["declared"] == [["codemode"]]
                and [text(event["message"]) for event in observed["events"] if event["type"] == "message_end"
                     and event["message"]["role"] == "assistant"] == ["done"]
                and event_types(observed) == event_types(pi if observed is rust else rust))
    broken = scenario("slow-never-fail", "codemode", init_gate=True, release_after_request=1,
                      timeout=12, settings={}, requests=((),),
                      mcp_env={"FIXTURE_INIT_FAIL": "1"})
    broken_pi, broken_rust = pair("slow_never_failure", broken)
    def broken_matches(observed):
        return (observed["exited"] and observed["request_count"] == 1
                and observed["gated_requests"] == [1]
                and observed["assistant_at"] is not None
                and event_types(observed) == event_types(broken_pi if observed is broken_rust else broken_rust))
    ok = (matches(pi) and matches(rust)
          and section(pi["systems"][0]) == section(rust["systems"][0])
          and broken_matches(broken_pi) and broken_matches(broken_rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::load starts background handshakes; the first request is emitted while initialize is held, and a failing handshake does not block it")


@check("slow_description")
def slow_description():
    code = 'return (await tools.mcp__docs__search({query:"ready"})).structuredContent.hits;'
    spec = scenario("slow-description", "codemode", init_gate=True, release_after_request=1,
                    wait_ready=True, settings={"defaultTools": ["codemode"]}, prompts=("one", "two"),
                    requests=((), (("c", "codemode", {"code": code}),), ()))
    def matches(observed):
        descriptions = [tools.get("codemode") for tools in observed["descriptions"]]
        return (observed["exited"] and observed["gated_requests"] == [1]
                and len(descriptions) == 3 and bool(descriptions[0])
                and len(set(descriptions)) == 1
                and observed["calls"] == ['search:{"query":"ready"}']
                and not observed["results"][0]["error"]
                and json.loads(last_text(observed["results"][0])) == ["ready guide", "ready faq"])
    pi, rust = pair("slow_description", spec)
    return ("verified" if matches(pi) and matches(rust) else "divergent",
            "tests/reference/agent-session-mcp-suite.py::slow_description captures the declared description while initialize is held and after a successful nested call")


@check("slow_section")
def slow_section():
    spec = scenario("slow-section", "codemode", init_gate=True, release_after_request=1,
                    timeout=15, instructions="Slow docs.\nMore.", settings={},
                    prompts=("one", "two"), requests=((), ()), wait_ready=True)
    pi, rust = pair("slow_section", spec, save_session=True)
    def matches(observed):
        if len(observed["systems"]) < 2 or observed["gated_requests"] != [1]:
            return False
        first, second = section(observed["systems"][0]), section(observed["systems"][1])
        saved = observed["saved"]
        return (observed["exited"]
                and [message["role"] for message in saved] == ["system", "user", "assistant", "system", "user", "assistant"]
                and saved[0]["sections"]["mcp_servers"] == first
                and saved[3]["sections"] == {"mcp_servers": second}
                and "- mcp__docs (codemode)" in first and "Slow docs." not in first
                and "- mcp__docs (codemode): Slow docs." in second
                and observed["declared"][0] == observed["declared"][1]
                and notification_types(observed))
    ok = (matches(pi) and matches(rust)
          and section(pi["systems"][0]) == section(rust["systems"][0])
          and section(pi["systems"][1]) == section(rust["systems"][1])
          and notification_types(pi) == notification_types(rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::load lists the connecting server without a summary, then appends the server instructions on the prompt after its handshake completes")


@check("slow_direct_section")
def slow_direct_section():
    spec = scenario("slow-direct-section", "direct", tool_exposure={"shot": "codemode"},
                    init_delay=.03, instructions="Slow docs.", settings={}, requests=((),))
    pi, rust = pair("slow_direct_section", spec)
    ok = all("- mcp__docs (codemode): Slow docs." in section(o["systems"][0]) for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::load waits for direct server before append_servers_section")


@check("slow_direct_only")
def slow_direct_only():
    spec = scenario("slow-direct-only", "direct", init_delay=0, settings={}, requests=((),))
    pi, rust = pair("slow_direct_only", spec)
    ok = all(section(o["systems"][0]) == "" for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::append_servers_section omits servers with only direct tools")


@check("slow_script")
def slow_script():
    spec = scenario("slow-script", "codemode", init_gate=True, release_after_request=1,
                    timeout=15, settings={"defaultTools": ["codemode"]},
                    requests=((("c", "codemode", {"code": 'return (await tools.mcp__docs__search({query:"q"})).structuredContent;'}),), ()))
    pi, rust = pair("slow_script", spec)
    ok = all(o["results"][0]["error"] is False and json.loads(last_text(o["results"][0])) == {"hits":["q guide","q faq"]} and o["calls"] == ['search:{"query":"q"}'] for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::load connects before codemode script execution")


@check("slow_alias")
def slow_alias():
    spec = scenario("slow-alias", "codemode", init_gate=True, release_after_request=1,
                    timeout=15, server_name="slow-docs", settings={"defaultTools": ["codemode"]},
                    requests=((("c", "codemode", {"code": 'await tools.mcp__slow_docs__search({query:"q"}); return (await describeNamespace("slow_docs")).name;'}),), ()))
    pi, rust = pair("slow_alias", spec)
    ok = all(o["results"][0]["error"] is False and last_text(o["results"][0]) == "mcp__slow_docs" and o["calls"] == ['search:{"query":"q"}'] for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::script_tools alias -> mcp__slow_docs; script call succeeds")


@check("slow_no_script")
def slow_no_script():
    # Release only after the second wire request: a script that wrongly waits
    # for the server never reaches it.
    spec = scenario("slow-no-script", "codemode", init_gate=True, release_after_request=2,
                    timeout=15, settings={"defaultTools": ["codemode"]},
                    prompts=("one", "two"),
                    requests=((("c", "codemode", {"code": "return 1 + 1;"}),), ()))
    pi, rust = pair("slow_no_script", spec)
    def matches(observed):
        return (observed["exited"] and observed["request_count"] >= 2
                and observed["gated_requests"][:2] == [1, 2]
                and observed["results"] and observed["results"][0]["error"] is False
                and last_text(observed["results"][0]) == "2"
                and observed["calls"] == [])
    ok = matches(pi) and matches(rust) and event_types(pi) == event_types(rust)
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::wait_for_script does not wait when the script names no server; the second request arrives while initialize is still held")


@check("slow_toolsearch")
def slow_toolsearch():
    spec = scenario("slow-toolsearch", "deferred", init_gate=True, release_after_request=1,
                    timeout=15, settings={},
                    requests=((("s", "tool_search", {"query": "search the docs", "limit": 1}),),
                              (("c", "mcp__docs__search", {"query": "late"}),), ()))
    pi, rust = pair("slow_toolsearch", spec)
    ok = all(text(o["results"][1]) == "late guide\nlate faq" for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::search -> waited server is loaded and callable")


@check("slow_direct_hold")
def slow_direct_hold():
    spec = scenario("slow-direct-hold", "direct", init_delay=.03, settings={}, requests=((),))
    pi, rust = pair("slow_direct_hold", spec)
    ok = all("mcp__docs__search" in o["declared"][0] for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::load holds first prompt for direct servers")


@check("startup_wait")
def startup_wait():
    spec = scenario("startup-wait", "direct", init_gate=True,
                    timeout=30, settings={}, requests=((),))
    spec["args"] += ["--no-builtin-tools"]
    spec["wait_for_rpc_ready"] = True
    pi, rust = pair("startup_wait", spec, rpc=True)
    def matches(observed):
        return (observed["exited"] and observed["returncode"] == 0 and observed["request_count"] == 1
                and observed["gated_requests"] == [1]
                and observed["assistant_at"] is not None
                and observed["startup_notice_delay"] is not None
                and 9.5 <= observed["startup_notice_delay"] <= 12.5
                and [row["active"] for row in observed["observed"] if row["label"] == "agent_end"] == [[]]
                and observed["declared"] == [[]]
                and [text(event["message"]) for event in observed["events"] if event["type"] == "message_end"
                     and event["message"]["role"] == "assistant"] == ["done"]
                and [(event.get("notifyType"), event.get("message")) for event in observed["events"]
                     if event.get("method") == "notify"] == [
                         ("info", "MCP servers are still connecting; their tools become available once connected.")])
    ok = (matches(pi) and matches(rust)
          and pi["declared"] == rust["declared"]
          and section(pi["systems"][0]) == section(rust["systems"][0])
          and event_types(pi) == event_types(rust))
    if not ok:
        for name, observed in (("Pi", pi), ("Rust", rust)):
            details = {k: observed[k] for k in ("exited", "assistant_at", "startup_notice_delay", "gated_requests", "declared", "request_count")}
            print("MCP startup wait", name, details, event_types(observed), ui_notices(observed),
                  [text(e["message"]) for e in observed["events"] if e["type"] == "message_end" and e["message"]["role"] == "assistant"],
                  section(observed["systems"][0]) if observed["systems"] else None, flush=True)
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::refresh waits only DEFAULT_STARTUP_WAIT_MS (10s) for direct servers; the first request then goes out with no direct tools while initialize is still held")


@check("self_inactive")
def self_inactive():
    code = 'text(JSON.stringify(ALL_TOOLS.map(t=>t.name)))'
    spec = scenario("self-inactive", "direct", extensions=(OBSERVE, PLUGIN_ACTIVATE),
                    env_extra={"MCP_ACTIVATE": "codemode,mcp__docs__search"},
                    settings={"defaultTools": ["codemode", "mcp__docs__search"]},
                    prompts=("one", "two"), requests=((), (("c", "codemode", {"code": code}),)))
    pi, rust = pair("self_inactive", spec)
    ok = all(json.loads(last_text(observed["results"][0])) == ["mcp__docs__search"] for observed in (pi, rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::script_tools(declared) excludes codemode and inactive direct tools")


@check("search_tools")
def search_tools():
    code = '''const [match]=await searchTools("search the docs",{limit:1});
      const none=await searchTools("docs",{namespace:"mcp__other"});
      const declaration=await describeTool(match.name);
      const result=await tools[match.name]({query:"found"});
      text(JSON.stringify({name:match.name,sameAsAllTools:ALL_TOOLS.find(t=>t.name===match.name).description===match.description,
        none:none.length,declared:declaration.includes("codemode tool declaration:"),missing:(await describeTool("nope"))===undefined,
        hits:result.structuredContent.hits}));'''
    spec = scenario("search-tools", "codemode", settings={"defaultTools": ["codemode"]},
                    requests=((("c", "codemode", {"code": code}),), ()))
    pi, rust = pair("search_tools", spec)
    expected = {"name": "mcp__docs__search", "sameAsAllTools": True, "none": 0, "declared": True,
                "missing": True, "hits": ["found guide", "found faq"]}
    ok = all(observed["results"][0]["error"] is False
             and json.loads(observed["results"][0]["content"][1]["text"]) == expected
             and observed["calls"] == ['search:{"query":"found"}'] for observed in (pi, rust))
    return ("verified" if ok else "divergent",
            "tests/reference/agent-session-mcp-suite.py::search_tools compares the result and exact server call in both CLIs")


def check_startup_declarations():
    for delayed in ("zulu", "alpha"):
        names = ["zulu", "alpha"]
        servers = {name: scenario(name, "direct", init_delay=.6 if name == delayed else 0)["cfg"]
                   for name in names}
        spec = scenario("completion-order", extra={"mcpServers": servers}, extensions=())
        expected = [f"mcp__{name}__{tool}" for name in sorted(names, key=lambda name: name == delayed)
                    for tool in ("search", "fail", "shot")]
        for observed in pair(("completion-order", delayed), spec):
            assert observed["wire_order"] == [expected], observed["wire_order"]

    for exposure in ("direct", "deferred", "codemode"):
        indirect = exposure != "direct"
        spec = scenario("selected-resource", exposure, resources=True, settings={},
                        args=("--tools", "read_mcp_resource"), prompts=("one", "two"),
                        init_gate=indirect, release_after_request=1 if indirect else None,
                        wait_ready=True, turn_delay=120)
        for observed in pair(("selected-resource", exposure), spec):
            declared = [] if indirect else ["read_mcp_resource"]
            assert observed["wire_order"] == [declared, declared], observed["wire_order"]
            assert "read_mcp_resource" in tool_names(observed["observed"]), observed["observed"]
            if indirect:
                assert observed["gated_requests"] == [1], observed["gated_requests"]


def check_resumed_declarations():
    search = (("s", "tool_search", {"query": "search the docs", "limit": 1}),)
    name = "mcp__docs__search"
    for anchored in (False, True):
        compat = {"supportsMidConvoSystemMessages": anchored, "supportsMidConvoToolAdditions": anchored}
        for binary in (PI, RUST):
            with tempfile.TemporaryDirectory(prefix="mcp-resume-cwd-") as cwd:
                discover = scenario("discover", "deferred", requests=(search, ()))
                discover["compat"] = compat
                first = run(binary, discover, save_session=True, cwd=cwd)
                assert first["wire_order"] == [["tool_search"], ["tool_search"] if anchored else ["tool_search", name]]
                assert first["anchored"] == [[], [[name]] if anchored else []]
                resume = scenario("resume", "deferred", init_gate=True, release_after_request=1,
                                  wait_ready=True, prompts=("resume", "again"))
                resume["compat"] = compat
                next_run = run(binary, resume, resume=first["session"], cwd=cwd)
                assert next_run["gated_requests"] == [1], next_run["gated_requests"]
                assert next_run["wire_order"] == [["tool_search"], ["tool_search"]], next_run["wire_order"]
                assert next_run["anchored"] == [[], []], next_run["anchored"]


def check_script_catalog():
    tool = plugin("schema.mjs", """
export default pi => pi.registerTool({name:"footnote-tool", label:"Schema", description:"Schema fixture",
    exposure:"codemode", parameters:{type:"object", properties:{
        "query-list":{type:"array", items:{$ref:"#/$defs/Choice"}, description:"List of choices"},
        z:{type:"boolean"}}, required:["query-list"], $defs:{Choice:{enum:["x","y"]}}},
    outputSchema:{type:"object",properties:{ok:{type:"boolean"}},required:["ok"]},
    execute: async () => ({content:[{type:"text",text:"ok"}], structuredContent:{ok:true}})});
""")
    keys = ["mcp__docs__search", "mcp__docs__fail", "list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource", "footnote_tool"]
    code = """const out = {}; for (const name of NAMES) {
      const found = (await searchTools(name,{limit:10})).find(t=>t.name===name);
      out[name] = [ALL_TOOLS.find(t=>t.name===name)?.description, await describeTool(name), found?.description];
    } text(JSON.stringify(out));""".replace("NAMES", json.dumps(keys))
    spec = scenario("samples", "codemode", resources=True, settings={"defaultTools":[]},
                    extensions=(OBSERVE, tool), requests=((("c","codemode",{"code":code}),), ()))
    outputs = []
    for observed in pair("sample-text", spec):
        assert not observed["results"][0]["error"], observed["results"][0]
        samples = json.loads(last_text(observed["results"][0]))
        for name in keys:
            listed, described, searched = samples[name]
            assert listed and listed == described == searched, (name, samples[name])
        assert "Promise<CallToolResult<{ hits: Array<string>; }>>" in samples["mcp__docs__search"][0]
        assert 'Promise<{ ok: boolean; }>' in samples["footnote_tool"][0]
        outputs.append(samples)
    assert outputs[0] == outputs[1], [(name, outputs[0][name], outputs[1][name]) for name in keys if outputs[0][name] != outputs[1][name]]
    spec = scenario("only", "direct", settings={"codemode":{"mode":"only"},"defaultTools":["codemode","mcp__docs__search"]},
                    requests=((("c","codemode",{"code":"text(JSON.stringify(ALL_TOOLS.map(t=>t.name)))"}),), ()))
    for observed in pair("only-direct", spec):
        assert observed["declared"][0] == ["codemode"], observed["declared"]
        assert json.loads(last_text(observed["results"][0])) == ["mcp__docs__search","mcp__docs__fail","mcp__docs__shot"]


@check("branch")
def branch():
    return ("blocked", "The fixture does not navigate between branches and check each branch’s tool-search loadout.")


@check("no_match")
def no_match():
    spec = scenario("no-match", "direct", settings={"defaultTools": ["tool_search"]},
                    requests=((("s", "tool_search", {"query": "docs"}),), ()))
    pi, rust = pair("no_match", spec)
    ok = all(text(o["results"][0]) == "No matching tools found." for o in (pi,rust))
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::search ignores already-declared direct tools")


@check("ext_server")
def ext_server():
    spec = scenario("ext-server", "direct", extensions=(OBSERVE, PLUGIN_REG), configured=False,
                    env_extra={"PLUGIN_NAME": "plugin", "PLUGIN_PY": sys.executable,
                               "PLUGIN_FIXTURE": str(FIXTURE), "PLUGIN_EXPOSURE": "direct"},
                    settings={"defaultTools": []}, requests=((),))
    pi, rust = pair("ext_server", spec)
    ok = any("mcp__plugin__search" in d for d in rust["declared"])
    return ("verified" if ok else "divergent",
            "src/extensions/host.cjs::registerMcpServer -> extension scope server declares mcp__plugin__search")


@check("late_server")
def late_server():
    code = 'text(JSON.stringify(ALL_TOOLS.map(t=>t.name)))'
    spec = scenario("late-server", "codemode", extensions=(OBSERVE, PLUGIN_LATE), settings={"defaultTools": ["codemode"]},
                    prompts=("one", "/unreg", "two"), requests=((("c", "codemode", {"code": code}),), (),
                                                              (("c", "codemode", {"code": code}),)),
                    env_extra={"PLUGIN_PY": sys.executable, "PLUGIN_FIXTURE": str(FIXTURE)})
    pi, rust = pair("late_server", spec)
    first, second = [json.loads(last_text(r)) for r in rust["results"]]
    ok = ("mcp__late__search" in first and "mcp__late__search" not in second
          and "mcp__late__search" in json.loads(last_text(pi["results"][0]))
          and "mcp__late__search" not in json.loads(last_text(pi["results"][1])))
    return ("verified" if ok else "divergent",
            "src/extensions/host.cjs::registerMcpServer/unregisterMcpServer -> late tools appear then withdraw")


@check("config_prefer")
def config_prefer():
    frames = []
    for name in ("my-docs", "my_docs"):
        spec = scenario("config-" + name, "direct", server_name="my-docs", extensions=(OBSERVE, PLUGIN_CONFIG),
                        env_extra={"PLUGIN_NAME": name}, settings={"defaultTools": []},
                        requests=((("c", "mcp__my_docs__search", {"query": "cfg"}),), ()))
        pi, rust = pair("config_" + name, spec)
        frames.append((text(rust["results"][0]), rust["calls"], pi["calls"]))
    ok = all(frame == ("cfg guide\ncfg faq", ['search:{"query":"cfg"}'], ['search:{"query":"cfg"}'])
             for frame in frames)
    return ("verified" if ok else "divergent",
            "src/mcp/registry.rs::load dedupes -/_ namespaces and prefers configured my-docs over extension URL")


@check("reject_names")
def reject_names():
    spec = scenario("reject-names", "direct", extensions=(OBSERVE, PLUGIN_REJECT_A, PLUGIN_REJECT_B),
                    configured=False, settings={"defaultTools": []}, requests=((),))
    pi, rust = pair("reject_names", spec)
    expected = [f'Error: MCP server "taken" is already registered by extension "{PLUGIN_REJECT_A}"',
                'Error: MCP server "my_server" conflicts with registered server "my-server"']
    ok = all([line for line in o["stderr"].splitlines() if line.startswith("Error: MCP server")] == expected for o in (pi,rust))
    return ("verified" if ok else "divergent", "tests/reference/agent-session-mcp-suite.py::reject_names compares both exceptions and the owner path")


@check("orphan")
def orphan():
    spec = scenario("orphan", "direct", extensions=(OBSERVE, PLUGIN_ORPHAN), configured=False,
                    settings={"defaultTools": []}, requests=((),))
    pi, rust = pair("orphan", spec)
    message = f'Extension error ({PLUGIN_ORPHAN}): MCP server "orphan" is registered, but no loaded extension connects MCP servers; another extension may have replaced the built-in MCP support'
    ok = all([line for line in o["stderr"].splitlines() if line.startswith("Extension error (")] == [message] for o in (pi,rust))
    return ("verified" if ok else "divergent", "tests/reference/agent-session-mcp-suite.py::orphan compares the complete registration error once in each CLI")


@check("resume")
def resume():
    return ("blocked", "The fixture does not reopen the persisted session after its MCP connection completes.")


@check("loadout")
def loadout():
    return ("blocked", "The fixture does not capture the restored session state at session_start and at the first prompt.")


@check("late_restore")
def late_restore():
    return ("blocked", "assertions inspect getActiveToolNames before the postponed connection registers tools; not exposed by the CLI event stream")


@check("reload")
def reload():
    spec = scenario("reload", "deferred", extensions=(PLUGIN_RELOAD,), settings={"defaultTools": ["tool_search"]},
                    prompts=("load", "/rr", "after"),
                    requests=((("s", "tool_search", {"query": "search the docs", "limit": 1}),), (),
                              (("c", "mcp__docs__search", {"query": "again"}),)))
    pi, rust = pair("reload", spec)
    return ("blocked",
            f"Pi CLI /reload drops the tool_search-loaded tool (call error {bool(pi['results'] and pi['results'][-1]['error'])}); suite's in-process reload keeps it, so CLI differential is not equivalent")


CASES = [
    (214, "exposes codemode-only MCP tools through codemode and hides them from the model", "codemode_full"),
    (269, "keeps codemode-only MCP tools callable across tree navigation", "tree_navigation"),
    (289, "routes tools whose names differ only in - and _ (reverse: false)", "dash_reverse"),
    (289, "routes tools whose names differ only in - and _ (reverse: true)", "dash_reverse"),
    (307, "rejects direct model calls to codemode-only MCP tools", "reject_direct"),
    (324, "declares directly exposed MCP tools to the model", "direct_declare"),
    (343, "withdraws and restores direct MCP tools the server changes", "withdraw_direct"),
    (343, "withdraws and restores codemode MCP tools the server changes", "withdraw_codemode"),
    (372, "lists and reads resources with Codex's resource tools", "resources"),
    (414, "makes the resource tools callable from codemode for codemode servers", "resources_codemode"),
    (440, "applies per-tool exposure overrides", "override"),
    (453, "describes the server with its configured description and returns its instructions to scripts", "describe"),
    (494, "lists servers by the first line of their instructions without a configured description", "instructions"),
    (505, "does not activate codemode when autoEnableCodemode is false", "auto_false"),
    (517, "treats codemode MCP tools as reachable through an active tool_search", "reachable"),
    (536, "reaches deferred MCP tools through codemode when tool_search is not available", "deferred_codemode"),
    (549, "warns when deferred MCP tools have neither tool_search nor codemode", "warn_neither"),
    (560, "does not activate another extension's tool named codemode", "other_codemode"),
    (617, "does not hold the first prompt for codemode servers that are still connecting", "slow_never"),
    (629, "keeps the codemode description unchanged when the server connects", "slow_description"),
    (638, "lists a server before it connects and appends its summary with the next prompt", "slow_section"),
    (660, "waits for servers with direct tools before listing the servers", "slow_direct_section"),
    (672, "leaves servers with only direct tools out of the servers section", "slow_direct_only"),
    (681, "waits for the servers a codemode script names", "slow_script"),
    (703, "waits for servers whose script identifiers differ from their names", "slow_alias"),
    (724, "does not wait for servers a codemode script does not name", "slow_no_script"),
    (736, "waits for servers before tool_search searches", "slow_toolsearch"),
    (751, "holds the first prompt for servers with direct tools", "slow_direct_hold"),
    (760, "holds the first prompt for servers with direct tools only up to startupWaitMs", "startup_wait"),
    (771, "does not let codemode call itself or inactive direct tools", "self_inactive"),
    (780, "finds tools from scripts with searchTools() and describeTool()", "search_tools"),
    (822, "activates tool_search for deferred MCP tools and keeps loaded tools declared on the branch", "branch"),
    (866, "finds nothing to load when every matching tool is already declared", "no_match"),
    (909, "connects servers registered while extensions load", "ext_server"),
    (920, "connects and disconnects servers registered during the session", "late_server"),
    (939, "prefers the mcp.json server over a registered my-docs", "config_prefer"),
    (939, "prefers the mcp.json server over a registered my_docs", "config_prefer"),
    (956, "rejects names another extension registered", "reject_names"),
    (982, "reports registered servers when no extension connects them", "orphan"),
    (1053, "declares tools tool_search loaded again on resume once their server connects", "resume"),
    (1073, "drops restored tools when an extension sets the loadout before they register", "loadout"),
    (1073, "keeps restored tools when an extension sets the loadout before they register", "loadout"),
    (1095, "does not activate restored tools that register after the next prompt starts", "late_restore"),
    (1110, "declares tools tool_search loaded again after /reload", "reload"),
]


def main():
    global PI, RUST
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=pathlib.Path, required=True)
    parser.add_argument("--suite", required=True)
    parser.add_argument("--pi", type=pathlib.Path, required=True)
    parser.add_argument("--rust", type=pathlib.Path, required=True)
    parser.add_argument("--output", type=pathlib.Path, help="write an updated report to this path")
    args = parser.parse_args()
    PI, RUST = str(args.pi.resolve()), str(args.rust.resolve())
    began = time.monotonic()
    upstream = args.upstream.resolve(strict=True)
    suite = (upstream / args.suite).resolve(strict=True)
    assert suite == upstream / SUITE
    assert subprocess.check_output(["git","-C",upstream,"rev-parse","HEAD"],text=True).strip() == PIN
    subprocess.run(["git","-C",upstream,"diff","--exit-code",PIN,"--",SUITE],check=True)
    with tempfile.TemporaryDirectory(prefix="pi-mcp-vitest-") as directory:
        output = pathlib.Path(directory) / "oracle.json"
        subprocess.run(["node",upstream/"node_modules/vitest/vitest.mjs","run","test/suite/agent-session-mcp.test.ts",
                        "--reporter=json","--outputFile",output],cwd=upstream/"packages/coding-agent",check=True)
        oracle = json.loads(output.read_text())
        assert len(oracle["testResults"]) == 1 and pathlib.Path(oracle["testResults"][0]["name"]).resolve() == suite
        assert sorted(e["title"] for e in oracle["testResults"][0]["assertionResults"]) == sorted(c[1] for c in CASES)
        assert oracle["numPassedTests"] == len(CASES) == 44 and not oracle["numPendingTests"] and not oracle["numTodoTests"]
    subprocess.run([sys.executable,HERE/"mcp-unhandled.py",PI,RUST],check=True)
    check_script_catalog()
    check_startup_declarations()
    check_resumed_declarations()
    rows, results = [], {}
    pending = {
        "ext_server":"The upstream case also observes the registered server scope through the MCP connection callback.",
        "late_server":"Reachability changes on unregister, but connection callbacks and active tools require separate checks.",
        "withdraw_direct":"The prompt-boundary observations do not establish immediate withdrawal and restoration after each notification.",
        "config_prefer":"Wire calls select the configured server. The upstream case additionally asserts the complete connection callback list.",
    }
    for line, title, key in CASES:
        if key not in results:
            started = time.monotonic()
            results[key] = CHECKS[key]()
            results[key] += (round(time.monotonic() - started, 3),)
        status, evidence, seconds = results[key]
        if key in pending and status == "verified":
            status, evidence = "blocked", pending[key]
        rows.append({"line": line, "title": title, "status": status,
                     "evidence": evidence, "seconds": seconds})
    summary = {status: sum(row["status"] == status for row in rows)
               for status in ("verified", "divergent", "blocked")}
    for row in rows:
        if row["status"] == "verified":
            continue
        if row["evidence"].startswith(("src/", "tests/")):
            row["reason"] = row["evidence"]
        else:
            row["reason"] = row.pop("evidence")
            row["evidence"] = "tests/reference/agent-session-mcp-suite.py::CHECKS"
    generated_lines = {289, 343, 939, 1073}
    literal = [row for row in rows if row["line"] not in generated_lines]
    generated = [dict(row, fullName=f"AgentSession MCP integration {row['title']}")
                 for row in rows if row["line"] in generated_lines]
    report = {"suite": SUITE, "pin": PIN,
              "oracle": {"command": "vitest run test/suite/agent-session-mcp.test.ts --reporter=json",
                         "passed": 44, "failed": 0, "skipped": 0, "todo": 0},
              "argv": ["{python}", "tests/reference/agent-session-mcp-suite.py",
                       "--upstream", "{upstream}", "--suite", "{suite}",
                       "--pi", "{pi}", "--rust", "{rust}"],
              "command": "{python} tests/reference/agent-session-mcp-suite.py --upstream {upstream} --suite {suite} --pi {pi} --rust {rust}",
              "seconds": round(time.monotonic() - began, 3), "summary": summary,
              "literal_count": len(literal), "generated_count": len(generated),
              "cases": literal, "generated_cases": generated}
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({"summary": summary, "seconds": report["seconds"],
                      "report": str(args.output)}, indent=2))
    if args.output:
        return 0
    recorded = json.loads(REPORT.read_text())
    actual = {(row["line"],row["title"]): row["status"] for row in rows}
    failed = [row["title"] for row in recorded["cases"] + recorded["generated_cases"]
              if row["status"] == "verified" and actual.get((row["line"],row["title"])) != "verified"]
    if failed:
        print("Previously verified cases failed:", failed)
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())

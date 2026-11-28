#!/usr/bin/env python3
"""Compare live catalog publication when an extension replaces or withdraws a server.

Usage: python3 tests/reference/mcp-replacement-publication.py PI_BINARY RUST_BINARY [CASE]
Both binary paths must be absolute. Without CASE every case runs.

Upstream keeps one catalog entry per server name and republishes it at the
connection boundary: `extensions/mcp/index.ts` hides the tools of a replaced
server, closes its connection, starts the replacement, and re-registers the tools
the new connection lists. A withdrawn server is removed from the registry the
same way and its tools stay `hidden`. Both halves of that handshake are timing
dependent, so this comparison pins them:

* the replacement's `initialize` is gated on a file until the case releases it,
  which makes "registered but still connecting" a stable observation, and
* every observation is taken at a prompt boundary, or inside an `agent_end` hook
  that waits for the catalog to publish the replacement (bounded), so
  "connection completed" is stable too.

Cases cover the stdio and HTTP transports, an extension-registered server with
resources, a `hidden` exposure, the completed handshake, and withdrawal.
Assertions are made on the recorded `getAllTools()` result, on the tool names
declared to the provider, and on real `tools/call` replies from the replacement.
"""
import importlib.util
import json
import pathlib
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "agent_session_mcp_suite", HERE / "agent-session-mcp-suite.py")
suite = importlib.util.module_from_spec(spec)
spec.loader.exec_module(suite)

SEARCH, FAIL, SHOT, FEED = ("mcp__docs__search", "mcp__docs__fail",
                            "mcp__docs__shot", "mcp__docs__feed")
OLD_TOOLS = [SEARCH, FAIL, SHOT]
NEW_TOOLS = [SEARCH, FEED]
RESOURCE_HELPERS = {"list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource"}

OBSERVE = suite.plugin("replace_observe.mjs", """
import {appendFileSync, readFileSync, writeFileSync} from "node:fs";
import {setTimeout as sleep} from "node:timers/promises";
export default function extension(pi) {
    const target = process.env.OBSERVE_TARGET;
    const turn = Number(process.env.OBSERVE_TURN ?? -1);
    const gateFile = process.env.OBSERVE_GATE;
    const readGate = () => {
        try { return readFileSync(gateFile, "utf8").trim(); } catch { return "missing"; }
    };
    const dump = (label, extra) => {
        appendFileSync(process.env.MCP_OBSERVE, JSON.stringify(Object.assign({
            label,
            active: pi.getActiveTools(),
            ...(gateFile ? {gated: readGate()} : {}),
            tools: pi.getAllTools()
                .filter((tool) => tool.name.startsWith("mcp__docs__")
                    || tool.name.includes("mcp_resource"))
                .map((tool) => ({
                    name: tool.name,
                    exposure: tool.exposure,
                    description: tool.namespace ? tool.namespace.description : undefined,
                })),
        }, extra)) + "\\n");
    };
    let ends = 0;
    pi.on("session_start", () => dump("session_start", {turn: -1}));
    pi.on("before_agent_start", () => dump("before_agent_start", {turn: ends}));
    pi.on("agent_end", async () => {
        dump("agent_end", {turn: ends});
        const index = ends++;
        if (process.env.OBSERVE_RELEASE_TURN && index === Number(process.env.OBSERVE_RELEASE_TURN)) {
            writeFileSync(process.env.OBSERVE_GATE, "release");
        }
        if (!target || index !== turn) return;
        const started = Date.now();
        const deadline = started + Number(process.env.OBSERVE_TIMEOUT ?? 5000);
        const has = () => pi.getAllTools().some((tool) => tool.name === target);
        while (!has()) {
            if (Date.now() >= deadline) break;
            await sleep(10);
        }
        dump("agent_end_wait", {turn: index, target, found: has(), waitedMs: Date.now() - started});
    });
}
""")

# One command surface for both transports. `hold` re-registers the server with a
# replacement whose handshake is gated, `release` opens that gate, and `unreg`
# withdraws the server. The replacement adds `feed` and drops `fail` and `shot`,
# so a published replacement is visible by name and not only by timing.
REGISTER = suite.plugin("replace_register.mjs", """
import {readFileSync, writeFileSync} from "node:fs";
export default function extension(pi) {
    const mode = process.env.REPLACE_TRANSPORT;
    const shared = (revision) => ({
        exposure: process.env["REPLACE_" + revision + "_EXPOSURE"]
            ?? process.env.REPLACE_EXPOSURE,
        ...(process.env["REPLACE_" + revision + "_TOOL_EXPOSURE"]
            ? {toolExposure: JSON.parse(process.env["REPLACE_" + revision + "_TOOL_EXPOSURE"])}
            : {}),
    });
    const old = mode === "http"
        ? {url: process.env.REPLACE_URL + "/old", description: "old docs", ...shared("OLD")}
        : {command: process.env.PLUGIN_PY, args: [process.env.PLUGIN_FIXTURE], ...shared("OLD"),
           description: "old docs",
           env: {FIXTURE_MODE: "direct", FIXTURE_ONLY: "search,fail,shot",
                 FIXTURE_CALLS: process.env.REPLACE_CALLS + "-old",
                 FIXTURE_RESOURCES: process.env.REPLACE_RESOURCES}};
    const replaced = (gate) => mode === "http"
        ? {url: process.env.REPLACE_URL + "/new", description: "new docs", ...shared("NEW")}
        : {command: process.env.PLUGIN_PY, args: [process.env.PLUGIN_FIXTURE], ...shared("NEW"),
           description: "new docs",
           env: {FIXTURE_MODE: "direct", FIXTURE_ONLY: "search,feed",
                 FIXTURE_NAME: "new", FIXTURE_INIT_GATE: gate,
                 FIXTURE_CALLS: process.env.REPLACE_CALLS + "-new",
                 FIXTURE_RESOURCES: process.env.REPLACE_RESOURCES}};
    pi.on("session_start", () => pi.registerMcpServer("docs", old));
    pi.registerCommand("hold", {handler: async () => {
        // A case that starts with an open gate keeps it open: the registration
        // is then just a re-registration, not a gated handshake.
        if (readFileSync(process.env.REPLACE_GATE, "utf8").trim() !== "release")
            writeFileSync(process.env.REPLACE_GATE, "hold");
        pi.registerMcpServer("docs", replaced(process.env.REPLACE_GATE));
    }});
    pi.registerCommand("release", {handler: async () => {
        writeFileSync(process.env.REPLACE_GATE, "release");
    }});
    pi.registerCommand("unreg", {handler: async () => pi.unregisterMcpServer("docs")});
}
""")


class HttpFixture:
    """Minimal MCP server over HTTP with a gated initialize and two catalog revisions."""

    def __init__(self, root, gate):
        self.gate = gate
        self.calls = root / "http-calls"
        self.initialized = 0
        fixture = self

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                reply = fixture.answer(self.path, body)
                if reply is None:
                    self.send_response(202)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                payload = json.dumps({"jsonrpc": "2.0", "id": body.get("id"),
                                      "result": reply}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)

            def log_message(self, *_):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    @property
    def url(self):
        return f"http://127.0.0.1:{self.server.server_port}"

    def answer(self, path, body):
        method = body.get("method")
        if method == "initialize":
            deadline = time.monotonic() + 30
            while path == "/new" and self.gate.read_text().strip() != "release":
                if time.monotonic() >= deadline:
                    break
                time.sleep(0.01)
            self.initialized += 1
            return {"protocolVersion": "2025-06-18",
                    "capabilities": {"tools": {}, "resources": {}},
                    "serverInfo": {"name": "http-docs", "version": "1"}}
        if body.get("id") is None:
            return None
        if method == "tools/list":
            names = ("search", "feed") if path == "/new" else ("search", "fail", "shot")
            return {"tools": [{"name": name, "description": f"{name} over http",
                               "inputSchema": {"type": "object", "properties": {}}}
                              for name in names]}
        if method == "resources/templates/list":
            return {"resourceTemplates": []}
        if method == "resources/list":
            revision = "new" if path == "/new" else "old"
            return {"resources": [{"uri": f"docs://{revision}/intro", "name": "intro",
                                   "mimeType": "text/markdown"}]}
        if method == "resources/read":
            return {"contents": [{"uri": body["params"]["uri"], "text": "http doc body"}]}
        if method == "tools/call":
            arguments = body["params"].get("arguments") or {}
            with self.calls.open("a") as log:
                log.write(f"{path}:{body['params']['name']}:"
                          f"{json.dumps(arguments, sort_keys=True)}\n")
            return {"content": [{"type": "text",
                                 "text": f"{path}:{body['params']['name']}"}]}
        return {}

    def close(self):
        self.gate.write_text("release")
        self.server.shutdown()
        self.server.server_close()


def catalog(entry):
    """(name, exposure, namespace description) triples, sorted by name."""
    if entry is None:
        return []
    return sorted((tool["name"], tool["exposure"], tool.get("description"))
                  for tool in entry["tools"] if tool["name"].startswith("mcp__"))


def entries(observed, label):
    return [entry for entry in observed["observed"] if entry["label"] == label]


def at(observed, label, turn=None):
    found = [entry for entry in entries(observed, label)
             if turn is None or entry.get("turn") == turn]
    return found[-1] if found else None


def catalog_at(observed, label, turn=None):
    return catalog(at(observed, label, turn))


def direct(entries):
    return [entry for entry in entries if entry[1] != "hidden"]


def direct_at(observed, label, turn=None):
    return direct(catalog_at(observed, label, turn))


def reply(results, cid):
    return next((row for row in results if row["id"] == cid), None)


def run_case(binary, *, transport, prompts, requests, exposure="direct", resources=False,
             old_exposure=None, new_exposure=None, old_tool_exposure=None,
             new_tool_exposure=None, target=None, turn=-1, release_at=None, timeout=30,
             wait_timeout=5000, open_gate=False):
    root = pathlib.Path(tempfile.mkdtemp(prefix="replace-"))
    gate = root / "gate"
    gate.write_text("release" if open_gate else "hold")
    http = HttpFixture(root, gate) if transport == "http" else None
    env = {"PLUGIN_PY": sys.executable, "PLUGIN_FIXTURE": str(suite.FIXTURE),
           "REPLACE_TRANSPORT": transport, "REPLACE_URL": http.url if http else "",
           "REPLACE_GATE": str(gate), "REPLACE_CALLS": str(root / "calls"),
           "REPLACE_EXPOSURE": exposure, "REPLACE_RESOURCES": "1" if resources else "",
           "REPLACE_OLD_EXPOSURE": old_exposure or exposure,
           "REPLACE_NEW_EXPOSURE": new_exposure or exposure,
           "REPLACE_OLD_TOOL_EXPOSURE": json.dumps(old_tool_exposure) if old_tool_exposure else "",
           "REPLACE_NEW_TOOL_EXPOSURE": json.dumps(new_tool_exposure) if new_tool_exposure else "",
           "OBSERVE_TARGET": target or "", "OBSERVE_TURN": str(turn),
           "OBSERVE_GATE": str(gate), "OBSERVE_TIMEOUT": str(wait_timeout)}
    if release_at is not None:
        env["OBSERVE_RELEASE_TURN"] = str(release_at)
    scenario = suite.scenario(
        "replace", "direct", configured=False, settings={"defaultTools": []},
        extensions=(OBSERVE, REGISTER), env_extra=env, prompts=prompts,
        requests=requests, timeout=timeout)
    try:
        observed = suite.run(binary, scenario)
    finally:
        if http:
            http.close()
    calls = {}
    for name in ("old", "new"):
        path = root / f"calls-{name}"
        calls[name] = path.read_text().splitlines() if path.exists() else []
    http_calls = (root / "http-calls").read_text().splitlines() \
        if (root / "http-calls").exists() else []
    return {"observed": observed, "calls": calls, "http_calls": http_calls,
            "gate": gate.read_text().strip(), "root": root}


def description(_transport, revision):
    """The namespace description the case configures for a catalog revision."""
    return f"{revision} docs"


def pending_case(pi_bin, rust_bin, transport):
    """Registered but still connecting: the old tools are withheld, nothing new is published."""
    prompts = ("one", "/hold", "two", "three")
    requests = ((), (), (), ())
    # The replacement initialize stays gated for every observation and is released
    # only at the last agent_end, so the gated child can answer the shutdown.
    states = [run_case(binary, transport=transport, prompts=prompts, requests=requests,
                       release_at=2, timeout=25) for binary in (pi_bin, rust_bin)]
    expected = sorted((name, "hidden", description(transport, "old")) for name in OLD_TOOLS)

    def matches(state):
        observed = state["observed"]
        return (
            observed["exited"]
            and at(observed, "before_agent_start", 1)["gated"] == "hold"
            and at(observed, "agent_end", 0)["gated"] == "hold"
            and state["gate"] == "release"
            and catalog_at(observed, "agent_end", 0) ==
                sorted((name, "direct", description(transport, "old")) for name in OLD_TOOLS)
            and catalog_at(observed, "before_agent_start", 1) == expected
            and at(observed, "before_agent_start", 1)["active"] == []
            and all(not entry["active"] for entry in entries(observed, "agent_end")
                    if entry.get("turn", -1) >= 1)
            and not any(name == FEED for name in suite.tool_names(observed["observed"]))
        )

    ok = matches(states[0]) and matches(states[1])
    detail = {"pi": catalog_at(states[0]["observed"], "before_agent_start", 1),
              "rust": catalog_at(states[1]["observed"], "before_agent_start", 1),
              "gate": [state["gate"] for state in states]}
    return ok, ("an extension re-registers the server while its replacement initialize is gated; "
                "the old tools stay registered but hidden and no replacement tool is published"), detail


def completed_case(pi_bin, rust_bin, transport):
    """The replacement connects: its tools replace the old ones and serve the call."""
    # The gated handshake is released inside the waiting hook over stdio, where
    # the pipes make that deterministic. The HTTP client abandons a handshake it
    # cannot finish quickly, so the HTTP case starts with an open gate and only
    # the observation stays inside the hook.
    in_hook = transport == "stdio"
    prompts = ("one", "/hold", "two", "/release", "three", "call", "four")
    requests = ((), (), (), (("feed", FEED, {"topic": "after"}),
                             ("fail", FAIL, {})), ())
    states = [run_case(binary, transport=transport, prompts=prompts, requests=requests,
                       target=FEED, turn=2, timeout=40,
                       open_gate=not in_hook)
              for binary in (pi_bin, rust_bin)]
    expected = sorted([(SEARCH, "direct", description(transport, "new")),
                       (FEED, "direct", description(transport, "new")),
                       (FAIL, "hidden", description(transport, "old")),
                       (SHOT, "hidden", description(transport, "old"))])
    served = "feed:after" if transport == "stdio" else "/new:feed"
    arguments = {"topic": "after"}
    logged = ([f'feed:{json.dumps(arguments, separators=(",", ":"))}']
              if transport == "stdio" else [f'/new:feed:{json.dumps(arguments)}'])

    def matches(state):
        observed = state["observed"]
        settled = at(observed, "before_agent_start", 3)
        waited = at(observed, "agent_end_wait", 2)
        feed, fail = reply(observed["results"], "feed"), reply(observed["results"], "fail")
        calls = list(state["calls"]["old"]) + list(state["calls"]["new"]) \
            if transport == "stdio" else list(state["http_calls"])
        return (
            observed["exited"]
            and waited is not None and waited["found"] is True and waited["waitedMs"] < 5000
            # The observation may catch the transitional catalog of a just
            # replaced server, but the boundary after it must have settled.
            and direct_at(observed, "agent_end_wait", 2) == direct(expected)
            and catalog_at(observed, "before_agent_start", 3) == expected
            and feed is not None and feed["error"] is False and suite.text(feed) == served
            and fail is not None and fail["error"] is True
            and "not found" in suite.text(fail)
            and any({name for name in names if name.startswith("mcp__docs__")} == set(NEW_TOOLS)
                    for names in observed["declared"])
            and calls == logged
        )

    ok = matches(states[0]) and matches(states[1])
    detail = {
        "pi": {"catalog": catalog_at(states[0]["observed"], "agent_end_wait", 2),
               "calls": states[0]["calls"] or states[0]["http_calls"],
               "results": [row for row in states[0]["observed"]["results"]
                           if row["id"] in ("feed", "fail")]},
        "rust": {"catalog": catalog_at(states[1]["observed"], "agent_end_wait", 2),
                 "calls": states[1]["calls"] or states[1]["http_calls"],
                 "results": [row for row in states[1]["observed"]["results"]
                             if row["id"] in ("feed", "fail")]},
    }
    return ok, ("the gated replacement handshake completes, `feed` replaces the withdrawn names "
                "and serves the call, while the stale names stay registered and hidden"), detail


def withdraw_case(pi_bin, rust_bin, transport):
    """`unregisterMcpServer` withdraws the catalog and nothing resurrects it."""
    in_hook = transport == "stdio"
    prompts = ("one", "/hold", "two", "/release", "three", "/unreg", "four", "call", "five")
    requests = ((), (), (), (), (("feed", FEED, {"topic": "withdrawn"}),), ())
    states = [run_case(binary, transport=transport, prompts=prompts, requests=requests,
                       target=FEED, turn=2, timeout=40,
                       open_gate=not in_hook)
              for binary in (pi_bin, rust_bin)]
    published = sorted([(SEARCH, "direct", description(transport, "new")),
                        (FEED, "direct", description(transport, "new")),
                        (FAIL, "hidden", description(transport, "old")),
                        (SHOT, "hidden", description(transport, "old"))])
    retained = sorted([(SEARCH, "hidden", description(transport, "new")),
                       (FEED, "hidden", description(transport, "new")),
                       (FAIL, "hidden", description(transport, "old")),
                       (SHOT, "hidden", description(transport, "old"))])
    observed_turn, withdrawn_turn = 2, 3

    def matches(state):
        observed = state["observed"]
        call = reply(observed["results"], "feed")
        waited = at(observed, "agent_end_wait", observed_turn)
        withdrawn = catalog_at(observed, "before_agent_start", withdrawn_turn)
        return (
            observed["exited"]
            and state["gate"] == "release"
            and waited is not None and waited["found"] is True and waited["waitedMs"] < 5000
            and catalog_at(observed, "agent_end_wait", observed_turn) == published
            # The withdrawn catalog keeps the last definition of every name:
            # the replacement's description for its tools and the old
            # description for the names it dropped.
            and withdrawn == retained
            and all(not entry["active"] for entry in entries(observed, "before_agent_start")
                    if entry.get("turn", -1) >= withdrawn_turn)
            and call is not None and call["error"] is True
            and "not found" in suite.text(call)
            and not any(state["calls"].values())
            and state["http_calls"] == []
        )

    ok = matches(states[0]) and matches(states[1])
    detail = {
        "pi": {"published": catalog_at(states[0]["observed"], "agent_end_wait", observed_turn),
               "withdrawn": catalog_at(states[0]["observed"], "before_agent_start", withdrawn_turn),
               "results": [row for row in states[0]["observed"]["results"] if row["id"] == "feed"]},
        "rust": {"published": catalog_at(states[1]["observed"], "agent_end_wait", observed_turn),
                 "withdrawn": catalog_at(states[1]["observed"], "before_agent_start", withdrawn_turn),
                 "results": [row for row in states[1]["observed"]["results"] if row["id"] == "feed"]},
    }
    return ok, ("the server is withdrawn after its replacement was published; every name is hidden, "
                "the call is rejected and neither process is asked to run anything"), detail


def resources_case(pi_bin, rust_bin):
    """Resource helpers follow the replacement: the listing comes from the new server."""
    prompts = ("one", "/hold", "two", "/release", "three", "resources", "four")
    requests = ((), (), (), (), (("resources", "list_mcp_resources", {}),), ())
    states = [run_case(binary, transport="http", prompts=prompts, requests=requests,
                       resources=True, target=FEED, turn=2, timeout=40, open_gate=True)
              for binary in (pi_bin, rust_bin)]

    def matches(state):
        observed = state["observed"]
        waited = at(observed, "agent_end_wait", 2)
        pending = at(observed, "before_agent_start", 1)
        final = set(suite.tool_names(observed["observed"]))
        listing = reply(observed["results"], "resources")
        return (
            observed["exited"]
            and waited is not None and waited["found"] is True and waited["waitedMs"] < 5000
            and pending is not None
            and RESOURCE_HELPERS <= {tool["name"] for tool in pending["tools"]}
            and not any(tool["name"] == FEED for tool in pending["tools"])
            and RESOURCE_HELPERS <= final and FEED in final
            and listing is not None and listing["error"] is False
            and "docs://new/intro" in suite.text(listing)
        )

    ok = matches(states[0]) and matches(states[1])
    detail = {
        "pi": {"tools": suite.tool_names(states[0]["observed"]["observed"]),
               "listing": [row for row in states[0]["observed"]["results"] if row["id"] == "resources"]},
        "rust": {"tools": suite.tool_names(states[1]["observed"]["observed"]),
                 "listing": [row for row in states[1]["observed"]["results"] if row["id"] == "resources"]},
    }
    return ok, ("an extension HTTP server with resources keeps the helpers published across the "
                "replacement, and `list_mcp_resources` is served by the new server"), detail


def hidden_case(pi_bin, rust_bin):
    """A `hidden` extension server registers only hidden entries and no helper."""
    prompts = ("one", "two", "three")
    requests = ((), (), ())
    states = [run_case(binary, transport="stdio", prompts=prompts, requests=requests,
                       exposure="hidden", resources=True, target=SEARCH, turn=1, timeout=40,
                       wait_timeout=1500)
              for binary in (pi_bin, rust_bin)]
    expected = sorted((name, "hidden", description("stdio", "old")) for name in OLD_TOOLS)

    def matches(state):
        observed = state["observed"]
        waited = at(observed, "agent_end_wait", 1)
        return (
            observed["exited"]
            and waited is not None and waited["found"] is True
            and catalog(waited) == expected
            and not RESOURCE_HELPERS & {tool["name"] for tool in waited["tools"]}
            # Once the hidden connection has completed, the next prompt
            # boundary must expose the same hidden catalog in both binaries.
            and catalog_at(observed, "before_agent_start", 2) == expected
            and not any(entry["active"] for entry in entries(observed, "before_agent_start"))
            and all(not declared for declared in observed["declared"])
        )

    ok = matches(states[0]) and matches(states[1])
    detail = {"pi": {"waited": catalog(at(states[0]["observed"], "agent_end_wait", 1)),
                     "settled": catalog_at(states[0]["observed"], "before_agent_start", 2)},
              "rust": {"waited": catalog(at(states[1]["observed"], "agent_end_wait", 1)),
                       "settled": catalog_at(states[1]["observed"], "before_agent_start", 2)}}
    return ok, ("a hidden extension server is registered as hidden entries in both binaries "
                "once its connection completes, with no resource helper and no declaration"), detail


def visibility_case(pi_bin, rust_bin, *, old_exposure, new_exposure, old_overrides,
                    new_overrides, old_expected, final_expected, visible, blocked,
                    served, logged):
    """A server changes exposure while per-tool overrides keep their own visibility."""
    prompts = ("one", "/hold", "two", "call", "three")
    requests = ((), (), (("feed", FEED, {"topic": served}),
                         ("search", SEARCH, {"query": "visible"})), ())
    states = [run_case(binary, transport="stdio", prompts=prompts, requests=requests,
                       old_exposure=old_exposure, new_exposure=new_exposure,
                       old_tool_exposure=old_overrides, new_tool_exposure=new_overrides,
                       target=FEED, turn=1, timeout=40, open_gate=True)
              for binary in (pi_bin, rust_bin)]

    def docs_tools(observed, request):
        return {name for name in observed["declared"][request]
                if name.startswith("mcp__docs__")}

    def matches(state):
        observed = state["observed"]
        waited = at(observed, "agent_end_wait", 1)
        final = at(observed, "before_agent_start", 2)
        feed, search = reply(observed["results"], "feed"), reply(observed["results"], "search")
        calls = state["calls"]
        if visible == FEED:
            good, bad, good_text = feed, search, f"feed:{served}"
        else:
            good, bad, good_text = search, feed, "visible guide\nvisible faq"
        return (
            observed["exited"]
            and catalog_at(observed, "agent_end", 0) == old_expected
            and waited is not None and waited["found"] is True and waited["waitedMs"] < 5000
            and final is not None and catalog_at(observed, "before_agent_start", 2) == final_expected
            and final["active"] == [visible]
            and docs_tools(observed, 2) == {visible}
            and good is not None and good["error"] is False and suite.text(good) == good_text
            and bad is not None and bad["error"] is True and "not found" in suite.text(bad)
            and calls["old"] == [] and calls["new"] == logged
            and state["http_calls"] == []
        )

    ok = matches(states[0]) and matches(states[1])
    detail = {
        "pi": {"old": catalog_at(states[0]["observed"], "agent_end", 0),
               "final": catalog_at(states[0]["observed"], "before_agent_start", 2),
               "calls": states[0]["calls"]},
        "rust": {"old": catalog_at(states[1]["observed"], "agent_end", 0),
                 "final": catalog_at(states[1]["observed"], "before_agent_start", 2),
                 "calls": states[1]["calls"]},
    }
    return ok, (f"a {old_exposure} server with per-tool overrides becomes {new_exposure}; "
                f"`{visible}` stays callable, `{blocked}` is hidden and rejected"), detail


def hidden_to_visible_case(pi_bin, rust_bin):
    old = sorted([(SEARCH, "direct", description("stdio", "old")),
                  (FAIL, "hidden", description("stdio", "old")),
                  (SHOT, "hidden", description("stdio", "old"))])
    final = sorted([(SEARCH, "direct", description("stdio", "new")),
                    (FEED, "hidden", description("stdio", "new")),
                    (FAIL, "hidden", description("stdio", "old")),
                    (SHOT, "hidden", description("stdio", "old"))])
    return visibility_case(
        pi_bin, rust_bin, old_exposure="hidden", new_exposure="direct",
        old_overrides={"search": "direct"}, new_overrides={"feed": "hidden"},
        old_expected=old, final_expected=final, visible=SEARCH, blocked=FEED,
        served="visible", logged=['search:{"query":"visible"}'])


def visible_to_hidden_case(pi_bin, rust_bin):
    old = sorted([(SEARCH, "hidden", description("stdio", "old")),
                  (FAIL, "direct", description("stdio", "old")),
                  (SHOT, "direct", description("stdio", "old"))])
    final = sorted([(SEARCH, "hidden", description("stdio", "new")),
                    (FEED, "direct", description("stdio", "new")),
                    (FAIL, "hidden", description("stdio", "old")),
                    (SHOT, "hidden", description("stdio", "old"))])
    return visibility_case(
        pi_bin, rust_bin, old_exposure="direct", new_exposure="hidden",
        old_overrides={"search": "hidden"}, new_overrides={"feed": "direct"},
        old_expected=old, final_expected=final, visible=FEED, blocked=SEARCH,
        served="visible", logged=['feed:{"topic":"visible"}'])

CASES = (
    ("stdio_pending", lambda pi, rust: pending_case(pi, rust, "stdio")),
    ("http_pending", lambda pi, rust: pending_case(pi, rust, "http")),
    ("stdio_completed", lambda pi, rust: completed_case(pi, rust, "stdio")),
    ("http_completed", lambda pi, rust: completed_case(pi, rust, "http")),
    ("stdio_withdraw", lambda pi, rust: withdraw_case(pi, rust, "stdio")),
    ("http_withdraw", lambda pi, rust: withdraw_case(pi, rust, "http")),
    ("resources", resources_case),
    ("hidden", hidden_case),
    ("hidden_to_visible", hidden_to_visible_case),
    ("visible_to_hidden", visible_to_hidden_case),
)


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    pi_bin, rust_bin = sys.argv[1], sys.argv[2]
    only = sys.argv[3] if len(sys.argv) == 4 else None
    names = [name for name, _ in CASES]
    if only and only not in names:
        sys.exit(f"unknown case {only!r}; expected one of {names}")
    failed = []
    for name, case in CASES:
        if only and name != only:
            continue
        begun = time.monotonic()
        ok, evidence, detail = case(pi_bin, rust_bin)
        print(json.dumps({"case": name, "status": "verified" if ok else "divergent",
                          "evidence": evidence, "seconds": round(time.monotonic() - begun, 1),
                          "detail": detail}, indent=2))
        if not ok:
            failed.append(name)
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())

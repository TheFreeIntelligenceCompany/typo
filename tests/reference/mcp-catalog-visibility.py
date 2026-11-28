#!/usr/bin/env python3
"""Compare MCP catalog visibility across live connection boundaries.

Usage: python3 tests/reference/mcp-catalog-visibility.py PI_BINARY RUST_BINARY

The cases hold a gated handshake at `agent_end`, leave an RPC session idle,
reload while a connection is pending, publish resource helpers, keep a hidden
resources server unreachable, and call a newly published tool and resource
helper from `ctx.executeTool()`. The observe extension records the exact
`getAllTools()` result at each boundary.
"""
import importlib.util
import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "agent_session_mcp_suite", HERE / "agent-session-mcp-suite.py")
suite = importlib.util.module_from_spec(spec)
spec.loader.exec_module(suite)

TOOL = "mcp__docs__search"
RESOURCE_TOOL = "list_mcp_resources"
NESTED_PROBE = suite.plugin("nested-early.mjs", """
import {writeFileSync} from "node:fs";
import {setTimeout as sleep} from "node:timers/promises";
export default function extension(pi) {
    pi.registerTool({
        name: "nested_early", label: "Nested early", exposure: "model-only",
        description: "Wait for the early MCP catalog patch, then call the tool.",
        parameters: {type: "object", properties: {}},
        async execute(_id, _args, _signal, _update, ctx) {
            const gate = process.env.MCP_RELEASE_FILE;
            if (gate) writeFileSync(gate, "release");
            const deadline = Date.now() + 5000;
            let found = false;
            while (!found && Date.now() < deadline) {
                found = pi.getAllTools().some((tool) => tool.name === "mcp__docs__search");
                if (!found) await sleep(10);
            }
            const result = found
                ? await ctx.executeTool("mcp__docs__search", {query: "nested-early"})
                : undefined;
            const listing = found
                ? await ctx.executeTool("list_mcp_resources", {})
                : undefined;
            return {content: [{type: "text", text: JSON.stringify({
                found,
                error: result?.isError ?? true,
                content: result?.result?.content ?? [],
                listing: listing?.isError ? undefined : listing?.result?.content,
            })}], details: {}};
        },
    });
}
""")


def wait_entry(observed, label):
    entries = [entry for entry in observed if entry["label"] == label]
    return entries[-1] if entries else None


def dump_entry(observed, label="agent_end"):
    return wait_entry(observed, label)


def hook_case(pi_bin, rust_bin):
    scenario = suite.scenario(
        "live-hook", "codemode", settings={}, init_gate=True, release_file=True,
        wait_tool=TOOL, wait_timeout=3000, instructions="Slow docs.\nMore.",
        prompts=("one", "two"), requests=((), ()), timeout=20)
    pi = suite.run(pi_bin, scenario, save_session=True)
    rust = suite.run(rust_bin, scenario, save_session=True)

    def matches(observed):
        waited = wait_entry(observed["observed"], "agent_end_wait")
        before = dump_entry(observed["observed"])
        saved = observed["saved"]
        sections = [suite.section(system) for system in observed["systems"]]
        return (
            observed["exited"]
            and observed["gated_requests"] == [1]
            and waited is not None and waited["found"] is True and waited["held"] is True
            and waited["waitedMs"] < 3000
            and before is not None and TOOL not in before["tools"]
            and len(sections) == 2
            and "- mcp__docs (codemode)" in sections[0]
            and "Slow docs." not in sections[0]
            and "- mcp__docs (codemode): Slow docs." in sections[1]
            and [message["role"] for message in saved] ==
                ["system", "user", "assistant", "system", "user", "assistant"]
            and saved[3]["sections"] == {"mcp_servers": sections[1]}
            and observed["declared"][0] == observed["declared"][1]
        )

    ok = (matches(pi) and matches(rust)
          and suite.notification_types(pi) == suite.notification_types(rust))
    detail = {
        "pi": {"wait": wait_entry(pi["observed"], "agent_end_wait"),
               "sections": [suite.section(system) for system in pi["systems"]]},
        "rust": {"wait": wait_entry(rust["observed"], "agent_end_wait"),
                 "sections": [suite.section(system) for system in rust["systems"]]},
    }
    return ok, "agent_end hook waits for a gated initialize; catalog is patched before the hook returns, the section patch is appended only with the next prompt", detail


def idle_case(pi_bin, rust_bin):
    scenario = suite.scenario(
        "live-idle", "codemode", settings={}, init_gate=True, release_file=True,
        wait_tool=TOOL, wait_timeout=3000, idle=True, prompts=("one",),
        requests=((),), timeout=12)
    pi = suite.run(pi_bin, scenario, rpc=True)
    rust = suite.run(rust_bin, scenario, rpc=True)

    def matches(observed):
        waited = wait_entry(observed["observed"], "idle_wait")
        before = dump_entry(observed["observed"])
        return (
            observed["exited"] and observed["request_count"] == 1
            and waited is not None and waited["found"] is True and waited["held"] is False
            and waited["waitedMs"] < 3000
            and before is not None and TOOL not in before["tools"]
        )

    ok = matches(pi) and matches(rust)
    detail = {
        "pi": wait_entry(pi["observed"], "idle_wait"),
        "rust": wait_entry(rust["observed"], "idle_wait"),
    }
    return ok, "RPC session is idle after agent_end; the gated initialize completes and the catalog sees the tool before the next prompt", detail


def reload_case(pi_bin, rust_bin):
    scenario = suite.scenario(
        "live-reload", "direct", settings={}, init_gate=True, release_file=True,
        instructions="Slow docs.", prompts=("one", "/rr", "two"),
        requests=((), ()), timeout=20,
        extensions=(suite.OBSERVE, suite.PLUGIN_RELOAD))
    pi = suite.run(pi_bin, scenario)
    rust = suite.run(rust_bin, scenario)

    def matches(observed):
        final = dump_entry(observed["observed"])
        names = [tool["name"] for tool in final["tools"]] if final else []
        docs = [name for name in names if name.startswith("mcp__docs__")]
        starts = [entry for entry in observed["observed"] if entry["label"] == "session_start"]
        return (
            observed["exited"] and len(starts) >= 2
            and docs == [TOOL, "mcp__docs__fail", "mcp__docs__shot"]
            and len(names) == len(set(names))
        )

    ok = matches(pi) and matches(rust)
    detail = {
        "pi": [tool["name"] for tool in dump_entry(pi["observed"])["tools"]],
        "rust": [tool["name"] for tool in dump_entry(rust["observed"])["tools"]],
    }
    return ok, "/reload builds a new catalog in a new host; the old gated connection cannot duplicate or resurrect its tools", detail


def resources_case(pi_bin, rust_bin):
    scenario = suite.scenario(
        "live-resources", "codemode", resources=True, settings={},
        init_gate=True, release_file=True, wait_tool=RESOURCE_TOOL,
        wait_timeout=3000, prompts=("one", "two"), requests=((), ()), timeout=20)
    pi = suite.run(pi_bin, scenario)
    rust = suite.run(rust_bin, scenario)
    helpers = {"list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource"}

    def matches(observed):
        waited = wait_entry(observed["observed"], "agent_end_wait")
        final = dump_entry(observed["observed"])
        names = {tool["name"] for tool in final["tools"]} if final else set()
        return (
            observed["exited"]
            and waited is not None and waited["found"] is True and waited["held"] is True
            and waited["waitedMs"] < 3000
            and helpers <= set(waited["tools"])
            and helpers <= names
        )

    ok = matches(pi) and matches(rust)
    detail = {
        "pi": wait_entry(pi["observed"], "agent_end_wait"),
        "rust": wait_entry(rust["observed"], "agent_end_wait"),
    }
    return ok, "a resources server publishes its helper tools while an agent_end hook holds the completed handshake", detail


def hidden_resources_case(pi_bin, rust_bin):
    scenario = suite.scenario(
        "live-hidden-resources", "hidden", resources=True, settings={},
        init_gate=True, release_file=True, wait_tool=RESOURCE_TOOL,
        wait_timeout=3000, prompts=("one",), requests=((),), timeout=20)
    pi = suite.run(pi_bin, scenario)
    rust = suite.run(rust_bin, scenario)

    def matches(observed):
        waited = wait_entry(observed["observed"], "agent_end_wait")
        before = dump_entry(observed["observed"])
        helpers = {"list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource"}
        return (
            observed["exited"]
            and waited is not None and waited["found"] is False
            and waited["waitedMs"] >= 2000
            and not helpers & set(waited["tools"])
            and before is not None
            and not helpers & set(suite.tool_names(observed["observed"]))
        )

    ok = matches(pi) and matches(rust)
    detail = {
        "pi": wait_entry(pi["observed"], "agent_end_wait"),
        "rust": wait_entry(rust["observed"], "agent_end_wait"),
    }
    return ok, "a hidden resources server never publishes helper tools, even while a completed handshake is waiting", detail


def nested_case(pi_bin, rust_bin):
    scenario = suite.scenario(
        "live-nested", "codemode", resources=True,
        settings={"defaultTools": ["nested_early"]},
        init_gate=True, release_file=True, prompts=("go",),
        requests=((("n", "nested_early", {}),), ()), timeout=20,
        extensions=(suite.OBSERVE, NESTED_PROBE))
    pi = suite.run(pi_bin, scenario)
    rust = suite.run(rust_bin, scenario)

    def matches(observed):
        result = next((row for row in observed["results"] if row["id"] == "n"), None)
        if result is None or result["error"]:
            return False
        body = json.loads(suite.text(result))
        listing_text = "\n".join(
            item.get("text", "") for item in (body["listing"] or []) if item.get("type") == "text")
        listing = json.loads(listing_text)
        return (
            observed["exited"]
            and body["found"] is True and body["error"] is False
            and suite.text(body) == "nested-early guide\nnested-early faq"
            and listing == {"resources": [{"server": "docs", "uri": "docs://intro",
                                            "name": "intro", "mimeType": "text/markdown"}]}
            and observed["calls"] == ['search:{"query":"nested-early"}']
        )

    ok = matches(pi) and matches(rust)
    detail = {
        "pi": [row for row in pi["results"] if row["id"] == "n"],
        "rust": [row for row in rust["results"] if row["id"] == "n"],
    }
    return ok, "an extension tool waits for the early catalog patch, then calls the patched MCP tool and resource helper through ctx.executeTool before any refresh", detail


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pi_bin, rust_bin = sys.argv[1:]
    failed = []
    for name, case in (("hook", hook_case), ("idle", idle_case), ("reload", reload_case),
                       ("resources", resources_case),
                       ("hidden_resources", hidden_resources_case),
                       ("nested", nested_case)):
        ok, evidence, detail = case(pi_bin, rust_bin)
        print(json.dumps({"case": name, "status": "verified" if ok else "divergent",
                          "evidence": evidence, "detail": detail}, indent=2))
        if not ok:
            failed.append(name)
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())

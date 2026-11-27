#!/usr/bin/env python3
"""Compare Pi and Rust prompt-hook resource snapshots, rendered text and wire payloads."""
import argparse
import json
import os
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


EXTENSION = r'''
import {writeFileSync} from "node:fs";
export default pi => {
    pi.registerTool({name:"dynamic_tool", label:"Dynamic", description:"Dynamic",
        parameters:{type:"object",properties:{}}, execute:async () => ({content:[]})});
    pi.on("session_start", () => writeFileSync("AGENTS.md", "changed on disk"));
    pi.on("before_agent_start", e => {
        const o = e.systemPromptOptions;
        const captured = o.contextFiles.find(f => f.path.endsWith("AGENTS.md")).content;
        const pinned = {};
        const originalOptions = structuredClone(o);
        Object.assign(o, {cwd:"/tmp",contextFiles:[],skills:[],selectedTools:[],toolSnippets:{},promptGuidelines:[]});
        pinned.empty = e.systemPrompt.includes("<tools>\n(none)\n");
        pinned.paths = e.systemPrompt.includes("Show file paths clearly");
        pinned.defaultPrefix = e.systemPrompt.startsWith("You are an expert coding assistant operating inside pi");
        pinned.docs = e.systemPrompt.includes("- When reading pi docs or examples, resolve docs/... under Additional docs and examples/... under Examples, not the current working directory")
            && e.systemPrompt.includes("environment variables (docs/environment-variables.md), MCP servers (docs/mcp.md)");
        o.customPrompt = "You are Exact.";
        pinned.customPrefix = e.systemPrompt.startsWith("You are Exact.\n\n<cwd>");
        o.forceSystemPrompt = "exact";
        pinned.forced = e.systemPrompt === "exact";
        o.forceSystemPrompt = undefined;
        o.appendSystemPrompt = "Additional instructions.";
        o.contextFiles = [{path:"/tmp/AGENTS.md",content:"Project instructions."}];
        pinned.sections = e.systemPrompt.includes("<addendum>\nAdditional instructions.\n</addendum>")
            && e.systemPrompt.includes('<project_context>\nProject-specific instructions and guidelines:\n\n<project_instructions path="/tmp/AGENTS.md">')
            && e.systemPrompt.includes("<cwd>\n/tmp\n</cwd>");
        Object.assign(o, {customPrompt:undefined,appendSystemPrompt:"",contextFiles:[],
            selectedTools:["read","bash","edit","write"],toolSnippets:{read:"Read file contents",
            bash:"Execute bash commands",edit:"Make surgical edits",write:"Create or overwrite files"}});
        pinned.defaults = o.selectedTools.every(name => e.systemPrompt.includes("- " + name + ":"));
        o.selectedTools = ["powershell"];
        pinned.powershell = e.systemPrompt.includes("Use PowerShell for file operations");
        o.selectedTools = ["bash","powershell"];
        pinned.bothShells = e.systemPrompt.includes("Use bash or PowerShell for file operations");
        o.selectedTools = ["read","dynamic_tool"];
        o.toolSnippets = {dynamic_tool:"Run dynamic test behavior"};
        pinned.snippet = e.systemPrompt.includes("- dynamic_tool: Run dynamic test behavior");
        o.toolSnippets = {};
        pinned.noSnippet = !e.systemPrompt.includes("dynamic_tool");
        o.promptGuidelines = ["Use dynamic_tool for project summaries."];
        pinned.guideline = e.systemPrompt.includes("- Use dynamic_tool for project summaries.");
        o.promptGuidelines = ["Use dynamic_tool for summaries.", "  Use dynamic_tool for summaries.  ", "   "];
        pinned.trim = e.systemPrompt.split("- Use dynamic_tool for summaries.").length === 2;
        o.skills = [{name:"test-skill",description:"A test skill.",filePath:"/skills/test-skill/SKILL.md",
            baseDir:"/skills/test-skill",disableModelInvocation:false}];
        for (const prefix of [undefined,"Custom system prompt"]) {
            o.customPrompt = prefix;
            o.selectedTools = ["bash"];
            pinned[prefix ? "customBash" : "defaultBash"] = ["<skills>","<available_skills>","<name>test-skill</name>",
                "Use bash to load a skill's file"].every(part => e.systemPrompt.includes(part));
        }
        o.selectedTools = ["write"];
        pinned.noSkills = !e.systemPrompt.includes("<available_skills>");
        Object.assign(o, originalOptions);
        o.customPrompt = "new prefix";
        o.appendSystemPrompt = "new addendum";
        o.cwd = "virtual\\work";
        o.contextFiles = [{path:"virtual/path",content:"new context"}];
        o.skills = [{name:"demo",description:"<escaped>",filePath:"a&b"}];
        o.selectedTools = ["bash"];
        const withResources = e.systemPrompt;
        o.selectedTools = ["edit"];
        o.contextFiles = [];
        writeFileSync("hook.json", JSON.stringify({captured,pinned,withResources,final:e.systemPrompt}));
    });
};
'''


def probe(binary):
    payloads = []

    class Provider(BaseHTTPRequestHandler):
        def do_POST(self):
            payloads.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            data = b'data: {"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *_):
            pass

    with tempfile.TemporaryDirectory() as location, ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        root = Path(location)
        work = root / "work"
        agent = root / "agent"
        work.mkdir()
        agent.mkdir()
        package = root / "package"
        (package / "docs").mkdir(parents=True)
        (package / "examples").mkdir()
        (package / "README.md").write_text("Docs fixture")
        (work / "AGENTS.md").write_text("original on disk")
        (work / "hook.mjs").write_text(EXTENSION)
        (agent / "models.json").write_text(json.dumps({"providers": {"fixture": {
            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1", "api": "openai-completions",
            "apiKey": "fixture", "models": [{"id": "fixture", "name": "Fixture"}],
        }}}))
        env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "TMPDIR", "LANG") if k in os.environ}
        env.update(PI_PACKAGE_DIR=str(package), HOME=location, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
        try:
            run = subprocess.run([binary, "--no-session", "-p", "--provider", "fixture", "--model",
                                  "fixture", "-e", "./hook.mjs", "hello"], cwd=work, env=env,
                                 capture_output=True, text=True, timeout=30)
            assert run.returncode == 0, run.stderr
        finally:
            server.shutdown()
            thread.join()
        result = json.loads((work / "hook.json").read_text())
    assert len(payloads) == 1, payloads
    result["wire"] = payloads[0]["messages"][0]["content"]
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    reference = probe(args.pi.resolve())
    actual = probe(args.rust.resolve())
    assert all(reference["pinned"].values()), reference["pinned"]
    assert reference["captured"] == "original on disk", reference
    assert "Use bash" in reference["withResources"] and "&lt;escaped&gt;" in reference["withResources"], reference
    assert "new context" in reference["withResources"] and "new context" not in reference["final"], reference
    assert reference["final"] == reference["wire"] and "<skills>" not in reference["wire"], reference
    for field, expected in reference.items():
        assert actual[field] == expected, (field, expected, actual[field])
    print("Pi and Rust match on loaded context, hook mutations, skill rendering and the provider system prompt.")

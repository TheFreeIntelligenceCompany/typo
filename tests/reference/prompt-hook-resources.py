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
    pi.on("session_start", () => writeFileSync("AGENTS.md", "changed on disk"));
    pi.on("before_agent_start", e => {
        const o = e.systemPromptOptions;
        const captured = o.contextFiles.find(f => f.path.endsWith("AGENTS.md")).content;
        o.customPrompt = "new prefix";
        o.appendSystemPrompt = "new addendum";
        o.cwd = "virtual\\work";
        o.contextFiles = [{path:"virtual/path",content:"new context"}];
        o.skills = [{name:"demo",description:"<escaped>",filePath:"a&b"}];
        o.selectedTools = ["bash"];
        const withResources = e.systemPrompt;
        o.selectedTools = ["edit"];
        o.contextFiles = [];
        writeFileSync("hook.json", JSON.stringify({captured,withResources,final:e.systemPrompt}));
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
        (work / "AGENTS.md").write_text("original on disk")
        (work / "hook.mjs").write_text(EXTENSION)
        (agent / "models.json").write_text(json.dumps({"providers": {"fixture": {
            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1", "api": "openai-completions",
            "apiKey": "fixture", "models": [{"id": "fixture", "name": "Fixture"}],
        }}}))
        env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "TMPDIR", "LANG") if k in os.environ}
        env.update(HOME=location, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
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
    assert reference["captured"] == "original on disk", reference
    assert "Use bash" in reference["withResources"] and "&lt;escaped&gt;" in reference["withResources"], reference
    assert "new context" in reference["withResources"] and "new context" not in reference["final"], reference
    assert reference["final"] == reference["wire"] and "<skills>" not in reference["wire"], reference
    for field, expected in reference.items():
        assert actual[field] == expected, (field, expected, actual[field])
    print("Pi and Rust match on loaded context, hook mutations, skill rendering and the provider system prompt.")

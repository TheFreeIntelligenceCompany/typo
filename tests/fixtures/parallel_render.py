"""Verify two extension tool renderers can update concurrently in fullscreen."""
import fcntl
import http.server
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time


# The developer's own credentials and settings must not reach this fixture.
# `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below (`resources::agent_dir`) and
# `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped
# rather than pinned. Names are matched by shape, not listed: thirty key-shaped variables
# exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "extension.mjs").write_text('''import fs from "node:fs";
import {Text} from "@earendil-works/pi-tui";
export default pi => {
pi.on("session_start", () => fs.writeFileSync("ready", ""));
pi.registerTool({
 name:"probe", label:"Probe", description:"Test rendering", parameters:{type:"object",properties:{}},
 renderCall(args, theme, ctx) { return new Text("call:"+ctx.toolCallId,0,0); },
 renderResult(result, options) { return new Text((options.isPartial?"partial:":"done:")+result.content[0].text,0,0); },
 async execute(id,args,signal,update) {
   update({content:[{type:"text",text:id}]});
   if (id === "slow") while (!fs.existsSync("release")) await new Promise(r=>setTimeout(r,10));
   return {content:[{type:"text",text:id}],details:{}};
 }
}); };''')
    class Provider(http.server.BaseHTTPRequestHandler):
        requests = 0
        def do_POST(self):
            self.rfile.read(int(self.headers["Content-Length"]))
            Provider.requests += 1
            if Provider.requests == 1:
                calls = [dict(index=i, id=id, type="function", function=dict(name="probe", arguments="{}")) for i, id in enumerate(["slow", "fast"])]
                delta, reason = dict(tool_calls=calls), "tool_calls"
            else:
                delta, reason = dict(content="finished response"), "stop"
            body = ("data: " + json.dumps(dict(choices=[dict(delta=delta, finish_reason=reason)])) + "\n\ndata: [DONE]\n\n").encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        def log_message(self, *_args):
            pass
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    (root / "models.json").write_text(json.dumps({"providers":{"local":{
        "api":"openai-completions", "baseUrl":f"http://127.0.0.1:{server.server_port}/v1", "apiKey":"fixture",
        "models":[{"id":"test", "contextWindow":100000, "maxTokens":1024}]}}}))
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
    proc = subprocess.Popen([sys.argv[1], "--tui-mode", "fullscreen", "--no-session", "--provider", "local", "--model", "test", "-e", str(root / "extension.mjs")],
        cwd=root, env=dict(_inherited(), TERM="xterm-256color", NO_COLOR="1", PI_CODING_AGENT_DIR=tmp,
                           OPENROUTER_API_KEY="fixture", PI_OFFLINE="1", PATH=tmp+os.pathsep+os.environ["PATH"]),
        stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    output = bytearray()
    def wait_for(marker):
        deadline = time.monotonic() + 20
        while marker not in output:
            assert select.select([master], [], [], max(0, deadline-time.monotonic()))[0], (marker, output, proc.poll())
            output.extend(os.read(master, 32768))
    try:
        wait_for(b"\x1b[?2004h")
        deadline = time.monotonic() + 20
        while not (root / "ready").exists():
            assert time.monotonic() < deadline, ("session_start", output, proc.poll())
            if select.select([master], [], [], 0.1)[0]:
                output.extend(os.read(master, 32768))
        os.write(master, b"run tools\r")
        wait_for(b"done:fast")
        wait_for(b"partial:slow")
        assert b"call:slow" in output and b"partial:slow" in output and b"call:fast" in output, output
        (root / "release").touch()
        wait_for(b"done:slow")
        wait_for(b"finished response")
    finally:
        proc.kill()
        proc.wait(timeout=5)
        os.close(master)
        server.shutdown()
        server.server_close()

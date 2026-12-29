#!/usr/bin/env python3
"""Compare RPC abort: pass Pi and Rust binary paths and optionally 'execution' or 'mixed'."""
import http.server
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading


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


def run(binary, execution=False, mixed=False):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        agent = root / "agent"
        agent.mkdir()

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers["Content-Length"]))
                if mixed:
                    calls = [
                        {"index": 0, "id": "a", "type": "function", "function": {
                            "name": "bash", "arguments": json.dumps({"command": "printf ready; sleep 10; touch a-done"})}},
                        {"index": 1, "id": "b", "type": "function", "function": {
                            "name": "probe", "arguments": "{}"}},
                        {"index": 2, "id": "script", "type": "function", "function": {
                            "name": "codemode", "arguments": json.dumps({"code": 'text(await tools.bash({command:"printf nestedready; sleep 10"}));'})}},
                    ]
                    body = ("data: " + json.dumps({"choices": [{"index": 0, "delta": {"tool_calls": calls}, "finish_reason": "tool_calls"}]}) + "\n\ndata: [DONE]\n\n").encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "text/event-stream")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                    return
                calls = [{"index": i, "id": call_id, "type": "function", "function": {
                    "name": "bash", "arguments": json.dumps({"command": ("printf ready; sleep 10; " if execution else "") + "touch " + call_id})
                }} for i, call_id in enumerate(("first", "second"))]
                body = ("data: " + json.dumps({"choices": [{"index": 0, "delta": {"tool_calls": calls}, "finish_reason": "tool_calls"}]}) + "\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        (agent / "models.json").write_text(json.dumps({"providers": {"local": {
            "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1", "apiKey": "fixture",
            "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
        }}}))
        extension = root / "hook.mjs"
        if mixed:
            extension.write_text('''export default pi => {
  pi.registerTool({
    name: "probe", label: "Probe", description: "Mixed abort fixture",
    parameters: {type: "object"},
    async execute(id, args, signal, update) {
      update({content: [{type: "text", text: "waiting"}]});
      await new Promise(resolve => signal.addEventListener("abort", resolve, {once: true}));
      throw Error("probe aborted seen");
    }
  });
};''')
        else:
            extension.write_text('export default pi => {};' if execution else 'export default pi => pi.on("tool_call", async e => { if(e.toolCallId === "first") await new Promise(r => setTimeout(r,700)); });')
        env = dict(_inherited(), HOME=tmp, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
        tool_args = ["--tools", "bash,probe,codemode"] if mixed else []
        process = subprocess.Popen([str(Path(binary).resolve()), "--mode", "rpc", "--no-session", "--provider", "local", "--model", "test", *tool_args, "-e", str(extension)],
            cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        output = queue.Queue()
        def read_frames():
            for line in process.stdout:
                output.put(json.loads(line))
        threading.Thread(target=read_frames, daemon=True).start()
        def send(message):
            process.stdin.write(json.dumps(message) + "\n")
            process.stdin.flush()
        try:
            frames = []
            send({"type": "prompt", "message": "go", "id": "prompt"})
            ready = set()
            while True:
                frame = output.get(timeout=15)
                frames.append(frame)
                if (execution or mixed) and frame.get("type") == "tool_execution_update":
                    content = frame.get("partialResult", {}).get("content") or []
                    marker = content[0].get("text") if content else None
                    if marker in ("ready", "waiting", "nestedready"):
                        ready.add(frame.get("toolCallId"))
                if (mixed and len(ready) == 3) or (execution and len(ready) == 2) or (not execution and not mixed and frame.get("type") == "tool_execution_start"):
                    break
            send({"type": "abort", "id": "abort"})
            acknowledged = ended = False
            while not (acknowledged and ended):
                frame = output.get(timeout=15)
                frames.append(frame)
                acknowledged |= frame.get("id") == "abort" and frame.get("success") is True
                ended |= frame.get("type") == "agent_end"
            if mixed:
                starts = [frame.get("toolCallId") for frame in frames if frame.get("type") == "tool_execution_start"]
                ends = [(frame.get("toolCallId"), frame.get("isError"))
                        for frame in frames if frame.get("type") == "tool_execution_end"]
                end_ids = [call_id for call_id, _ in ends]
                results = [(frame["message"].get("toolCallId"), frame["message"].get("isError"),
                            (frame["message"].get("content") or [{}])[0].get("text", "").splitlines()[0])
                           for frame in frames if frame.get("type") == "message_end" and frame.get("message", {}).get("role") == "toolResult"]
                nested_before_parent = end_ids.index("script/1") < end_ids.index("script")
                return (starts, sorted(ends), nested_before_parent, results), [(root / "a-done").exists()]
            if execution:
                starts = [frame.get("toolCallId") for frame in frames if frame.get("type") == "tool_execution_start"]
                results = [(frame["message"].get("toolCallId"), frame["message"].get("isError"), frame["message"].get("content"))
                           for frame in frames if frame.get("type") == "message_end" and frame.get("message", {}).get("role") == "toolResult"]
                ends = sorted((frame.get("toolCallId"), frame.get("isError"), frame.get("result", {}).get("content"))
                              for frame in frames if frame.get("type") == "tool_execution_end")
                return (starts, results, ends), [(root / name).exists() for name in ("first", "second")]
            events = [(frame.get("type"), frame.get("toolCallId"), frame.get("isError"), frame.get("message", {}).get("toolCallId"))
                      for frame in frames if frame.get("type") in ("tool_execution_start", "tool_execution_end", "message_end")]
            return events, [(root / name).exists() for name in ("first", "second")]
        finally:
            process.stdin.close()
            process.wait(timeout=10)
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] not in ("execution", "mixed")):
        sys.exit(__doc__)
    mode = sys.argv[3] if len(sys.argv) == 4 else ""
    reference, candidate = (run(path, mode == "execution", mode == "mixed") for path in sys.argv[1:3])
    print("Pi:", reference)
    print("Rust:", candidate)
    if reference != candidate:
        sys.exit("Cancellation behavior differs")

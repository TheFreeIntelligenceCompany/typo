#!/usr/bin/env python3
"""Compare MCP stdio lifecycle behavior between Pi and pi-port.

Usage: python3 tests/reference/mcp-stdio-transport.py PI_BINARY RUST_BINARY [MODE...]

Modes: framing progress concurrent crash-restart auth shutdown
"""
import http.server
import json
import os
from pathlib import Path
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

MODES = ("framing", "progress", "concurrent", "crash-restart", "auth", "shutdown")


def call(name, label, index=0):
    return {"index": index, "id": f"c{index + 1}", "type": "function", "function": {
        "name": name, "arguments": json.dumps({"label": label})}}


def run(binary, mode):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        requests = []
        errors = []

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                requests.append(data)
                tools = [tool["function"]["name"] for tool in data.get("tools", [])
                         if tool["function"]["name"].startswith("mcp__peer__")]
                request_number = len(requests)
                if request_number == 1:
                    if mode == "concurrent":
                        calls = [call("mcp__peer__probe", "slow", 0),
                                 call("mcp__peer__probe", "fast", 1)]
                    else:
                        labels = {
                            "framing": "basic", "progress": "progress",
                            "crash-restart": "crash", "auth": "auth", "shutdown": "bye",
                        }
                        calls = [call("mcp__peer__probe", labels[mode])]
                    delta, reason = {"tool_calls": calls}, "tool_calls"
                elif mode == "crash-restart" and request_number == 2:
                    if tools != ["mcp__peer__probe"]:
                        errors.append(f"pre-reconnect catalog: {tools}")
                    last = data["messages"][-1]
                    if last.get("content") != "MCP connection closed":
                        errors.append(f"crash result: {last.get('content')!r}")
                    delta = {"tool_calls": [call("mcp__peer__probe", "after-crash", 1)]}
                    reason = "tool_calls"
                elif mode == "crash-restart":
                    if tools != ["mcp__peer__revived"]:
                        errors.append(f"post-reconnect catalog: {tools}")
                    delta, reason = {"content": "done"}, "stop"
                else:
                    delta, reason = {"content": "done"}, "stop"
                body = ("data: " + json.dumps({"choices": [{
                    "index": 0, "delta": delta, "finish_reason": reason}]})
                    + "\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            (agent / "models.json").write_text(json.dumps({"providers": {"local": {
                "api": "openai-completions",
                "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}]}}}))
            peer = Path(__file__).resolve().parents[1] / "fixtures" / "mcp_stdio_lifecycle.py"
            server_config = {
                "command": sys.executable,
                "args": [str(peer)],
                "exposure": "direct",
                "env": {"MCP_LIFECYCLE_MODE": mode, "MCP_LIFECYCLE_DIR": str(root)},
            }
            if mode == "auth":
                server_config["env"].update({
                    "MCP_LIFECYCLE_TOKEN": "${MCP_TEST_TOKEN}",
                    "MCP_LIFECYCLE_COMMAND": "!printf auth-command",
                })
            (agent / "mcp.json").write_text(json.dumps({"mcpServers": {"peer": server_config}}))
            env = dict(_inherited(), HOME=temporary, PI_CODING_AGENT_DIR=str(agent),
                       PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1", MCP_TEST_TOKEN="s3cret")
            process = subprocess.run(
                [str(Path(binary).resolve()), "--mode", "json", "--no-session",
                 "--no-builtin-tools", "--provider", "local", "--model", "test", "hello"],
                cwd=root, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30)
            if process.returncode != 0:
                errors.append(f"exit {process.returncode}: {process.stderr.strip()}")
            events = [json.loads(line) for line in process.stdout.splitlines() if line.strip()]
            mcp = lambda event: str(event.get("toolName", "")).startswith("mcp__peer__")
            starts = sorted((event["toolCallId"], event["toolName"],
                             json.dumps(event.get("args"), sort_keys=True))
                            for event in events
                            if event.get("type") == "tool_execution_start" and mcp(event))
            ends = sorted((event["toolCallId"], event["isError"],
                           event["result"]["content"][0]["text"])
                          for event in events
                          if event.get("type") == "tool_execution_end" and mcp(event))
            updates = [(event["toolCallId"], event["partialResult"]["content"][0]["text"])
                       for event in events
                       if event.get("type") == "tool_execution_update" and mcp(event)]
            definitions = [[tool["function"]["name"] for tool in request.get("tools", [])
                            if tool["function"]["name"].startswith("mcp__peer__")]
                           for request in requests]
            tool_results = [message.get("content") for request in requests
                            for message in request.get("messages", [])
                            if message.get("role") == "tool"
                            and str(message.get("toolName", "")).startswith("mcp__peer__")]
            start_count = len((root / "peer-starts").read_text().splitlines())
            outcome = {
                "starts": starts, "ends": ends, "updates": updates,
                "definitions": definitions, "tool_results": tool_results,
                "peer_starts": start_count, "errors": errors,
                "closed": (root / "peer-closed").read_text() if (root / "peer-closed").exists() else None,
            }
            if mode == "framing":
                responses = [json.loads(line) for line in
                             (root / "peer-responses.jsonl").read_text().splitlines()]
                outcome["server_responses"] = sorted(
                    (response.get("id"), "result" if "result" in response else "error")
                    for response in responses)
            if mode == "auth":
                outcome["auth"] = json.loads((root / "auth-seen.json").read_text())
                outcome["token_leaked"] = any("s3cret" in json.dumps(request) for request in requests)
            return outcome
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    modes = sys.argv[3:] or MODES
    if any(mode not in MODES for mode in modes):
        sys.exit(__doc__)
    differences = []
    for mode in modes:
        reference, candidate = (run(path, mode) for path in sys.argv[1:3])
        if reference != candidate:
            differences.append(mode)
        print(mode, "Pi:", json.dumps(reference, sort_keys=True))
        print(mode, "Rust:", json.dumps(candidate, sort_keys=True))
    if differences:
        sys.exit(f"MCP stdio behavior differs: {', '.join(differences)}")

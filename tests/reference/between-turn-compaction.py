#!/usr/bin/env python3
"""Compare tool-result continuation compaction. Pass the Pi and Rust binary paths."""

import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading


def run(binary, tool_response_tokens):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        agent = root / "agent"
        agent.mkdir()
        (root / "sample.txt").write_text("unique fixture read output\n")
        requests = []

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                messages = json.dumps(request["messages"])
                tokens = 20
                stop = "stop"
                if "context summarization assistant" in messages:
                    phase = "summary"
                    delta = {"content": "unique fixture summary"}
                elif not requests:
                    phase = "seed"
                    delta = {"content": "seed answer"}
                elif len(requests) == 1:
                    phase = "tool"
                    tokens = tool_response_tokens
                    stop = "tool_calls"
                    delta = {"tool_calls": [{
                        "index": 0,
                        "id": "call_read",
                        "type": "function",
                        "function": {"name": "read", "arguments": '{"path":"sample.txt"}'},
                    }]}
                else:
                    phase = "continue"
                    delta = {"content": "final answer"}
                requests.append((phase, messages))
                chunk = {
                    "choices": [{"index": 0, "delta": delta, "finish_reason": stop}],
                    "usage": {"prompt_tokens": tokens - 1, "completion_tokens": 1, "total_tokens": tokens},
                }
                body = (f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n").encode()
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
                "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}],
            }}}))
            (agent / "settings.json").write_text(json.dumps({
                "compaction": {"keepRecentTokens": 3, "reserveTokens": 10},
            }))
            env = dict(
                os.environ, HOME=tmp, PI_CODING_AGENT_DIR=str(agent),
                PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1",
            )
            command = [
                str(Path(binary).resolve()), "--mode", "json", "--provider", "local", "--model", "small",
                "--tools", "read", "--session", str(root / "session.jsonl"),
            ]
            for prompt in ("seed prompt with history", "read the sample file"):
                process = subprocess.run(
                    [*command, prompt], env=env, cwd=root, capture_output=True, text=True, timeout=15,
                )
                if process.returncode:
                    raise RuntimeError((process.stdout[-1500:], process.stderr[-1500:]))

            boundary_types = {"turn_start", "turn_end", "compaction_start", "compaction_end"}
            events = [json.loads(line) for line in process.stdout.splitlines()]
            continuation = requests[-1][1]
            return (
                [phase for phase, _ in requests],
                [(e["type"], e.get("reason")) for e in events if e["type"] in boundary_types],
                "unique fixture summary" in continuation,
                "unique fixture read output" in continuation,
            )
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    # With 19,990 reported tokens, the read result takes context over the threshold.
    for tokens in (20, 19990):
        reference, candidate = (run(binary, tokens) for binary in sys.argv[1:])
        print(tokens, "Pi:", reference)
        print(tokens, "Rust:", candidate)
        phases, events, summarized, retained_tool_result = reference
        should_compact = tokens == 19990
        summary_phases = ["summary", "summary"] if should_compact else []
        compaction_events = [
            ("compaction_start", "threshold"), ("compaction_end", "threshold"),
        ] if should_compact else []
        turn = [("turn_start", None), ("turn_end", None)]
        assert phases == ["seed", "tool", *summary_phases, "continue"]
        assert events == [*turn, *compaction_events, *turn]
        assert summarized == should_compact and retained_tool_result
        if reference != candidate:
            sys.exit("Between-turn compaction behavior differs")

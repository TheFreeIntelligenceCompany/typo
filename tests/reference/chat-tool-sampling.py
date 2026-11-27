#!/usr/bin/env python3
"""Compare Chat Completions tool sampling. Pass the Pi and Rust binary paths."""

import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading


def compare(binary):
    requests = []

    class Provider(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            requests.append(body["tools"])
            response = (b'data: {"choices":[{"index":0,"delta":{"content":"ok"},'
                        b'"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n')
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(response)))
            self.end_headers()
            self.wfile.write(response)

        def log_message(self, *_args):
            pass

    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            (root / "models.json").write_text(json.dumps({"providers": {"local": {
                "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture", "models": [
                    {"id": "strict", "compat": {"supportsStrictMode": True}},
                    {"id": "legacy", "compat": {"supportsStrictMode": False}},
                ],
            }}}))
            env = dict(os.environ, HOME=directory, PI_CODING_AGENT_DIR=directory,
                       PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            regular = {
                "type": "object", "properties": {"value": {"type": "string"}, "flag": {"type": "boolean"}},
                "required": ["value"],
            }
            unsupported = {**regular, "additionalProperties": True}
            cases = [
                ("strict", "prefer", regular, True, None),
                ("strict", "prefer", unsupported, False, None),
                ("strict", "require", regular, True, None),
                ("strict", "require", unsupported, None, "schema-valued or true additionalProperties is unsupported"),
                ("strict", None, regular, False, None),
                ("legacy", "prefer", regular, None, None),
                ("legacy", "require", regular, None, "strict tools are unsupported"),
            ]
            for model, preference, schema, strict, error in cases:
                sampling = {"type": "json_schema", "strict": preference} if preference else False
                extension = root / "extension.mjs"
                extension.write_text(f'''
export default function(pi) {{
    pi.registerTool({{
        name:"sample_tool", label:"Sample Tool", description:"Fixture tool",
        parameters:{json.dumps(schema)}, constrainedSampling:{json.dumps(sampling)},
        async execute() {{ return {{content:[{{type:"text",text:"ok"}}]}}; }}
    }});
}}
''')
                requests.clear()
                output = subprocess.run(
                    [str(Path(binary).resolve()), "--mode", "json", "--no-session", "--provider",
                     "local", "--model", model, "--tools", "sample_tool", "--extension",
                     str(extension), "test sampling"],
                    cwd=root, env=env, text=True, capture_output=True, timeout=15,
                )
                if error is not None:
                    diagnostic = f'Tool "sample_tool" requires JSON-schema constrained sampling, but {error}.'
                    events = [json.loads(line) for line in output.stdout.splitlines()]
                    errors = [
                        event["message"]["errorMessage"] for event in events
                        if event["type"] == "message_end" and event["message"].get("stopReason") == "error"
                    ]
                    assert errors == [diagnostic], output
                    assert not requests, requests
                else:
                    assert output.returncode == 0, output
                    expected_schema = schema if strict is not True else {
                        **regular,
                        "properties": {**regular["properties"], "flag": {"anyOf": [{"type": "boolean"}, {"type": "null"}]}},
                        "required": ["value", "flag"], "additionalProperties": False,
                    }
                    function = {"name": "sample_tool", "description": "Fixture tool", "parameters": expected_schema}
                    if strict is not None:
                        function["strict"] = strict
                    assert requests == [[{"type": "function", "function": function}]], requests
            print(f"{binary}: all {len(cases)} Chat Completions sampling cases passed")
        finally:
            server.shutdown()
            thread.join()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    for binary in sys.argv[1:]:
        compare(binary)

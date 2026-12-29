#!/usr/bin/env python3
"""Compare provider tool sampling. Pass the Pi and Rust binary paths."""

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


def compare(binary, api):
    requests = []
    anthropic = api == "anthropic-messages"
    compat = "supportsStrictTools" if anthropic else "supportsStrictMode"

    class Provider(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            requests.append(body["tools"])
            response = (b'data: {"choices":[{"index":0,"delta":{"content":"ok"},'
                        b'"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n')
            if anthropic:
                frames = [
                    {"type": "message_start", "message": {"id": "fixture", "role": "assistant",
                     "model": "strict", "content": [], "usage": {"input_tokens": 1, "output_tokens": 0}}},
                    {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
                    {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "ok"}},
                    {"type": "content_block_stop", "index": 0},
                    {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}},
                    {"type": "message_stop"},
                ]
                response = "".join(f"event: {f['type']}\ndata: {json.dumps(f)}\n\n" for f in frames).encode()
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
                "api": api, "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture", "models": [
                    {"id": "strict", "compat": {compat: True, "supportsCacheControlOnTools": False}},
                    {"id": "legacy", "compat": {compat: False, "supportsCacheControlOnTools": False}},
                ],
            }}}))
            env = dict(_inherited(), HOME=directory, PI_CODING_AGENT_DIR=directory,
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
            if anthropic:
                regular["properties"]["value"]["format"] = "uuid"
                for invalid, reason in [
                    ({"type": "number", "minimum": 1}, "minimum: 1 is unsupported"),
                    ({"type": "string", "format": "custom"}, 'format: "custom" is unsupported'),
                    ({"type": "array", "items": {"type": "string"}, "minItems": 2}, "minItems: 2 is unsupported"),
                ]:
                    schema = {**regular, "properties": {**regular["properties"], "value": invalid}}
                    cases.extend([
                        ("strict", "prefer", schema, False, None),
                        ("strict", "require", schema, None, reason),
                    ])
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
                    tool = {"name": "sample_tool", "description": "Fixture tool"}
                    if anthropic:
                        if strict is not True:
                            expected_schema = {key: expected_schema[key] for key in ("type", "properties", "required")}
                        tool.update(input_schema=expected_schema, eager_input_streaming=True)
                        if strict is True:
                            tool["strict"] = True
                    else:
                        tool["parameters"] = expected_schema
                        if strict is not None:
                            tool["strict"] = strict
                        tool = {"type": "function", "function": tool}
                    assert requests == [[tool]], (model, preference, schema, requests)
            print(f"{binary}: all {len(cases)} {api} sampling cases passed")
        finally:
            server.shutdown()
            thread.join()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    for api in ("openai-completions", "anthropic-messages"):
        for binary in sys.argv[1:]:
            compare(binary, api)

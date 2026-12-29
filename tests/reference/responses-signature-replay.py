"""Compare the actual Responses request after resuming mixed-model assistant history."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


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


def capture(binary):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            self.send_response(400)
            self.end_headers()
            self.wfile.write(b'{"error":{"message":"fixture complete"}}')

        def log_message(self, *_):
            pass

    with tempfile.TemporaryDirectory() as directory, ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        root = Path(directory)
        agent = root / "agent"
        agent.mkdir()
        timestamp = "2024-01-01T00:00:00.000Z"
        session = root / "session.jsonl"
        entries = [dict(type="session", version=3, id="replay", timestamp=timestamp, cwd=str(root))]
        signature = json.dumps(dict(v=1, id="msg_signed", phase="commentary"))
        blocks = [
            dict(type="text", text="signed", textSignature=signature),
            dict(type="text", text="plain id", textSignature="msg_legacy"),
            dict(type="text", text="invalid version", textSignature='{"v":2,"id":"invalid"}'),
            dict(type="text", text="unrecognized phase", textSignature='{"v":1,"id":"phase","phase":"other"}'),
            dict(type="thinking", thinking="visible reasoning"),
            dict(type="thinking", thinking="private opaque block", redacted=True),
            dict(type="text", text="no signature"),
        ]
        for model in ("original", "destination"):
            for msg in (dict(role="user", content="prior turn", timestamp=1),
                        dict(role="assistant", api="openai-responses", provider="local", model=model,
                             content=blocks, stopReason="stop", timestamp=2,
                             usage=dict(input=0, output=0, cacheRead=0, cacheWrite=0, totalTokens=0,
                                        cost=dict(input=0, output=0, cacheRead=0, cacheWrite=0, total=0)))):
                parent = entries[-1]["id"] if len(entries) > 1 else None
                entries.append(dict(type="message", id=f"{len(entries):08x}", parentId=parent,
                                    timestamp=timestamp, message=msg))
        session.write_text("".join(json.dumps(e) + "\n" for e in entries))
        models = [dict(id=k, contextWindow=100000, maxTokens=4096) for k in ("original", "destination")]
        (agent / "models.json").write_text(json.dumps({"providers": {"local": dict(
            api="openai-responses", apiKey="fixture", baseUrl=f"http://127.0.0.1:{server.server_port}/v1",
            models=models)}}))
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            subprocess.run([str(Path(binary).resolve()), "--provider", "local", "--model", "destination",
                            "--session", str(session), "--mode", "json", "continue"], cwd=root,
                           env={**_inherited(), "HOME": directory, "PI_CODING_AGENT_DIR": str(agent),
                                "PI_OFFLINE": "1"}, stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
        finally:
            server.shutdown()
            thread.join()
    assert len(requests) == 1, len(requests)
    return [item for item in requests[0]["input"] if item.get("role") == "assistant"]


if __name__ == "__main__":
    reference, candidate = (capture(binary) for binary in sys.argv[1:3])
    assert reference and candidate
    if reference != candidate:
        print("Pi", json.dumps(reference, ensure_ascii=False))
        print("Rust", json.dumps(candidate, ensure_ascii=False))
        sys.exit("Responses replay differs")
    print(f"Matched all {len(reference)} replayed assistant items")

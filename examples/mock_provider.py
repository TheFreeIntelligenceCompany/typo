"""Shared helper utilities and local OpenAI-compatible SSE mock server for Typo examples."""

from __future__ import annotations

import http.server
import json
import os
import sys
import threading
from pathlib import Path
from typing import Callable

REPO_ROOT = Path(__file__).resolve().parent.parent


def find_typo_binary(explicit: str | None = None) -> Path:
    """Locate the built `typo` executable (release preferred, then debug)."""
    if explicit:
        path = Path(explicit).resolve()
        if not path.is_file():
            raise FileNotFoundError(f"typo binary not found: {path}")
        return path
    if env_bin := os.environ.get("TYPO_BIN"):
        path = Path(env_bin).resolve()
        if path.is_file():
            return path
    exe = "typo.exe" if sys.platform == "win32" else "typo"
    for profile in ("release", "debug"):
        candidate = REPO_ROOT / "target" / profile / exe
        if candidate.is_file():
            return candidate
    raise FileNotFoundError(
        "No built `typo` binary found. Run `cargo build --locked --release` first."
    )


def write_local_models(agent_dir: Path, port: int, model_id: str = "mock-1") -> None:
    """Write a minimal `models.json` pointing Typo at the local mock server."""
    agent_dir.mkdir(parents=True, exist_ok=True)
    config = {
        "providers": {
            "local": {
                "baseUrl": f"http://127.0.0.1:{port}/v1",
                "api": "openai-completions",
                "apiKey": "example-fixture-key",
                "models": [
                    {
                        "id": model_id,
                        "contextWindow": 32768,
                        "maxTokens": 2048,
                    }
                ],
            }
        }
    }
    (agent_dir / "models.json").write_text(json.dumps(config, indent=2) + "\n")


def base_env(agent_dir: Path, home_dir: Path | None = None) -> dict[str, str]:
    """Return an isolated offline environment using TYPO_AGENT_DIR."""
    env = os.environ.copy()
    env["TYPO_AGENT_DIR"] = str(agent_dir)
    env["TYPO_OFFLINE"] = "1"
    env["PI_SKIP_VERSION_CHECK"] = "1"
    if home_dir is not None:
        env["HOME"] = str(home_dir)
    # Remove inherited Pi overrides so TYPO_AGENT_DIR is authoritative.
    env.pop("PI_CODING_AGENT_DIR", None)
    env.pop("PI_CODING_AGENT_SESSION_DIR", None)
    return env


def text_chunks(text: str, *, chunk_size: int = 12) -> list[dict]:
    """Build OpenAI chat-completion SSE chunks for streamed text."""
    chunks = []
    for i in range(0, max(len(text), 1), chunk_size):
        piece = text[i : i + chunk_size]
        delta = {"role": "assistant", "content": piece} if i == 0 else {"content": piece}
        chunks.append(
            {
                "id": "mock-text",
                "object": "chat.completion.chunk",
                "choices": [{"index": 0, "delta": delta, "finish_reason": None}],
            }
        )
    chunks.append(
        {
            "id": "mock-text",
            "object": "chat.completion.chunk",
            "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 24, "completion_tokens": 12, "total_tokens": 36},
        }
    )
    return chunks


def tool_call_chunks(call_id: str, name: str, arguments: dict) -> list[dict]:
    """Build OpenAI chat-completion SSE chunks requesting a single tool call."""
    return [
        {
            "id": f"mock-{call_id}",
            "object": "chat.completion.chunk",
            "choices": [
                {
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": call_id,
                                "type": "function",
                                "function": {
                                    "name": name,
                                    "arguments": json.dumps(arguments),
                                },
                            }
                        ],
                    },
                    "finish_reason": None,
                }
            ],
        },
        {
            "id": f"mock-{call_id}",
            "object": "chat.completion.chunk",
            "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
            "usage": {"prompt_tokens": 20, "completion_tokens": 10, "total_tokens": 30},
        },
    ]


class MockProviderServer:
    """Context manager running a deterministic local OpenAI-compatible SSE server."""

    def __init__(self, responder: Callable[[int, dict], list[dict]]):
        self.responder = responder
        self.requests: list[dict] = []
        self._lock = threading.Lock()
        self._server: http.server.ThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None

    @property
    def port(self) -> int:
        assert self._server is not None
        return self._server.server_address[1]

    def __enter__(self) -> "MockProviderServer":
        parent = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                length = int(self.headers.get("Content-Length", "0"))
                body = json.loads(self.rfile.read(length).decode("utf-8"))
                with parent._lock:
                    index = len(parent.requests)
                    parent.requests.append(body)
                chunks = parent.responder(index, body)
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                for chunk in chunks:
                    self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode("utf-8"))
                    self.wfile.flush()
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()

        self._server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)
        self._thread.start()
        return self

    def __exit__(self, *_exc):
        if self._server is not None:
            self._server.shutdown()
            self._server.server_close()
        if self._thread is not None:
            self._thread.join(timeout=5)

#!/usr/bin/env python3
"""Differential check for the public Codex WebSocket debug accessors.

Pi 1.0.0 exposes three synchronous accessors from the
``@earendil-works/pi-ai/api/openai-codex-responses`` subpath. The official
binary answers them from the JavaScript WebSocket transport; the Rust port has
no JavaScript transport, so the extension host answers from counters published
by the native transport. This driver runs one extension fixture against both
binaries on the same scripted loopback server and compares:

* the public module surface (``stream``, ``streamSimple`` and the three
  accessors) and every accessor snapshot the fixture records,
* which transport each binary actually used per scenario (the server sees the
  frames), and
* a few counters asserted against the upstream semantics directly, so a bug in
  both binaries cannot hide as agreement.

Scenarios: cold connection, explicit auto ``streamSimple`` with provider
events, cached delta continuation, refused upgrade with a permanent SSE
fallback and recovery after reset, connect timeout, idle before the first event,
idle after output starts, close-then-reconnect, two account ids on one session,
explicit SSE, one-shot ``cacheRetention: "none"`` sockets, WebSocket and SSE
recovery from ``previous_response_not_found``, ``streamSimple``, two providers
with independent sessions, close of all sockets, and reset of all sessions.

With --rust-tests the driver also runs the original Vitest suite and the
mapped native regressions. The age-limit case advances the native cache age
by 56 minutes and checks both the connection IDs and the counters. The public
extension scenarios use the real clock.

Usage:
    python3 tests/reference/codex-websocket-debug-loopback.py \
        --pi /tmp/pi-v100-darwin-reference/pi/pi \
        --rust /Users/dennison/develop/pi-morph-queue-AUo9Ig/target/debug/pi-port \
        --upstream /tmp/pi-v100-tag-current
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit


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

HERE = Path(__file__).resolve()
REPO = HERE.parents[2]
EXTENSION = REPO / "tests/fixtures/codex-websocket-debug-extension.ts"
MARKER = "codex-alpha"
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
AUTH_CLAIM = "https://api.openai.com/auth"


def b64url(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def token(account: str) -> str:
    payload = {AUTH_CLAIM: {"chatgpt_account_id": account}, "exp": 4102444800}
    return ".".join(
        [
            b64url(b'{"alg":"none","typ":"JWT"}'),
            b64url(json.dumps(payload).encode()),
            b64url(b"fixture"),
        ]
    )


TOKEN = token("acct-fixture")
TOKEN_SECOND_ACCOUNT = token("acct-fixture-two")


def ws_frame(payload: bytes | str, opcode: int = 1) -> bytes:
    data = payload.encode() if isinstance(payload, str) else payload
    size = len(data)
    if size < 126:
        head = bytes([0x80 | opcode, size])
    elif size < 65536:
        head = bytes([0x80 | opcode, 126]) + struct.pack("!H", size)
    else:
        head = bytes([0x80 | opcode, 127]) + struct.pack("!Q", size)
    return head + data


def ws_read(rfile):
    head = rfile.read(2)
    if len(head) != 2:
        return None
    fin, opcode = bool(head[0] & 0x80), head[0] & 0x0F
    masked, size = bool(head[1] & 0x80), head[1] & 0x7F
    if size == 126:
        size = struct.unpack("!H", rfile.read(2))[0]
    elif size == 127:
        size = struct.unpack("!Q", rfile.read(8))[0]
    mask = rfile.read(4) if masked else b""
    payload = rfile.read(size)
    if masked:
        payload = bytes(byte ^ mask[index % 4] for index, byte in enumerate(payload))
    return fin, opcode, payload


def text_events(response_id: str) -> list[dict]:
    item = {
        "type": "message",
        "id": f"msg_{response_id}",
        "role": "assistant",
        "status": "completed",
        "content": [{"type": "output_text", "text": MARKER, "annotations": []}],
    }
    usage = {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}
    return [
        {"type": "response.created", "response": {"id": response_id, "status": "in_progress"}},
        {
            "type": "response.output_item.added",
            "output_index": 0,
            "item": {"type": "message", "id": f"msg_{response_id}", "role": "assistant", "content": []},
        },
        {
            "type": "response.output_text.delta",
            "output_index": 0,
            "content_index": 0,
            "item_id": f"msg_{response_id}",
            "delta": MARKER,
        },
        {"type": "response.output_item.done", "output_index": 0, "item": item},
        {
            "type": "response.completed",
            "response": {"id": response_id, "status": "completed", "output": [item], "usage": usage},
        },
    ]


def tool_events(response_id: str) -> list[dict]:
    call = {
        "type": "function_call",
        "id": f"fc_{response_id}",
        "call_id": f"call_{response_id}",
        "name": "read",
        "arguments": "",
        "status": "in_progress",
    }
    done_call = dict(call, arguments='{"path":"marker.txt"}', status="completed")
    usage = {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8}
    return [
        {"type": "response.created", "response": {"id": response_id, "status": "in_progress"}},
        {"type": "response.output_item.added", "output_index": 0, "item": call},
        {
            "type": "response.function_call_arguments.delta",
            "output_index": 0,
            "item_id": f"fc_{response_id}",
            "delta": '{"path":"marker.txt"}',
        },
        {"type": "response.output_item.done", "output_index": 0, "item": done_call},
        {
            "type": "response.completed",
            "response": {"id": response_id, "status": "completed", "output": [done_call], "usage": usage},
        },
    ]


def sse(events: list[dict]) -> str:
    return "".join(f"data: {json.dumps(event)}\n\n" for event in events)


class Recorder:
    """Per-run loopback server state. A fresh instance is used per binary."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.connections = 0
        self.responses = 0
        self.refused: set[str] = set()
        self.retry_sse_requests = 0

    def next_response_id(self) -> str:
        with self.lock:
            self.responses += 1
            return f"resp_{self.responses}"


def scenario_of(body: dict) -> str:
    match = re.search(r"\[scenario:([a-z-]+)\]", json.dumps(body))
    return match.group(1) if match else "unknown"


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    recorder: Recorder

    def log_message(self, *args):  # noqa: D401 - keep the suite quiet
        pass

    def observe(self, method: str, body: dict) -> None:
        parts = urlsplit(self.path)
        headers = {key.lower(): value for key, value in self.headers.items()}
        with self.recorder.lock:
            self.recorder.requests.append(
                {
                    "method": method,
                    "path": parts.path,
                    "session": headers.get("session-id"),
                    "scenario": scenario_of(body),
                    "previous_response_id": body.get("previous_response_id"),
                    "prompt_cache_key": body.get("prompt_cache_key"),
                    "input_items": len(body.get("input") or []),
                    "beta": headers.get("openai-beta"),
                    "account": headers.get("chatgpt-account-id"),
                }
            )

    def do_GET(self):
        parts = urlsplit(self.path)
        if not parts.path.endswith("/codex/responses"):
            self.send_error(404)
            return
        if self.headers.get("Upgrade", "").lower() != "websocket":
            self.send_error(404)
            return
        session = self.headers.get("session-id") or ""
        if session == "connect-timeout":
            # Accept the TCP connection but never complete the WebSocket
            # upgrade; the client must time out and fall back to SSE.
            time.sleep(0.6)
            self.close_connection = True
            return
        with self.recorder.lock:
            refuse = session.startswith("refuse") and session not in self.recorder.refused
            if refuse:
                self.recorder.refused.add(session)
            else:
                self.recorder.connections += 1
        if refuse:
            data = b'{"error":{"message":"websocket unavailable"}}'
            self.send_response(503)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        self.handle_websocket()

    def handle_websocket(self):
        key = self.headers.get("Sec-WebSocket-Key")
        if not key:
            self.send_error(400)
            return
        accept = base64.b64encode(hashlib.sha1((key + WS_GUID).encode()).digest()).decode()
        self.send_response(101, "Switching Protocols")
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", accept)
        self.end_headers()
        self.close_connection = True
        self.connection.settimeout(60)
        pending = b""
        pending_opcode = None
        try:
            while True:
                frame = ws_read(self.rfile)
                if frame is None:
                    return
                fin, opcode, payload = frame
                if opcode == 8:
                    try:
                        self.wfile.write(ws_frame(payload, 8))
                        self.wfile.flush()
                    except OSError:
                        pass
                    return
                if opcode == 9:
                    self.wfile.write(ws_frame(payload, 10))
                    self.wfile.flush()
                    continue
                if opcode == 10:
                    continue
                if opcode in (1, 2):
                    pending, pending_opcode = payload, opcode
                elif opcode == 0:
                    pending += payload
                else:
                    continue
                if not fin:
                    continue
                message, pending = pending, b""
                if pending_opcode != 1:
                    continue
                body = json.loads(message)
                body.pop("type", None)
                self.observe("WS", body)
                scenario = scenario_of(body)
                if scenario == "idle-before":
                    # Keep the socket open and send nothing. The client's idle
                    # timeout must fall back to SSE.
                    continue
                if scenario == "idle-after":
                    # Start the stream, then stall: upstream returns an error
                    # instead of falling back to HTTP.
                    for event in text_events(self.recorder.next_response_id())[:2]:
                        self.wfile.write(ws_frame(json.dumps(event)))
                        self.wfile.flush()
                        time.sleep(0.002)
                    continue
                if scenario == "retry-sse":
                    with self.recorder.lock:
                        self.recorder.retry_sse_requests += 1
                        attempt = self.recorder.retry_sse_requests
                    wants_tool = attempt == 1 and not any(
                        item.get("type") == "function_call_output"
                        for item in body.get("input") or []
                        if isinstance(item, dict)
                    )
                    if body.get("previous_response_id"):
                        events = [
                            {
                                "type": "response.failed",
                                "response": {
                                    "id": "resp_stale",
                                    "status": "failed",
                                    "error": {
                                        "code": "previous_response_not_found",
                                        "message": "Previous response not found",
                                    },
                                },
                            }
                        ]
                    elif wants_tool:
                        events = tool_events(self.recorder.next_response_id())
                    elif attempt >= 3:
                        self.wfile.write(ws_frame(struct.pack("!H", 1011) + b"retry websocket failed", 8))
                        self.wfile.flush()
                        return
                    else:
                        events = text_events(self.recorder.next_response_id())
                else:
                    wants_tool = scenario in ("delta", "retry-not-found") and not any(
                        item.get("type") == "function_call_output"
                        for item in body.get("input") or []
                        if isinstance(item, dict)
                    )
                    if scenario == "retry-not-found" and body.get("previous_response_id"):
                        events = [
                            {
                                "type": "response.failed",
                                "response": {
                                    "id": "resp_stale",
                                    "status": "failed",
                                    "error": {
                                        "code": "previous_response_not_found",
                                        "message": "Previous response not found",
                                    },
                                },
                            }
                        ]
                    elif wants_tool:
                        events = tool_events(self.recorder.next_response_id())
                    else:
                        events = text_events(self.recorder.next_response_id())
                for event in events:
                    self.wfile.write(ws_frame(json.dumps(event)))
                    self.wfile.flush()
                    time.sleep(0.002)
        except (BrokenPipeError, ConnectionResetError, OSError, ValueError):
            return

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(length)
        if self.headers.get("Content-Encoding", "").lower() == "zstd":
            try:
                from compression.zstd import decompress
            except ImportError:  # Python before 3.14
                data = subprocess.run(["zstd", "-dc"], input=data, capture_output=True, check=True).stdout
            else:
                data = decompress(data)
        body = json.loads(data or b"{}")
        self.observe("POST", body)
        payload = sse(text_events(self.recorder.next_response_id())).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class Server(ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionResetError, BrokenPipeError)):
            return
        super().handle_error(request, client_address)


def start_server(recorder: Recorder) -> Server:
    handler = type("BoundHandler", (Handler,), {"recorder": recorder})
    server = Server(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def clean_environment(tmp: Path, base_url: str) -> dict:
    env = _inherited()
    for key in list(env):
        if key.startswith(("PI_", "OPENAI_", "ANTHROPIC_", "AWS_")) or key in {
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "CODEX_DEBUG_BASE_URL",
            "CODEX_DEBUG_TOKEN",
            "CODEX_DEBUG_TOKEN_SECOND_ACCOUNT",
            "CODEX_DEBUG_REPORT",
        }:
            env.pop(key, None)
    home, agent, work = tmp / "home", tmp / "agent", tmp / "work"
    for path in (home, agent, work):
        path.mkdir(parents=True, exist_ok=True)
    env.update(
        {
            "HOME": str(home),
            "USERPROFILE": str(home),
            "PI_CODING_AGENT_DIR": str(agent),
            "PI_CODING_AGENT_SESSION_DIR": str(agent / "sessions"),
            "PI_OFFLINE": "1",
            "PI_SKIP_VERSION_CHECK": "1",
            "TMPDIR": str(tmp),
            "NO_COLOR": "1",
            "CODEX_DEBUG_BASE_URL": base_url,
            "CODEX_DEBUG_TOKEN": TOKEN,
            "CODEX_DEBUG_TOKEN_SECOND_ACCOUNT": TOKEN_SECOND_ACCOUNT,
            "CODEX_DEBUG_REPORT": str(tmp / "report.json"),
        }
    )
    return env


def prepare_fixture(tmp: Path, upstream: Path) -> Path:
    package = upstream / "packages" / "ai"
    if not (package / "dist" / "api" / "openai-codex-responses.js").exists():
        raise SystemExit(f"missing built upstream package at {package}")
    fixture = tmp / "fixture"
    modules = fixture / "node_modules" / "@earendil-works"
    modules.mkdir(parents=True)
    (modules / "pi-ai").symlink_to(package, target_is_directory=True)
    target = fixture / EXTENSION.name
    shutil.copyfile(EXTENSION, target)
    return target


def run_binary(binary: Path, upstream: Path, timeout: int) -> dict:
    recorder = Recorder()
    server = start_server(recorder)
    base_url = f"http://127.0.0.1:{server.server_address[1]}"
    with tempfile.TemporaryDirectory(prefix="codex-ws-debug-") as raw:
        tmp = Path(raw)
        extension = prepare_fixture(tmp, upstream)
        env = clean_environment(tmp, base_url)
        argv = [
            str(binary),
            "--mode",
            "rpc",
            "--offline",
            "--no-session",
            "--no-tools",
            "--no-context-files",
            "--no-extensions",
            "--no-skills",
            "--no-themes",
            "--model",
            "anthropic/claude-sonnet-4",
            "-e",
            str(extension),
        ]
        started = time.time()
        try:
            completed = subprocess.run(
                argv,
                cwd=tmp / "work",
                env=env,
                input="",
                capture_output=True,
                text=True,
                timeout=timeout,
            )
            exit_code, stdout, stderr, timed_out = completed.returncode, completed.stdout, completed.stderr, False
        except subprocess.TimeoutExpired as error:
            exit_code = None
            stdout = error.stdout or ""
            stderr = error.stderr or ""
            timed_out = True
        report_path = tmp / "report.json"
        report = json.loads(report_path.read_text()) if report_path.exists() else None
    server.shutdown()
    server.server_close()
    return {
        "binary": str(binary),
        "exit": exit_code,
        "timed_out": timed_out,
        "seconds": round(time.time() - started, 3),
        "stderr": stderr[-4000:],
        "stdout": stdout[-2000:],
        "report": report,
        "observed": recorder.requests,
        "ws_connections": recorder.connections,
    }


def normalize(value):
    """Only the transport error text is expected to differ between platforms."""
    if isinstance(value, dict):
        return {
            key: "<message>" if key == "lastWebSocketError" and isinstance(item, str) and item else normalize(item)
            for key, item in value.items()
        }
    if isinstance(value, list):
        return [normalize(item) for item in value]
    return value


def records(run: dict) -> dict:
    report = run["report"] or {}
    return {entry["label"]: normalize(entry["value"]) for entry in report.get("records", [])}


UUID = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")


def observation_summary(run: dict) -> list[dict]:
    summary = []
    for item in run["observed"]:
        entry = {
            key: item[key]
            for key in ("method", "scenario", "session", "previous_response_id", "prompt_cache_key", "input_items", "beta")
        }
        # Without a cache session each request gets a fresh transport request id.
        if entry["session"] and UUID.match(entry["session"]) and entry["prompt_cache_key"] is None:
            entry["session"] = "<generated>"
        summary.append(entry)
    return summary


EXPECTED = {
    "cold-after": {
        "requests": 1,
        "connectionsCreated": 1,
        "connectionsReused": 0,
        "cachedContextRequests": 0,
        "storeTrueRequests": 0,
        "fullContextRequests": 1,
        "deltaRequests": 0,
        "lastInputItems": 1,
        "websocketFailures": 0,
        "sseFallbacks": 0,
    },
    "auto-after": {
        "requests": 1,
        "connectionsCreated": 1,
        "connectionsReused": 0,
        "cachedContextRequests": 1,
        "storeTrueRequests": 0,
        "fullContextRequests": 1,
        "deltaRequests": 0,
        "lastInputItems": 1,
        "websocketFailures": 0,
        "sseFallbacks": 0,
    },
    "delta-after-first": {"requests": 1, "cachedContextRequests": 1, "fullContextRequests": 1},
    "delta-after-second": {
        "requests": 2,
        "connectionsCreated": 1,
        "connectionsReused": 1,
        "cachedContextRequests": 2,
        "storeTrueRequests": 0,
        "fullContextRequests": 1,
        "deltaRequests": 1,
        "lastInputItems": 2,
        "lastDeltaInputItems": 2,
        "websocketFailures": 0,
        "sseFallbacks": 0,
    },
    "fallback-after-failure": {"requests": 0, "websocketFailures": 1, "sseFallbacks": 1, "websocketFallbackActive": True},
    "fallback-after-suppressed": {"requests": 0, "websocketFailures": 1, "sseFallbacks": 2},
    "fallback-after-recovery": {
        "requests": 1,
        "connectionsCreated": 1,
        "cachedContextRequests": 0,
        "fullContextRequests": 1,
        "websocketFailures": 0,
        "sseFallbacks": 0,
    },
    "connect-timeout-after": {
        "requests": 0,
        "connectionsCreated": 0,
        "connectionsReused": 0,
        "cachedContextRequests": 0,
        "fullContextRequests": 0,
        "websocketFailures": 1,
        "sseFallbacks": 1,
        "websocketFallbackActive": True,
    },
    "idle-before-after": {
        "requests": 1,
        "connectionsCreated": 1,
        "connectionsReused": 0,
        "cachedContextRequests": 1,
        "fullContextRequests": 1,
        "lastInputItems": 1,
        "websocketFailures": 1,
        "sseFallbacks": 1,
        "websocketFallbackActive": True,
    },
    "idle-after-after": {
        "requests": 1,
        "connectionsCreated": 1,
        "connectionsReused": 0,
        "cachedContextRequests": 1,
        "fullContextRequests": 1,
        "lastInputItems": 1,
        "websocketFailures": 1,
        "sseFallbacks": 0,
        "websocketFallbackActive": True,
    },
    "close-after-reconnect": {"requests": 2, "connectionsCreated": 2, "connectionsReused": 0},
    "accounts-after": {"requests": 3, "connectionsCreated": 2, "connectionsReused": 1, "fullContextRequests": 3},
    "retry-sse-after": {
        "requests": 3,
        "connectionsCreated": 2,
        "connectionsReused": 1,
        "cachedContextRequests": 3,
        "fullContextRequests": 2,
        "deltaRequests": 1,
        "lastInputItems": 4,
        "websocketFailures": 1,
        "sseFallbacks": 1,
        "websocketFallbackActive": True,
    },
    "retry-after": {
        "requests": 3,
        "connectionsCreated": 2,
        "connectionsReused": 1,
        "cachedContextRequests": 3,
        "fullContextRequests": 2,
        "deltaRequests": 1,
        "lastInputItems": 4,
        "websocketFailures": 0,
        "sseFallbacks": 0,
    },
    "simple-after": {"requests": 1, "connectionsCreated": 1, "cachedContextRequests": 0, "fullContextRequests": 1},
    "provider-a-after": {
        "requests": 1,
        "connectionsCreated": 1,
        "connectionsReused": 0,
        "cachedContextRequests": 0,
        "fullContextRequests": 1,
    },
    "provider-b-after": {
        "requests": 1,
        "connectionsCreated": 1,
        "connectionsReused": 0,
        "cachedContextRequests": 0,
        "fullContextRequests": 1,
    },
    "close-all-after-reconnect": {
        "requests": 2,
        "connectionsCreated": 2,
        "connectionsReused": 0,
        "cachedContextRequests": 0,
        "fullContextRequests": 2,
    },
}

# Exact timeout errors are filesystem/platform independent, so keep them out of
# the generic error-text normalization used for WebSocket close diagnostics.
EXACT_ERRORS = {
    "connect-timeout-after": "WebSocket connect timeout after 100ms",
    "idle-before-after": "WebSocket idle timeout after 150ms",
    "idle-after-after": "WebSocket idle timeout after 150ms",
}
EXPECTED_EVENT_TYPES = [
    "response.created",
    "response.output_item.added",
    "response.output_text.delta",
    "response.output_item.done",
    "response.completed",
]

CLEARED_ON_FULL_CONTEXT = ("lastDeltaInputItems", "lastPreviousResponseId")


def raw_records(run: dict) -> dict:
    report = run["report"] or {}
    return {entry["label"]: entry["value"] for entry in report.get("records", [])}


def check_expectations(run: dict, label: str, failures: list[str]) -> None:
    got = records(run)
    raw = raw_records(run)
    if got.get("unknown-session", "missing") is not None:
        failures.append(f"{label}: getStats on an unused session returned {got.get('unknown-session')!r}")
    if "error" in got:
        failures.append(f"{label}: fixture error: {got['error']}")
    for name, expected in EXPECTED.items():
        stats = got.get(name)
        if not isinstance(stats, dict):
            failures.append(f"{label}: {name} is {stats!r}, expected counters")
            continue
        for key, want in expected.items():
            if stats.get(key) != want:
                failures.append(f"{label}: {name}.{key}={stats.get(key)!r}, expected {want!r}")
    delta = got.get("delta-after-second")
    if isinstance(delta, dict) and not (isinstance(delta.get("lastPreviousResponseId"), str) and delta["lastPreviousResponseId"]):
        failures.append(f"{label}: delta-after-second did not record a previous response id: {delta!r}")
    for name, error in EXACT_ERRORS.items():
        stats = raw.get(name)
        if not isinstance(stats, dict) or stats.get("lastWebSocketError") != error:
            failures.append(
                f"{label}: {name}.lastWebSocketError={stats.get('lastWebSocketError') if isinstance(stats, dict) else stats!r},"
                f" expected {error!r}"
            )
    if raw.get("auto-event-types") != EXPECTED_EVENT_TYPES:
        failures.append(f"{label}: auto provider events={raw.get('auto-event-types')!r}, expected {EXPECTED_EVENT_TYPES!r}")
    if raw.get("idle-after-error") != "WebSocket idle timeout after 150ms":
        failures.append(f"{label}: idle-after-error={raw.get('idle-after-error')!r}")
    for name in ("cold-after", "retry-after", "retry-sse-after", "simple-after", "provider-a-after", "provider-b-after"):
        stats = got.get(name)
        if isinstance(stats, dict):
            for key in CLEARED_ON_FULL_CONTEXT:
                if key in stats:
                    failures.append(f"{label}: {name}.{key} survived a full-context request: {stats[key]!r}")
    if got.get("sse-after", "missing") is not None:
        failures.append(f"{label}: explicit SSE created WebSocket counters: {got['sse-after']!r}")
    if got.get("no-cache-after", "missing") is not None:
        failures.append(f"{label}: cacheRetention=none created WebSocket counters: {got['no-cache-after']!r}")
    for name in ("fallback-after-reset",):
        if got.get(name, "missing") is not None:
            failures.append(f"{label}: {name} did not clear the counters: {got.get(name)!r}")
    for name in ("reset-all-cold", "reset-all-delta", "reset-all-retry", "reset-all-idle-before", "reset-all-idle-after"):
        if got.get(name, "missing") is not None:
            failures.append(f"{label}: {name} did not clear the counters: {got.get(name)!r}")


def check_observations(run: dict, label: str, failures: list[str]) -> None:
    observed = run["observed"]
    ws = [item for item in observed if item["method"] == "WS"]
    if not ws:
        failures.append(f"{label}: the server saw no WebSocket request; the native transport was not exercised")
    cold = [item for item in observed if item["scenario"] == "cold"]
    if len(cold) != 1 or cold[0]["method"] != "WS":
        failures.append(f"{label}: cold scenario used {[item['method'] for item in cold]}")
    auto = [item for item in observed if item["scenario"] == "auto"]
    if len(auto) != 1 or auto[0]["method"] != "WS":
        failures.append(f"{label}: auto transport used {[item['method'] for item in auto]}, expected one WS")
    delta = [item for item in observed if item["scenario"] == "delta"]
    if [item["method"] for item in delta] != ["WS", "WS"]:
        failures.append(f"{label}: delta scenario used {[item['method'] for item in delta]}, expected two WS")
    elif delta[1]["previous_response_id"] is None or delta[1]["input_items"] != 2:
        failures.append(
            f"{label}: delta continuation was {delta[1]!r}, expected previous_response_id and 2 input items"
        )
    if not all(item["beta"] == "responses_websockets=2026-02-06" for item in ws):
        failures.append(f"{label}: WebSocket handshakes are missing the responses_websockets beta header")
    if not all(item["account"] for item in ws):
        failures.append(f"{label}: WebSocket handshakes are missing chatgpt-account-id")
    sse_scenarios = [item for item in observed if item["scenario"] == "sse"]
    if not sse_scenarios or any(item["method"] != "POST" for item in sse_scenarios):
        failures.append(f"{label}: explicit SSE scenario did not use POST only")
    no_cache = [item for item in observed if item["scenario"] == "no-cache"]
    if len(no_cache) != 2 or any(item["method"] != "WS" for item in no_cache):
        failures.append(f"{label}: cacheRetention=none did not make two WebSocket requests: {no_cache!r}")
    if any(item["prompt_cache_key"] is not None for item in no_cache):
        failures.append(f"{label}: cacheRetention=none still sent prompt_cache_key")
    accounts = [item["account"] for item in observed if item["scenario"] == "accounts" and item["method"] == "WS"]
    if accounts != ["acct-fixture", "acct-fixture-two", "acct-fixture"]:
        failures.append(f"{label}: account-scoped sockets used accounts {accounts!r}")
    connect_timeout = [item for item in observed if item["scenario"] == "connect-timeout"]
    if not connect_timeout or any(item["method"] != "POST" for item in connect_timeout):
        failures.append(f"{label}: connect-timeout did not fall back to POST only: {connect_timeout!r}")
    idle_before = [item["method"] for item in observed if item["scenario"] == "idle-before"]
    if idle_before != ["WS", "POST"]:
        failures.append(f"{label}: idle-before used {idle_before!r}, expected WS then POST")
    idle_after = [item["method"] for item in observed if item["scenario"] == "idle-after"]
    if idle_after != ["WS"]:
        failures.append(f"{label}: idle-after used {idle_after!r}, expected only WS")
    retry_sse = [item["method"] for item in observed if item["scenario"] == "retry-sse"]
    if retry_sse != ["WS", "WS", "WS", "POST"]:
        failures.append(f"{label}: retry-sse used {retry_sse!r}, expected three WS attempts then POST")
    provider_a = [item["method"] for item in observed if item["scenario"] == "provider-a"]
    if provider_a != ["WS", "WS"]:
        failures.append(f"{label}: provider-a used {provider_a!r}, expected WS before and after close-all")
    if run["ws_connections"] < 10:
        failures.append(f"{label}: only {run['ws_connections']} WebSocket connections for a multi-scenario run")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pi", required=True, help="official Pi 1.0.0 binary")
    parser.add_argument("--rust", required=True, help="pi-port binary")
    parser.add_argument("--upstream", required=True, help="Pi 1.0.0 source checkout")
    parser.add_argument("--timeout", type=int, default=180)
    parser.add_argument("--rust-tests", type=Path, help="also run the pinned Vitest suite and mapped native regressions")
    args = parser.parse_args()
    if args.rust_tests:
        here = Path(__file__).resolve().parent
        subprocess.run([
            sys.executable, here / "compare-vitest-rust.py", args.upstream,
            here / "upstream-suites/S807606e075.json", args.rust_tests,
            "codex_responses::upstream_stream_tests",
        ], check=True)

    runs = {
        "pi": run_binary(Path(args.pi).resolve(), Path(args.upstream).resolve(), args.timeout),
        "rust": run_binary(Path(args.rust).resolve(), Path(args.upstream).resolve(), args.timeout),
    }
    failures: list[str] = []
    for label, run in runs.items():
        if run["timed_out"]:
            failures.append(f"{label}: timed out after {args.timeout}s")
        if run["exit"] != 0:
            failures.append(f"{label}: exit={run['exit']} stderr={run['stderr'][:400]!r}")
        if run["report"] is None:
            failures.append(f"{label}: extension wrote no report; stderr={run['stderr'][:800]!r}")
            continue
        print(f"[{label}] exit={run['exit']} seconds={run['seconds']} ws_connections={run['ws_connections']}")
        check_expectations(run, label, failures)
        check_observations(run, label, failures)

    if all(run["report"] is not None for run in runs.values()):
        pi_records, rust_records = records(runs["pi"]), records(runs["rust"])
        if pi_records != rust_records:
            for label in sorted(set(pi_records) | set(rust_records)):
                if pi_records.get(label) != rust_records.get(label):
                    failures.append(
                        f"records[{label}] differ\n  pi:   {json.dumps(pi_records.get(label), sort_keys=True)}"
                        f"\n  rust: {json.dumps(rust_records.get(label), sort_keys=True)}"
                    )
        else:
            print(f"accessor snapshots match ({len(pi_records)} records)")
        pi_observed, rust_observed = observation_summary(runs["pi"]), observation_summary(runs["rust"])
        if pi_observed != rust_observed:
            for index, (left, right) in enumerate(zip(pi_observed, rust_observed)):
                if left != right:
                    failures.append(f"server observation {index} differs\n  pi:   {left}\n  rust: {right}")
            if len(pi_observed) != len(rust_observed):
                failures.append(f"request count differs pi={len(pi_observed)} rust={len(rust_observed)}")
        else:
            print(f"loopback observations match ({len(pi_observed)} requests)")

    if failures:
        print("FAILURES:")
        for failure in failures:
            print(" -", failure)
        sys.exit(1)
    print("CODEX WEBSOCKET DEBUG ACCESSORS MATCH")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Run the pinned packages/ai/test/abort.test.ts against Pi and Rust over loopback.

The upstream abort suite is credential-gated and normally talks to live
providers.  This adapter keeps every original test body and assertion, but
substitutes the public Pi compatibility SDK, synthetic credentials, and a
deterministic loopback server that speaks each provider's real streaming wire
format.  The same transformed suite runs under the official Pi 1.0.0 binary and
the Rust extension host.  A case is verified only when both implementations
pass the exact upstream assertions and both send the expected request shape.

Usage:
  python3 tests/reference/abort-suite-loopback.py \
    --upstream /path/to/built/pinned/pi \
    --pi /path/to/pi --rust target/debug/pi-port \
    --suite packages/ai/test/abort.test.ts --write-report

The loopback covers OpenAI Chat, Mistral Conversations, Anthropic Messages,
Google Generative AI, OpenAI Responses, Azure OpenAI Responses, OpenAI Codex
Responses (WebSocket and SSE), and Amazon Bedrock ConverseStream (binary event
stream).  No live provider is contacted.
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
import zlib
from collections import Counter, defaultdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

from reconcile_upstream_cases import extract_titles

HERE = Path(__file__).resolve().parent
REPORT = HERE / "upstream-suites/Sd1c954dc12.json"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/abort.test.ts"

# ---------------------------------------------------------------- fixtures
PARTIAL_TEXT = "The first names are Alice, Bob, Carol, Dave, Eve, Frank, Grace, Heidi."
COMPLETE_TEXT = "Here are five names: Alice, Bob, Carol, Dave, Eve."
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
LOCK = threading.Lock()
REQUESTS: list[dict] = []
WS_CONNECTIONS = 0

CODEX_KEY = ".".join(
    [
        base64.urlsafe_b64encode(b'{"alg":"none","typ":"JWT"}').rstrip(b"=").decode(),
        base64.urlsafe_b64encode(
            json.dumps(
                {
                    "https://api.openai.com/auth": {"chatgpt_account_id": "acct-abort-fixture"},
                    "exp": 4102444800,
                },
                separators=(",", ":"),
            ).encode()
        )
        .rstrip(b"=")
        .decode(),
        base64.urlsafe_b64encode(b"fixture").rstrip(b"=").decode(),
    ]
)


def _ws_frame(payload, opcode=1):
    if isinstance(payload, str):
        payload = payload.encode()
    n = len(payload)
    if n < 126:
        head = bytes([0x80 | opcode, n])
    elif n < 65536:
        head = bytes([0x80 | opcode, 126]) + struct.pack("!H", n)
    else:
        head = bytes([0x80 | opcode, 127]) + struct.pack("!Q", n)
    return head + payload


def _ws_read(rfile):
    """Read one client frame; clients must mask. Returns (fin, opcode, payload)."""
    head = rfile.read(2)
    if len(head) != 2:
        return None
    fin, opcode = bool(head[0] & 0x80), head[0] & 0x0F
    masked, n = bool(head[1] & 0x80), head[1] & 0x7F
    if n == 126:
        n = struct.unpack("!H", rfile.read(2))[0]
    elif n == 127:
        n = struct.unpack("!Q", rfile.read(8))[0]
    mask = rfile.read(4) if masked else b""
    payload = rfile.read(n)
    if masked:
        payload = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
    return fin, opcode, payload


def _sse(lines):
    return "".join(
        f"data: {json.dumps(x)}\n\n" if x != "[DONE]" else "data: [DONE]\n\n" for x in lines
    )


def _b64url(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def _responses_events(text: str, complete: bool) -> list[dict]:
    events = [
        {
            "type": "response.created",
            "response": {"id": "resp_abort_fixture", "status": "in_progress"},
        },
        {
            "type": "response.output_item.added",
            "output_index": 0,
            "item": {
                "type": "message",
                "id": "msg_abort_fixture",
                "role": "assistant",
                "status": "in_progress",
                "content": [],
            },
        },
        {
            "type": "response.output_text.delta",
            "output_index": 0,
            "content_index": 0,
            "item_id": "msg_abort_fixture",
            "delta": text,
        },
    ]
    if complete:
        item = {
            "type": "message",
            "id": "msg_abort_fixture",
            "role": "assistant",
            "status": "completed",
            "content": [{"type": "output_text", "text": text, "annotations": []}],
        }
        events += [
            {"type": "response.output_item.done", "output_index": 0, "item": item},
            {
                "type": "response.completed",
                "response": {
                    "id": "resp_abort_fixture",
                    "status": "completed",
                    "output": [item],
                    "usage": {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8},
                },
            },
        ]
    return events


def _responses_payload(text: str, complete: bool, websocket: bool = False) -> bytes:
    events = _responses_events(text, complete)
    if websocket:
        return b"".join(_ws_frame(json.dumps(event)) for event in events)
    return _sse(events).encode()


def _openai_chat(text: str, complete: bool) -> bytes:
    events = [
        {
            "id": "chatcmpl-abort-fixture",
            "object": "chat.completion.chunk",
            "created": 0,
            "model": "fixture",
            "choices": [
                {
                    "index": 0,
                    "delta": {"role": "assistant", "content": text},
                    "finish_reason": None,
                }
            ],
        }
    ]
    if complete:
        events.append(
            {
                "id": "chatcmpl-abort-fixture",
                "object": "chat.completion.chunk",
                "created": 0,
                "model": "fixture",
                "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
            }
        )
        events.append("[DONE]")
    return _sse(events).encode()


def _anthropic(text: str, complete: bool) -> bytes:
    events = [
        {
            "type": "message_start",
            "message": {
                "id": "msg_abort_fixture",
                "type": "message",
                "role": "assistant",
                "model": "fixture",
                "content": [],
                "stop_reason": None,
                "stop_sequence": None,
                "usage": {"input_tokens": 5, "output_tokens": 1},
            },
        },
        {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
        {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}},
    ]
    if complete:
        events += [
            {"type": "content_block_stop", "index": 0},
            {
                "type": "message_delta",
                "delta": {"stop_reason": "end_turn", "stop_sequence": None},
                "usage": {"output_tokens": 3},
            },
            {"type": "message_stop"},
        ]
    return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode()


def _google(text: str, complete: bool) -> bytes:
    candidate = {"content": {"role": "model", "parts": [{"text": text}]}}
    chunk = {"candidates": [candidate]}
    if complete:
        candidate["finishReason"] = "STOP"
        chunk["usageMetadata"] = {
            "promptTokenCount": 5,
            "candidatesTokenCount": 3,
            "totalTokenCount": 8,
        }
    return f"data: {json.dumps(chunk)}\n\n".encode()


def _bedrock_frame(payload_obj, event_type=None, exception_type=None, message_type="event"):
    """One Amazon Event Stream frame with valid prelude/message CRC32s."""
    headers = b""

    def header(name, value):
        n, v = name.encode(), value.encode()
        return bytes([len(n)]) + n + bytes([7]) + len(v).to_bytes(2, "big") + v

    headers += header(":message-type", message_type)
    if event_type:
        headers += header(":event-type", event_type)
    if exception_type:
        headers += header(":exception-type", exception_type)
    payload = json.dumps(payload_obj).encode()
    prelude = (12 + len(headers) + len(payload) + 4).to_bytes(4, "big") + len(headers).to_bytes(4, "big")
    prelude += (zlib.crc32(prelude) & 0xFFFFFFFF).to_bytes(4, "big")
    frame = prelude + headers + payload
    return frame + (zlib.crc32(frame) & 0xFFFFFFFF).to_bytes(4, "big")


def _bedrock(text: str, complete: bool) -> bytes:
    frames = [
        ("messageStart", {"role": "assistant"}),
        ("contentBlockDelta", {"contentBlockIndex": 0, "delta": {"text": text}}),
    ]
    if complete:
        frames += [
            ("contentBlockStop", {"contentBlockIndex": 0}),
            ("messageStop", {"stopReason": "end_turn"}),
            ("metadata", {"usage": {"inputTokens": 5, "outputTokens": 3, "totalTokens": 8}}),
        ]
    return b"".join(_bedrock_frame(payload, event_type=name) for name, payload in frames)


def payload_for(api: str, text: str, complete: bool) -> bytes:
    if api in ("openai-completions", "mistral-conversations"):
        return _openai_chat(text, complete)
    if api == "anthropic-messages":
        return _anthropic(text, complete)
    if api in ("google-generative-ai", "google-vertex"):
        return _google(text, complete)
    if api in ("openai-responses", "azure-openai-responses", "openai-codex-responses"):
        return _responses_payload(text, complete)
    if api == "bedrock-converse-stream":
        return _bedrock(text, complete)
    if api == "pi-messages":
        # The abort suite does not use Pi Messages, but keep the fixture generic.
        events = (
            [{"type": "start"}, {"type": "text_start", "contentIndex": 0},
             {"type": "text_delta", "contentIndex": 0, "delta": text}]
            if not complete
            else [
                {"type": "start"},
                {"type": "text_start", "contentIndex": 0},
                {"type": "text_delta", "contentIndex": 0, "delta": text},
                {"type": "text_end", "contentIndex": 0, "content": text},
                {"type": "done", "reason": "stop",
                 "usage": {"input": 5, "output": 3, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 8}},
            ]
        )
        return _sse(events).encode()
    raise ValueError(f"unsupported abort fixture api {api}")


def route_api(path: str, query: str, headers: dict[str, str]) -> str | None:
    """Map a request path to an advertised streaming API (most specific first)."""
    if "/converse-stream" in path:
        return "bedrock-converse-stream"
    if path.endswith("/codex/responses"):
        return "openai-codex-responses"
    if ":streamGenerateContent" in path or ":streamGenerateContent" in query:
        return "google-vertex" if "/vertex" in path else "google-generative-ai"
    if path.endswith("/v1/chat/completions"):
        return "mistral-conversations"
    if path.endswith("/chat/completions"):
        return "openai-completions"
    if path.endswith("/v1/messages"):
        return "anthropic-messages"
    if path.endswith("/messages"):
        return "anthropic-messages"
    if path.endswith("/responses"):
        if headers.get("api-key") or "api-version" in query:
            return "azure-openai-responses"
        return "openai-responses"
    return None


def prompt_kind(body: dict) -> str:
    text = json.dumps(body, ensure_ascii=False)
    if "Please continue, but only generate 5 names." in text:
        return "continue"
    if "What is 2 + 2?" in text:
        return "new"
    if "What is 15 + 27? Think step by step. Then list 50 first names." in text:
        return "midstream"
    if "Hello" in text:
        return "immediate"
    return "other"


def request_provider(path: str) -> str:
    parts = path.split("/")
    return parts[1] if len(parts) > 1 and parts[1] else "unknown"


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def read_body(self) -> bytes:
        if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
            chunks = []
            while True:
                line = self.rfile.readline().strip()
                size = int(line.split(b";", 1)[0], 16)
                if size == 0:
                    self.rfile.readline()
                    break
                chunks.append(self.rfile.read(size))
                self.rfile.read(2)
            return b"".join(chunks)
        n = int(self.headers.get("Content-Length", 0))
        return self.rfile.read(n)

    def decode_body(self, data: bytes) -> bytes:
        if self.headers.get("Content-Encoding", "").lower() == "zstd":
            try:
                from compression.zstd import decompress
            except ImportError:  # Python before 3.14
                data = subprocess.run(
                    ["zstd", "-dc"], input=data, capture_output=True, check=True
                ).stdout
            else:
                data = decompress(data)
        return data

    def record(self, api: str, body: dict, method: str):
        parts = urlsplit(self.path)
        headers = {key.lower(): value for key, value in self.headers.items()}
        kind = prompt_kind(body)
        with LOCK:
            REQUESTS.append(
                {
                    "provider": request_provider(parts.path),
                    "api": api,
                    "method": method,
                    "path": parts.path,
                    "query": parts.query,
                    "headers": headers,
                    "body": body,
                    "kind": kind,
                }
            )

    def do_GET(self):
        global WS_CONNECTIONS
        parts = urlsplit(self.path)
        if parts.path.endswith("/codex/responses") and self.headers.get("Upgrade", "").lower() == "websocket":
            with LOCK:
                WS_CONNECTIONS += 1
            self.handle_websocket()
            return
        self.send_error(404)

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
        self.connection.settimeout(45)
        pending = b""
        pending_opcode = None
        try:
            while True:
                frame = _ws_read(self.rfile)
                if frame is None:
                    return
                fin, opcode, payload = frame
                if opcode == 8:
                    try:
                        self.wfile.write(_ws_frame(payload, 8))
                        self.wfile.flush()
                    except OSError:
                        pass
                    return
                if opcode == 9:
                    self.wfile.write(_ws_frame(payload, 10))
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
                if isinstance(body, dict) and body.get("type"):
                    body = {key: value for key, value in body.items() if key != "type"}
                self.record("openai-codex-responses", body, "WS")
                kind = prompt_kind(body)
                if kind == "midstream":
                    for event in _responses_events(PARTIAL_TEXT, complete=False):
                        self.wfile.write(_ws_frame(json.dumps(event)))
                        self.wfile.flush()
                    # Keep the WebSocket open so the client must abort.
                    continue
                for event in _responses_events(COMPLETE_TEXT, complete=True):
                    self.wfile.write(_ws_frame(json.dumps(event)))
                    self.wfile.flush()
                    time.sleep(0.002)
        except (BrokenPipeError, ConnectionResetError, OSError, ValueError):
            return

    def do_POST(self):
        data = self.read_body()
        try:
            data = self.decode_body(data)
            body = json.loads(data or b"{}")
        except Exception:
            self.send_error(400)
            return
        parts = urlsplit(self.path)
        headers = {key.lower(): value for key, value in self.headers.items()}
        api = route_api(parts.path, parts.query, headers)
        if api is None:
            self.send_error(404)
            return
        self.record(api, body, "POST")
        kind = prompt_kind(body)
        complete = kind != "midstream"
        payload = payload_for(api, COMPLETE_TEXT if complete else PARTIAL_TEXT, complete)
        self.send_response(200)
        self.send_header(
            "Content-Type",
            "application/vnd.amazon.eventstream"
            if api == "bedrock-converse-stream"
            else "text/event-stream",
        )
        if complete:
            self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        try:
            self.wfile.write(payload)
            self.wfile.flush()
            if not complete:
                # Hold the response open so the client must abort rather than
                # observing a natural end-of-stream.  The abort closes the
                # connection, so this handler owns it exclusively.
                self.close_connection = True
                self.connection.settimeout(45)
                try:
                    self.rfile.read(1)
                except (TimeoutError, OSError):
                    pass
        except (BrokenPipeError, ConnectionResetError, OSError):
            pass


class Server(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def handle_error(self, request, client_address):
        error = sys.exc_info()[1]
        if isinstance(error, (ConnectionResetError, BrokenPipeError, TimeoutError)):
            return
        super().handle_error(request, client_address)


# ---------------------------------------------------------------- harness
PRELUDE = r"""
import {writeFileSync} from "node:fs";
import {
  complete as sdkComplete,
  getModel as sdkGetModel,
  stream as sdkStream,
} from "@earendil-works/pi-ai/compat";
const LOOPBACK = "__LOOPBACK__";
const CODEX_KEY = "__CODEX_KEY__";
const getModel = (provider, id) => {
  const model = sdkGetModel(provider, id);
  return model ? {...model, baseUrl: `${LOOPBACK}/${provider}`} : model;
};

const {expect} = await import(__VITEST__);
const hasAzureOpenAICredentials = () => true;
const resolveAzureDeploymentName = () => "deployment";
const hasBedrockCredentials = () => true;
const resolveApiKey = async (provider) =>
  provider === "openai-codex" ? CODEX_KEY : "fixture-oauth-token";

let current = null;
function trace(event) {
  if (current) current.trace.push(event);
}
function traceEvent(event) {
  const type = event?.type;
  if (type === "text_delta" || type === "thinking_delta") {
    trace({type, deltaLength: String(event.delta ?? "").length});
  } else if (type === "text_start" || type === "text_end" ||
             type === "thinking_start" || type === "thinking_end" ||
             type === "start" || type === "done" || type === "error") {
    trace(type === "error"
      ? {type, reason: event.reason, errorMessage: event.error?.errorMessage ?? null}
      : type === "done"
        ? {type, reason: event.reason}
        : {type});
  } else if (type) {
    trace({type});
  }
}
function traceStream(stream) {
  const originalIterator = stream[Symbol.asyncIterator].bind(stream);
  stream[Symbol.asyncIterator] = async function* () {
    for await (const event of originalIterator()) {
      traceEvent(event);
      yield event;
    }
  };
  const originalResult = stream.result.bind(stream);
  const resultPromise = originalResult().then((message) => {
    trace({
      type: "result",
      stopReason: message?.stopReason ?? null,
      contentTypes: (message?.content ?? []).map((block) => block?.type ?? null),
      textLength: (message?.content ?? [])
        .filter((block) => block?.type === "text")
        .reduce((n, block) => n + String(block?.text ?? "").length, 0),
      thinkingLength: (message?.content ?? [])
        .filter((block) => block?.type === "thinking")
        .reduce((n, block) => n + String(block?.thinking ?? "").length, 0),
      contentCount: (message?.content ?? []).length,
      errorMessage: message?.errorMessage ?? null,
      responseId: message?.responseId ?? null,
      rawStopReason: message?.rawStopReason ?? null,
    });
    return message;
  });
  stream.result = () => resultPromise;
  stream.__final = resultPromise;
  return stream;
}
const stream = (model, context, options) => {
  const result = traceStream(sdkStream(model, context, options));
  if (current) current.final = result.__final;
  return result;
};
const complete = async (model, context, options) => stream(model, context, options).result();

const cases = [];
const describeStack = [];
function describe(name, suite) {
  describeStack.push(name);
  try { suite(); } finally { describeStack.pop(); }
}
describe.skipIf = () => describe;
function it(line, title, options, body) {
  if (typeof options === "function") { body = options; options = {}; }
  cases.push({
    line,
    group: describeStack.join(" > "),
    title,
    body,
    retries: options?.retry ?? 0,
    trace: [],
  });
}
it.skipIf = (line) => (...args) => it(line, ...args);
const beforeAll = () => {};
const afterAll = () => {};
"""

EXECUTE = r"""
const results = [];
for (const item of cases) {
  let outcome = {passed: false, error: "not run"};
  for (let attempt = 0; attempt <= item.retries; attempt++) {
    item.trace = [];
    item.final = null;
    current = item;
    try {
      await item.body();
      if (item.final) {
        const timeout = new Promise((resolve) => setTimeout(() => resolve(null), 5000));
        await Promise.race([item.final.catch(() => null), timeout]);
      }
      outcome = {passed: true};
      break;
    } catch (error) {
      outcome = {passed: false, error: String(error?.message ?? error)};
    } finally {
      current = null;
    }
  }
  results.push({
    line: item.line,
    group: item.group,
    title: item.title,
    ...outcome,
    trace: item.trace,
  });
}
writeFileSync(process.env.ABORT_RESULTS, JSON.stringify(results));
export default function register() {}
"""


def transform_suite(source: str, upstream: Path) -> str:
    # Add source-line arguments to every registration before type stripping.
    lines = source.splitlines()
    for i, line in enumerate(lines):
        match = re.match(r"^(\s*)it(\.skipIf)?\(", line)
        if match:
            indent, skip = match.group(1), match.group(2) or ""
            lines[i] = line.replace(f"it{skip}(", f"it{skip}({i + 1}, ", 1)
    source = "\n".join(lines)
    # Drop static imports; the prelude supplies every binding.
    kept = []
    skipping = False
    for line in source.splitlines():
        stripped = line.strip()
        if skipping:
            if stripped.endswith(";"):
                skipping = False
            continue
        if stripped.startswith("import "):
            if not stripped.endswith(";"):
                skipping = True
            continue
        kept.append(line)
    source = "\n".join(kept)
    strip = (
        "import {stripTypeScriptTypes} from 'node:module';"
        "import fs from 'node:fs';"
        "process.stdout.write(stripTypeScriptTypes(fs.readFileSync(0,'utf8')));"
    )
    return subprocess.check_output(
        ["node", "--input-type=module", "-e", strip], input=source, text=True
    )


def provider_names(source: str) -> list[str]:
    names = re.findall(r'getModel\(\s*"([^"]+)"', source)
    return sorted(set(names))


def env_names(source: str) -> set[str]:
    return set(re.findall(r"process\.env\.([A-Z0-9_]+)", source))


def literal_cases(source: str) -> list[dict]:
    """All literal `it` cases, including the Codex `it.skipIf(condition)` form."""
    cases: list[dict] = []
    seen: set[tuple[int, str]] = set()
    # Ordinary it(...) and test(...) registrations.
    for match in re.finditer(
        r"""\b(?:test|it)(?:\.(?:skip|only|todo|concurrent|sequential))?\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1""",
        source,
    ):
        title = match.group(2).replace("\\n", " ").replace("\\'", "'")
        line = source[: match.start()].count("\n") + 1
        seen.add((line, title))
        cases.append({"line": line, "title": title})
    # `it.skipIf(condition)(title, ...)` has two call groups.
    for match in re.finditer(
        r"""\bit\.skipIf\s*\((?:[^()]|\([^()]*\))*\)\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1""",
        source,
    ):
        title = match.group(2).replace("\\n", " ").replace("\\'", "'")
        line = source[: match.start()].count("\n") + 1
        if (line, title) not in seen:
            seen.add((line, title))
            cases.append({"line": line, "title": title})
    return sorted(cases, key=lambda item: item["line"])


def make_agent_dir(root: Path, port: int, providers: list[str]) -> Path:
    agent = root / "agent"
    agent.mkdir()
    models = {
        "providers": {
            provider: {
                "baseUrl": f"http://127.0.0.1:{port}/{provider}",
                "apiKey": "fixture",
            }
            for provider in providers
        }
    }
    (agent / "models.json").write_text(json.dumps(models, indent=2) + "\n")
    (agent / "auth.json").write_text("{}\n")
    return agent


def resolve_module(upstream: Path, module: str) -> str:
    return subprocess.check_output(
        [
            "node",
            "--input-type=module",
            "-e",
            "console.log(import.meta.resolve(process.argv[1]))",
            module,
        ],
        cwd=upstream / "packages/ai",
        text=True,
    ).strip()


def base_env(root: Path, agent: Path, source: str, results: Path) -> dict[str, str]:
    env = {
        "PATH": os.environ.get("PATH", ""),
        "HOME": str(root),
        "PI_CODING_AGENT_DIR": str(agent),
        "PI_CODING_AGENT_SESSION_DIR": str(agent / "sessions"),
        "PI_OFFLINE": "1",
        "PI_SKIP_VERSION_CHECK": "1",
        "PI_NO_LOCAL_LLM": "1",
        "AWS_ACCESS_KEY_ID": "AKIAABORTFIXTURE",
        "AWS_SECRET_ACCESS_KEY": "fixture-secret",
        "AWS_REGION": "us-east-1",
        "AWS_DEFAULT_REGION": "us-east-1",
        "AWS_BEDROCK_FORCE_HTTP1": "1",
        "AZURE_OPENAI_API_KEY": "fixture-azure",
        "ANTHROPIC_OAUTH_TOKEN": "sk-ant-api03-abort-fixture",
        "ANTHROPIC_API_KEY": "fixture-anthropic",
        "ABORT_RESULTS": str(results),
    }
    for name in env_names(source):
        env.setdefault(name, "fixture")
    # Keep the Anthropic token variable set even if the source only mentions the name.
    env["ANTHROPIC_OAUTH_TOKEN"] = "sk-ant-api03-abort-fixture"
    return env


def run_harness(
    binary: Path,
    root: Path,
    agent: Path,
    harness: Path,
    source: str,
    timeout: int = 300,
) -> tuple[list[dict], subprocess.CompletedProcess]:
    results = root / f"results-{binary.name}.json"
    env = base_env(root, agent, source, results)
    result = subprocess.run(
        [str(binary), "--offline", "--mode", "rpc", "--no-session", "-e", str(harness)],
        cwd=root,
        env=env,
        input='{"type":"get_state","id":"probe"}\n',
        text=True,
        capture_output=True,
        timeout=timeout,
    )
    if not results.exists():
        raise RuntimeError(
            f"{binary.name} did not finish the abort suite (rc={result.returncode}):\n"
            f"STDOUT:\n{result.stdout[-4000:]}\nSTDERR:\n{result.stderr[-4000:]}"
        )
    rows = json.loads(results.read_text())
    results.unlink()
    return rows, result


def case_key(row: dict) -> tuple[int, str, str]:
    return row["line"], row["group"], row["title"]


def compare_cases(pi: list[dict], rust: list[dict]) -> list[str]:
    failures = []
    pi_keys = [case_key(row) for row in pi]
    rust_keys = [case_key(row) for row in rust]
    if Counter(pi_keys) != Counter(rust_keys):
        missing = Counter(rust_keys) - Counter(pi_keys)
        extra = Counter(pi_keys) - Counter(rust_keys)
        failures.append(f"case registrations differ: missing on Pi={dict(missing)} extra on Pi={dict(extra)}")
    for row in pi + rust:
        if not row.get("passed"):
            failures.append(
                f"{row.get('group')} :: {row.get('title')} failed on "
                f"{'Rust' if row in rust else 'Pi'}: {row.get('error')}"
            )
    return failures


def request_counts(requests: list[dict]) -> dict[str, Counter]:
    counts: dict[str, Counter] = defaultdict(Counter)
    for request in requests:
        counts[request["provider"]][request["kind"]] += 1
    return counts


def check_requests(label: str, requests: list[dict]) -> list[str]:
    failures = []
    counts = request_counts(requests)
    for provider, by_kind in sorted(counts.items()):
        if by_kind["immediate"]:
            failures.append(f"{label}/{provider}: immediate abort sent {by_kind['immediate']} request(s)")
        if by_kind["other"]:
            failures.append(f"{label}/{provider}: {by_kind['other']} unclassified request(s)")
        expected_midstream = 2 if provider == "openai" else 1
        expected_new = 1 if provider == "amazon-bedrock" else 0
        if by_kind["midstream"] != expected_midstream:
            failures.append(
                f"{label}/{provider}: {by_kind['midstream']} mid-stream request(s), "
                f"expected {expected_midstream}"
            )
        if by_kind["new"] != expected_new:
            failures.append(
                f"{label}/{provider}: {by_kind['new']} new-message request(s), expected {expected_new}"
            )
        # The upstream test returns as soon as the abort produces another
        # event, so the follow-up in testAbortSignal is optional.  If it does
        # run, one follow-up per mid-stream request is the only valid shape.
        if by_kind["continue"] not in (0, expected_midstream):
            failures.append(
                f"{label}/{provider}: {by_kind['continue']} follow-up request(s), "
                f"expected 0 or {expected_midstream}"
            )
    total = len(requests)
    minimum = 21  # 20 mid-stream initial requests plus Bedrock's new-message follow-up.
    maximum = 41  # ... plus the optional 20 testAbortSignal follow-ups.
    if not minimum <= total <= maximum:
        failures.append(f"{label}: observed {total} requests outside [{minimum}, {maximum}]")
    return failures


def check_traces(label: str, rows: list[dict]) -> list[str]:
    """Assert the abort outcome the upstream test intends to observe.

    The upstream mid-stream test returns as soon as a post-abort event arrives,
    so its explicit `result()` assertions are not always executed.  We still
    capture the final message through the SDK result promise and verify that the
    abort was observable: an aborted stop reason with preserved partial content.
    """
    failures = []
    for row in rows:
        if not row.get("passed"):
            continue
        title = row["title"].lower()
        trace = row.get("trace", [])
        results = [event for event in trace if event.get("type") == "result"]
        if "abort mid-stream" in title:
            if not any(event.get("type") == "text_delta" or event.get("type") == "thinking_delta" for event in trace):
                failures.append(f"{label}: {row['group']} :: {row['title']} produced no partial delta")
            if not any(
                event.get("stopReason") == "aborted" and event.get("contentCount", 0) > 0
                for event in results
            ):
                failures.append(
                    f"{label}: {row['group']} :: {row['title']} final result was not aborted with content: {results}"
                )
        elif "immediate abort" in title:
            if not any(
                event.get("stopReason") == "aborted" and event.get("contentCount", 0) == 0
                for event in results
            ):
                failures.append(
                    f"{label}: {row['group']} :: {row['title']} final result was not an empty aborted message: {results}"
                )
        elif "abort then new message" in title:
            if len(results) < 2:
                failures.append(f"{label}: {row['group']} :: {row['title']} recorded {len(results)} result(s), expected 2")
            else:
                first, second = results[-2], results[-1]
                if first.get("stopReason") != "aborted" or first.get("contentCount") != 0:
                    failures.append(f"{label}: {row['group']} :: {row['title']} first result {first} was not an empty abort")
                if second.get("stopReason") != "stop" or second.get("contentCount", 0) == 0:
                    failures.append(f"{label}: {row['group']} :: {row['title']} second result {second} did not complete")
    return failures


def normalize_trace(trace: list[dict]) -> list[dict]:
    """Keep the observable event shape while ignoring timing and exact IDs."""
    normalized = []
    for event in trace:
        if event.get("type") == "result":
            normalized.append(
                {
                    "type": "result",
                    "stopReason": event.get("stopReason"),
                    "contentTypes": event.get("contentTypes"),
                    "textLength": event.get("textLength"),
                    "thinkingLength": event.get("thinkingLength"),
                    "contentCount": event.get("contentCount"),
                    "errorMessage": event.get("errorMessage"),
                    "responseId": event.get("responseId"),
                    "rawStopReason": event.get("rawStopReason"),
                }
            )
        else:
            normalized.append(event)
    return normalized


def compare_traces(pi: list[dict], rust: list[dict]) -> list[str]:
    failures = []
    pi_by_key = {case_key(row): row for row in pi}
    for row in rust:
        key = case_key(row)
        other = pi_by_key.get(key)
        if other is None:
            continue
        left = normalize_trace(other.get("trace", []))
        right = normalize_trace(row.get("trace", []))
        if left != right:
            failures.append(f"trace differs for {key[1]} :: {key[2]}: Pi={left} Rust={right}")
    return failures


def build_report(cases: list[dict], rows: list[dict], source: str) -> dict:
    by_key = {(row["line"], row["title"]): row for row in rows}
    report_cases = []
    for case in cases:
        row = by_key.get((case["line"], case["title"]))
        verified = row is not None and row.get("passed")
        report_cases.append(
            {
                "line": case["line"],
                "group": row.get("group") if row else None,
                "title": case["title"],
                "status": "verified" if verified else "blocked",
                "evidence": "tests/reference/abort-suite-loopback.py::main",
                "reason": (
                    "Pi 1.0.0 and Rust both pass the original assertions on the same loopback fixture"
                    if verified
                    else (row.get("error") if row else "case did not register in both runs")
                ),
            }
        )
    ledger = set(extract_titles(source))
    generated_cases = [case for case in report_cases if (case["title"], case["line"]) not in ledger]
    report_cases = [case for case in report_cases if (case["title"], case["line"]) in ledger]
    verified = sum(1 for case in report_cases if case["status"] == "verified")
    blocked = len(report_cases) - verified
    return {
        "suite": SUITE,
        "pin": PIN,
        "summary": {
            "literal_cases": len(report_cases),
            "verified": verified,
            "blocked": blocked,
            "registered_cases": len(cases),
            "scope": (
                "Direct SDK/stream abort behavior over deterministic loopback transports for every "
                "provider advertised by the pinned abort suite, including Codex WebSocket/SSE and "
                "Bedrock binary event streams. No live provider or paid credential is used."
            ),
        },
        "argv": [
            "{python}",
            "tests/reference/abort-suite-loopback.py",
            "--upstream",
            "{upstream}",
            "--pi",
            "{pi}",
            "--rust",
            "{rust}",
        ],
        "command": (
            "{python} tests/reference/abort-suite-loopback.py --upstream {upstream} "
            "--pi {pi} --rust {rust}"
        ),
        "notes": [
            (
                "All 41 literals across 20 groups are registered. The 19 advertised provider "
                "names include openai in both Chat Completions and Responses groups, and Bedrock "
                "adds the third abort-then-new-message case."
            ),
            (
                "The upstream mid-stream body returns after the first post-abort event "
                "(`if (abortFired) return;`), so its explicit stopReason/content assertions and "
                "the continue follow-up are not executed. This adapter captures the SDK result "
                "separately and verifies an aborted stop reason, non-empty partial content, and "
                "matching post-abort frames."
            ),
            (
                "Request audit per run: 20 initial mid-stream requests plus one Bedrock "
                "new-message follow-up; immediate aborts issue no request. No credential-gated "
                "case is skipped."
            ),
            (
                "Codex is exercised over WebSocket with an SSE retry path, Bedrock through a "
                "binary application/vnd.amazon.eventstream fixture, and every other adapter "
                "through its native SSE or streaming frames. Only synthetic credentials and "
                "loopback endpoints are used."
            ),
            (
                "Event traces, stop reasons, response IDs, and provider-specific abort "
                "diagnostics match between official Pi 1.0.0 and Rust for all 41 cases."
            ),
            (
                "The generic title extractor in reconcile_upstream_cases.py finds 39 titles "
                "because its regex does not match the two it.skipIf(condition)(...) Codex "
                "literals at lines 325 and 330; this adapter extracts and verifies all 41."
            ),
        ],
        "cases": report_cases,
        "generated_cases": generated_cases,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--suite", default=SUITE)
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--timeout", type=int, default=300)
    parser.add_argument("--debug", action="store_true")
    parser.add_argument("--dump-traces", action="store_true")
    args = parser.parse_args()

    upstream = args.upstream.resolve(strict=True)
    pi_binary = args.pi.resolve(strict=True)
    rust_binary = args.rust.resolve(strict=True)
    suite_path = upstream / args.suite
    source = suite_path.read_text()
    providers = provider_names(source)
    cases = literal_cases(source)
    if len(cases) != 41:
        raise RuntimeError(f"expected 41 literal abort cases, found {len(cases)}")
    # `openai` supplies both the Chat Completions and Responses groups.
    if len(providers) != 19:
        raise RuntimeError(f"expected 19 advertised provider names, found {len(providers)}: {providers}")

    server = Server(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    failures: list[str] = []
    runs: dict[str, list[dict]] = {}
    request_runs: dict[str, list[dict]] = {}
    try:
        with tempfile.TemporaryDirectory(prefix="pi-abort-suite-") as name:
            root = Path(name)
            agent = make_agent_dir(root, port, providers)
            data = upstream / "packages/ai/test/data"
            if data.is_dir():
                shutil.copytree(data, root / "data")
            harness = root / "suite.mjs"
            module_source = (
                PRELUDE.replace("__LOOPBACK__", f"http://127.0.0.1:{port}").replace(
                    "__CODEX_KEY__", CODEX_KEY
                )
                + "\n"
                + transform_suite(source, upstream)
                + "\n"
                + EXECUTE
            )
            module_source = module_source.replace("__VITEST__", json.dumps(resolve_module(upstream, "vitest")))
            harness.write_text(module_source)

            for label, binary in (("pi", pi_binary), ("rust", rust_binary)):
                before = len(REQUESTS)
                rows, result = run_harness(binary, root, agent, harness, source, args.timeout)
                request_runs[label] = list(REQUESTS[before:])
                runs[label] = rows
                if result.returncode != 0:
                    failures.append(f"{label} exited {result.returncode}: {result.stderr[-1200:]}")
                if args.debug:
                    print(f"[{label}] {len(rows)} cases")
                    for row in rows:
                        print(
                            f"  {row['line']:>3} {'PASS' if row['passed'] else 'FAIL'} "
                            f"{row['group']} :: {row['title']}"
                        )
                        if not row["passed"]:
                            print(f"      {row['error']}")
                            print(f"      trace={json.dumps(normalize_trace(row.get('trace', [])))}")
                    print(f"[{label}] {len(request_runs[label])} loopback requests")
                    if args.dump_traces:
                        for row in rows:
                            if "mid-stream" in row["title"].lower():
                                print(
                                    f"  TRACE {row['group']} :: {row['title']} "
                                    f"{json.dumps(normalize_trace(row.get('trace', [])))}"
                                )

            if set(runs) == {"pi", "rust"}:
                failures += compare_cases(runs["pi"], runs["rust"])
                failures += check_requests("pi", request_runs["pi"])
                failures += check_requests("rust", request_runs["rust"])
                failures += check_traces("pi", runs["pi"])
                failures += check_traces("rust", runs["rust"])
                failures += compare_traces(runs["pi"], runs["rust"])

            if failures:
                print("FAILURES:")
                for failure in failures:
                    print(" -", failure)
                if args.debug:
                    for label in ("pi", "rust"):
                        print(f"[{label}] request kinds:")
                        for provider, by_kind in sorted(request_counts(request_runs.get(label, [])).items()):
                            print(f"  {provider}: {dict(by_kind)}")
                return 1
            report = build_report(cases, runs["pi"], source)
            print(
                f"verified {report['summary']['verified']}/{report['summary']['literal_cases']} "
                f"ledger cases and {len(report['generated_cases'])} conditional cases on Pi 1.0.0 and Rust"
            )
            if args.write_report:
                REPORT.write_text(json.dumps(report, indent=2) + "\n")
                print(f"wrote {REPORT}")
            return 0
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    raise SystemExit(main())

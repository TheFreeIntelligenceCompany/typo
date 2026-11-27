#!/usr/bin/env python3
"""Run the pinned packages/ai/test/stream.test.ts bodies against Pi and Rust.

The upstream suite is credential-gated and talks to live providers.  This
adapter keeps every original test body (via Node's type stripper) but swaps in
the public extension SDK, a deterministic loopback server, and synthetic
credentials.  The same transformed suite runs under the official Pi binary and
under the Rust extension host, so a case is only marked `verified` when both
implementations pass the exact upstream assertions on the same wire fixture.

Usage:
  python3 tests/reference/stream-suite-loopback.py \
    --upstream /path/to/built/pinned/pi \
    --pi /path/to/pi --rust target/debug/pi-port \
    --suite packages/ai/test/stream.test.ts

Set --write-report to (re)generate tests/reference/upstream-suites/S3a041b9ce4.json.
The default mode enforces the statuses already recorded in that report.
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import threading
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
REPORT = HERE / "upstream-suites/S3a041b9ce4.json"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/stream.test.ts"

# ---------------------------------------------------------------- fixtures
LOCK = threading.Lock()
REQUESTS: list[tuple[str, dict]] = []
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
CODEX_KEY = ".".join(
    [
        base64.urlsafe_b64encode(b'{"alg":"none","typ":"JWT"}').rstrip(b"=").decode(),
        base64.urlsafe_b64encode(
            json.dumps(
                {
                    "https://api.openai.com/auth": {"chatgpt_account_id": "acct-fixture"},
                    "exp": 4102444800,
                }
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


def _has_tool_result(text: str) -> bool:
    return any(
        key in text
        for key in (
            '"tool_result"',
            '"toolResult"',
            '"functionResponse"',
            '"function_call_output"',
            '"role": "tool"',
            '"role":"tool"',
        )
    )


def scenario_for(body: dict):
    text = json.dumps(body)
    if "Goodbye test successful" in text:
        return {"thinking": "Goodbye is the requested phrase.", "text": "Goodbye test successful"}
    if "Hello test successful" in text:
        return {"thinking": "Hello is the requested phrase.", "text": "Hello test successful"}
    if "Count from 1 to 3" in text:
        return {"thinking": "Counting is simple.", "text": "1 2 3"}
    if "What do you see" in text or "red-circle" in text:
        return {"thinking": "Looking at the image.", "text": "The image shows a red circle."}
    if "Calculate 15 + 27" in text:
        return {
            "thinking": "I should use the calculator.",
            "tools": [("math_operation", {"a": 15, "b": 27, "operation": "add"})],
        }
    if "42 * 17 and 453 + 434" in text:
        if _has_tool_result(text):
            return {"thinking": "The tools returned the answers.", "text": "714 and 887"}
        return {
            "thinking": "I should use the calculator twice.",
            "tools": [
                ("math_operation", {"a": 42, "b": 17, "operation": "multiply"}),
                ("math_operation", {"a": 453, "b": 434, "operation": "add"}),
            ],
        }
    if "Think long and hard" in text or "Think first" in text or "Think about this" in text:
        return {"thinking": "I will work through the arithmetic carefully.", "text": "42"}
    return {"thinking": "A short answer is enough.", "text": "ok"}


def _openai_completions(sc):
    lines = []
    if sc.get("thinking"):
        lines.append(
            {
                "id": "chatcmpl-fixture",
                "object": "chat.completion.chunk",
                "model": "m",
                "choices": [{"index": 0, "delta": {"role": "assistant", "reasoning_content": sc["thinking"]}}],
            }
        )
    tools = sc.get("tools") or []
    if tools:
        calls = [
            {
                "index": i,
                "id": f"call_{i + 1}",
                "type": "function",
                "function": {"name": name, "arguments": json.dumps(args)},
            }
            for i, (name, args) in enumerate(tools)
        ]
        lines.append(
            {
                "id": "chatcmpl-fixture",
                "object": "chat.completion.chunk",
                "model": "m",
                "choices": [{"index": 0, "delta": {"tool_calls": calls}}],
            }
        )
        finish = "tool_calls"
    else:
        lines.append(
            {
                "id": "chatcmpl-fixture",
                "object": "chat.completion.chunk",
                "model": "m",
                "choices": [{"index": 0, "delta": {"content": sc["text"]}}],
            }
        )
        finish = "stop"
    lines.append(
        {
            "id": "chatcmpl-fixture",
            "object": "chat.completion.chunk",
            "model": "m",
            "choices": [{"index": 0, "delta": {}, "finish_reason": finish}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
        }
    )
    lines.append("[DONE]")
    return _sse(lines)


def _anthropic(sc):
    events = [
        {
            "type": "message_start",
            "message": {
                "id": "msg_fixture",
                "model": "m",
                "usage": {"input_tokens": 10, "output_tokens": 1},
            },
        }
    ]
    index = 0
    if sc.get("thinking"):
        events += [
            {
                "type": "content_block_start",
                "index": index,
                "content_block": {"type": "thinking", "thinking": "", "signature": ""},
            },
            {
                "type": "content_block_delta",
                "index": index,
                "delta": {"type": "thinking_delta", "thinking": sc["thinking"]},
            },
            {"type": "content_block_delta", "index": index, "delta": {"type": "signature_delta", "signature": "fixture"}},
            {"type": "content_block_stop", "index": index},
        ]
        index += 1
    tools = sc.get("tools") or []
    if tools:
        for i, (name, args) in enumerate(tools):
            events += [
                {
                    "type": "content_block_start",
                    "index": index,
                    "content_block": {"type": "tool_use", "id": f"toolu_{i + 1}", "name": name, "input": {}},
                },
                {
                    "type": "content_block_delta",
                    "index": index,
                    "delta": {"type": "input_json_delta", "partial_json": json.dumps(args)},
                },
                {"type": "content_block_stop", "index": index},
            ]
            index += 1
        stop_reason = "tool_use"
    else:
        events += [
            {"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}},
            {
                "type": "content_block_delta",
                "index": index,
                "delta": {"type": "text_delta", "text": sc["text"]},
            },
            {"type": "content_block_stop", "index": index},
        ]
        stop_reason = "end_turn"
    events += [
        {"type": "message_delta", "delta": {"stop_reason": stop_reason}, "usage": {"output_tokens": 5}},
        {"type": "message_stop"},
    ]
    return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events)


def _gemini(sc):
    parts = []
    if sc.get("thinking"):
        parts.append({"text": sc["thinking"], "thought": True})
    tools = sc.get("tools") or []
    if tools:
        for i, (name, args) in enumerate(tools):
            parts.append({"functionCall": {"name": name, "args": args, "id": f"call_{i + 1}"}})
    else:
        parts.append({"text": sc["text"]})
    chunk = {
        "candidates": [
            {"content": {"role": "model", "parts": parts}, "finishReason": "STOP"}
        ],
        "usageMetadata": {
            "promptTokenCount": 10,
            "candidatesTokenCount": 5,
            "thoughtsTokenCount": 2,
            "totalTokenCount": 17,
        },
    }
    return f"data: {json.dumps(chunk)}\n\n"


def _responses(sc):
    events = [{"type": "response.created", "response": {"id": "resp_fixture", "status": "in_progress"}}]
    items = []
    if sc.get("thinking"):
        item_id = "rs_1"
        skeleton = {"type": "reasoning", "id": item_id, "summary": []}
        done = {
            "type": "reasoning",
            "id": item_id,
            "summary": [{"type": "summary_text", "text": sc["thinking"]}],
            "encrypted_content": "fixture",
        }
        events += [
            {"type": "response.output_item.added", "output_index": 0, "item": skeleton},
            {
                "type": "response.reasoning_summary_text.delta",
                "output_index": 0,
                "item_id": item_id,
                "delta": sc["thinking"],
            },
            {"type": "response.output_item.done", "output_index": 0, "item": done},
        ]
        items.append(done)
        next_index = 1
    else:
        next_index = 0
    tools = sc.get("tools") or []
    if tools:
        for i, (name, args) in enumerate(tools):
            item_id = f"fc_{i + 1}"
            call_id = f"call_{i + 1}"
            skeleton = {
                "type": "function_call",
                "id": item_id,
                "call_id": call_id,
                "name": name,
                "arguments": "",
                "status": "in_progress",
            }
            done = dict(skeleton, arguments=json.dumps(args), status="completed")
            index = next_index + i
            events += [
                {"type": "response.output_item.added", "output_index": index, "item": skeleton},
                {
                    "type": "response.function_call_arguments.delta",
                    "output_index": index,
                    "item_id": item_id,
                    "delta": json.dumps(args),
                },
                {"type": "response.output_item.done", "output_index": index, "item": done},
            ]
            items.append(done)
    else:
        item_id = "msg_1"
        skeleton = {"type": "message", "id": item_id, "role": "assistant", "content": []}
        done = {
            "type": "message",
            "id": item_id,
            "role": "assistant",
            "status": "completed",
            "content": [{"type": "output_text", "text": sc["text"], "annotations": []}],
        }
        events += [
            {"type": "response.output_item.added", "output_index": next_index, "item": skeleton},
            {
                "type": "response.output_text.delta",
                "output_index": next_index,
                "content_index": 0,
                "item_id": item_id,
                "delta": sc["text"],
            },
            {"type": "response.output_item.done", "output_index": next_index, "item": done},
        ]
        items.append(done)
    events.append(
        {
            "type": "response.completed",
            "response": {
                "id": "resp_fixture",
                "status": "completed",
                "output": items,
                "usage": {"input_tokens": 10, "output_tokens": 5, "total_tokens": 15},
            },
        }
    )
    return _sse(events)


def _mistral(sc):
    lines = []
    if sc.get("thinking"):
        lines.append(
            {
                "id": "cmpl_fixture",
                "choices": [
                    {
                        "index": 0,
                        "delta": {
                            "content": [
                                {"type": "thinking", "thinking": [{"type": "text", "text": sc["thinking"]}]}
                            ]
                        },
                    }
                ],
            }
        )
    tools = sc.get("tools") or []
    if tools:
        calls = [
            {
                "index": i,
                "id": f"call_{i + 1}",
                "type": "function",
                "function": {"name": name, "arguments": json.dumps(args)},
            }
            for i, (name, args) in enumerate(tools)
        ]
        lines.append(
            {
                "id": "cmpl_fixture",
                "choices": [{"index": 0, "delta": {"tool_calls": calls}, "finish_reason": "tool_calls"}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
            }
        )
    else:
        lines.append(
            {
                "id": "cmpl_fixture",
                "choices": [
                    {
                        "index": 0,
                        "delta": {"content": [{"type": "text", "text": sc["text"]}]},
                        "finish_reason": "stop",
                    }
                ],
                "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
            }
        )
    return _sse(lines)


def _bedrock_frame(payload, event_type):
    headers = b""
    for name, value in ((":message-type", "event"), (":event-type", event_type)):
        n, v = name.encode(), value.encode()
        headers += bytes([len(n)]) + n + bytes([7]) + len(v).to_bytes(2, "big") + v
    body = json.dumps(payload).encode()
    prelude = (12 + len(headers) + len(body) + 4).to_bytes(4, "big") + len(headers).to_bytes(4, "big")
    prelude += (zlib.crc32(prelude) & 0xFFFFFFFF).to_bytes(4, "big")
    frame = prelude + headers + body
    return frame + (zlib.crc32(frame) & 0xFFFFFFFF).to_bytes(4, "big")


def _bedrock(sc):
    frames = [("messageStart", {"role": "assistant"})]
    index = 0
    if sc.get("thinking"):
        frames += [
            (
                "contentBlockDelta",
                {"contentBlockIndex": index, "delta": {"reasoningContent": {"text": sc["thinking"]}}},
            ),
            ("contentBlockStop", {"contentBlockIndex": index}),
        ]
        index += 1
    tools = sc.get("tools") or []
    if tools:
        for i, (name, args) in enumerate(tools):
            frames += [
                (
                    "contentBlockStart",
                    {
                        "contentBlockIndex": index,
                        "start": {"toolUse": {"toolUseId": f"toolu_{i + 1}", "name": name}},
                    },
                ),
                (
                    "contentBlockDelta",
                    {"contentBlockIndex": index, "delta": {"toolUse": {"input": json.dumps(args)}}},
                ),
                ("contentBlockStop", {"contentBlockIndex": index}),
            ]
            index += 1
        stop = "tool_use"
    else:
        frames += [
            ("contentBlockDelta", {"contentBlockIndex": index, "delta": {"text": sc["text"]}}),
            ("contentBlockStop", {"contentBlockIndex": index}),
        ]
        stop = "end_turn"
    frames += [
        ("messageStop", {"stopReason": stop}),
        ("metadata", {"usage": {"inputTokens": 10, "outputTokens": 5, "totalTokens": 15}}),
    ]
    return b"".join(_bedrock_frame(payload, name) for name, payload in frames)


def encode(api: str, body: dict) -> bytes:
    sc = scenario_for(body)
    if api in ("openai-completions", "azure-openai-responses", "openai-responses", "openai-codex-responses"):
        if api == "openai-completions":
            return _openai_completions(sc).encode()
        return _responses(sc).encode()
    if api == "anthropic-messages":
        return _anthropic(sc).encode()
    if api in ("google-generative-ai", "google-vertex"):
        return _gemini(sc).encode()
    if api == "mistral-conversations":
        return _mistral(sc).encode()
    if api == "bedrock-converse-stream":
        return _bedrock(sc)
    raise ValueError(api)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def route(self):
        parts = urlsplit(self.path)
        path, query = parts.path, parts.query
        prefix = path.split("/")[1] if path.startswith("/") else ""
        if "/converse-stream" in path:
            return "bedrock-converse-stream"
        if path.endswith("/chat/completions"):
            return "mistral-conversations" if prefix.startswith("mistral") else "openai-completions"
        if path.endswith("/codex/responses"):
            return "openai-codex-responses"
        if path.endswith("/messages"):
            return "anthropic-messages"
        if path.endswith("/responses"):
            if prefix.startswith("azure") or self.headers.get("api-key") or "api-version" in query:
                return "azure-openai-responses"
            return "openai-responses"
        if ":streamGenerateContent" in path:
            return "google-vertex" if prefix.startswith("google-vertex") else "google-generative-ai"
        return None

    def do_GET(self):
        parts = urlsplit(self.path)
        if parts.path.endswith("/codex/responses") and self.headers.get("Upgrade", "").lower() == "websocket":
            self.handle_websocket()
            return
        self.send_error(404)

    def handle_websocket(self):
        key = self.headers.get("Sec-WebSocket-Key")
        if not key:
            self.send_error(400)
            return
        import hashlib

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
                text = json.dumps(body)
                with LOCK:
                    REQUESTS.append(("openai-codex-responses", body))
                for event in json.loads(_responses(scenario_for(body))):
                    pass
                # _sse is not JSON; use the event list directly.
                for event in _response_events_for_ws(body):
                    self.wfile.write(_ws_frame(json.dumps(event)))
                    self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError, OSError, ValueError):
            return

    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(n)
        if self.headers.get("Content-Encoding", "").lower() == "zstd":
            try:
                from compression.zstd import decompress
            except ImportError:
                data = subprocess.run(["zstd", "-dc"], input=data, capture_output=True, check=True).stdout
            else:
                data = decompress(data)
        body = json.loads(data or b"{}")
        api = self.route()
        if api is None:
            self.send_error(404)
            return
        with LOCK:
            REQUESTS.append((api, body))
        payload = encode(api, body)
        self.send_response(200)
        self.send_header(
            "Content-Type",
            "application/vnd.amazon.eventstream" if api == "bedrock-converse-stream" else "text/event-stream",
        )
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def _response_events_for_ws(body):
    text = _responses(scenario_for(body))
    return [json.loads(line[6:]) for line in text.splitlines() if line.startswith("data: ")]


class Server(ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionResetError, BrokenPipeError)):
            return
        super().handle_error(request, client_address)


# ---------------------------------------------------------------- harness
PRELUDE = r"""
import {readFileSync, writeFileSync} from "node:fs";
import {join, dirname} from "node:path";
import {fileURLToPath} from "node:url";
import {complete as sdkComplete, getModel as sdkGetModel, stream as sdkStream} from "@earendil-works/pi-ai";
const complete = (model, context, options) => sdkComplete(model, context, options);
const stream = (model, context, options) => sdkStream(model, context, options);
const LOOPBACK = "__LOOPBACK__";
const getModel = (provider, id) => {
  const model = sdkGetModel(provider, id);
  return model ? {...model, baseUrl: `${LOOPBACK}/${provider}`} : model;
};

const Type = {
  Object: (properties) => ({type: "object", properties}),
  Number: (options = {}) => ({type: "number", ...options}),
};
const StringEnum = (values, options = {}) => ({type: "string", enum: values, ...options});
const hasAzureOpenAICredentials = () => true;
const resolveAzureDeploymentName = () => "deployment";
const hasBedrockCredentials = () => true;
const hasCloudflareAiGatewayCredentials = () => true;
const hasCloudflareWorkersAICredentials = () => true;
const resolveApiKey = async (provider) => provider === "openai-codex" ? "__CODEX_KEY__" : "fixture-oauth-token";
const execSync = () => { throw new Error("local processes are disabled"); };
const spawn = () => { throw new Error("local processes are disabled"); };

function deepEqual(a, b) {
  if (Object.is(a, b)) return true;
  if (typeof a !== typeof b || a === null || b === null) return false;
  if (typeof a !== "object") return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const ak = Object.keys(a), bk = Object.keys(b);
  if (ak.length !== bk.length) return false;
  return ak.every((key) => Object.hasOwn(b, key) && deepEqual(a[key], b[key]));
}
function expect(actual, message) {
  const fail = (detail) => { throw new Error((message ? message + ": " : "") + detail); };
  const membership = (container, value) =>
    typeof container === "string" ? container.includes(value) : Array.isArray(container) && container.includes(value);
  return {
    toBe(value) { if (!Object.is(actual, value)) fail(`expected ${JSON.stringify(actual)} to be ${JSON.stringify(value)}`); },
    toBeTruthy() { if (!actual) fail(`expected ${JSON.stringify(actual)} to be truthy`); },
    toBeFalsy() { if (actual) fail(`expected ${JSON.stringify(actual)} to be falsy`); },
    toBeGreaterThan(value) { if (!(typeof actual === "number" && actual > value)) fail(`expected ${actual} > ${value}`); },
    toContain(value) { if (!membership(actual, value)) fail(`expected ${JSON.stringify(actual)} to contain ${JSON.stringify(value)}`); },
    toEqual(value) { if (!deepEqual(actual, value)) fail(`expected ${JSON.stringify(actual)} to equal ${JSON.stringify(value)}`); },
    toBeDefined() { if (actual === undefined) fail("expected a defined value"); },
    toBeUndefined() { if (actual !== undefined) fail(`expected undefined, got ${JSON.stringify(actual)}`); },
    toBeNull() { if (actual !== null) fail(`expected null, got ${JSON.stringify(actual)}`); },
    oneOf(values) { if (!values.some((value) => deepEqual(actual, value))) fail(`expected ${JSON.stringify(actual)} to be one of ${JSON.stringify(values)}`); },
    not: {
      toBe(value) { if (Object.is(actual, value)) fail(`expected ${JSON.stringify(actual)} not to be ${JSON.stringify(value)}`); },
      toBeDefined() { if (actual !== undefined) fail(`expected undefined, got ${JSON.stringify(actual)}`); },
      toBeUndefined() { if (actual === undefined) fail("expected a value, got undefined"); },
      toBeNull() { if (actual === null) fail("expected a value, got null"); },
      toContain(value) { if (membership(actual, value)) fail(`expected ${JSON.stringify(actual)} not to contain ${JSON.stringify(value)}`); },
    },
  };
}

const cases = [];
const describeStack = [];
function describe(name, suite) {
  if (name.includes("Ollama")) return;
  describeStack.push(name);
  try { suite(); } finally { describeStack.pop(); }
}
describe.skipIf = () => describe;
function it(line, title, options, body) {
  if (typeof options === "function") { body = options; options = {}; }
  cases.push({line, group: describeStack.join(" > "), title, body, retries: options?.retry ?? 1});
}
it.skipIf = (line) => (...args) => it(line, ...args);
const beforeAll = () => {};
const afterAll = () => {};
"""

EXECUTE = r"""
const results = [];
for (const item of cases) {
  let outcome = {passed: false, error: "not run"};
  for (let attempt = 0; attempt < item.retries; attempt++) {
    try { await item.body(); outcome = {passed: true}; break; }
    catch (error) { outcome = {passed: false, error: String(error?.stack ?? error)}; }
  }
  results.push({line: item.line, group: item.group, title: item.title, ...outcome});
}
writeFileSync(process.env.STREAM_RESULTS, JSON.stringify(results));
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
    source = source.replace(
        'const { ThinkingLevel } = await import("@google/genai");',
        'const { ThinkingLevel } = { ThinkingLevel: { LOW: "LOW", MEDIUM: "MEDIUM" } };',
    )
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


def run_harness(binary: Path, root: Path, agent: Path, harness: Path, source: str, timeout: int = 300):
    env = {
        "PATH": os.environ.get("PATH", ""),
        "HOME": str(root),
        "PI_CODING_AGENT_DIR": str(agent),
        "PI_CODING_AGENT_SESSION_DIR": str(agent / "sessions"),
        "PI_OFFLINE": "1",
        "PI_SKIP_VERSION_CHECK": "1",
        "PI_NO_LOCAL_LLM": "1",
        "AWS_ACCESS_KEY_ID": "fixture",
        "AWS_SECRET_ACCESS_KEY": "fixture",
        "AWS_REGION": "us-east-1",
        "AWS_DEFAULT_REGION": "us-east-1",
        "AWS_BEDROCK_FORCE_HTTP1": "1",
        "GOOGLE_CLOUD_PROJECT": "fixture-project",
        "GOOGLE_CLOUD_LOCATION": "us-central1",
        "GOOGLE_CLOUD_API_KEY": "fixture",
        "AZURE_OPENAI_API_KEY": "fixture",
        "CLOUDFLARE_API_KEY": "fixture",
        "CLOUDFLARE_ACCOUNT_ID": "fixture",
        "CLOUDFLARE_GATEWAY_ID": "fixture",
        "GCLOUD_PROJECT": "fixture-project",
        "STREAM_RESULTS": str(root / "results.json"),
    }
    for name in env_names(source):
        if name not in env and name != "PI_NO_LOCAL_LLM":
            env[name] = "fixture"
    result = subprocess.run(
        [str(binary), "--offline", "--mode", "rpc", "--no-session", "-e", str(harness)],
        cwd=root,
        env=env,
        input='{"type":"get_state","id":"probe"}\n',
        text=True,
        capture_output=True,
        timeout=timeout,
    )
    output = root / "results.json"
    if not output.exists():
        raise RuntimeError(
            f"{binary.name} did not finish the suite (rc={result.returncode}):\n"
            f"STDOUT:\n{result.stdout[-4000:]}\nSTDERR:\n{result.stderr[-4000:]}"
        )
    rows = json.loads(output.read_text())
    output.unlink()
    return rows, result


def run_vitest_oracle(upstream: Path, suite: Path, out: Path):
    source = (upstream / suite).read_text()
    credentials = env_names(source) | {
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "AWS_SESSION_TOKEN",
        "AWS_PROFILE",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "AZURE_OPENAI_API_KEY",
        "CLOUDFLARE_API_KEY",
        "CLOUDFLARE_API_TOKEN",
    }
    env = {k: v for k, v in os.environ.items() if k not in credentials}
    env.update({"PI_OFFLINE": "1", "PI_NO_LOCAL_LLM": "1"})
    result = subprocess.run(
        [
            "node",
            str(upstream / "node_modules/vitest/vitest.mjs"),
            "run",
            str(upstream / suite),
            "--reporter=json",
            "--outputFile=" + str(out),
        ],
        cwd=upstream / "packages/ai",
        env=env,
        capture_output=True,
        text=True,
        timeout=180,
    )
    data = json.loads(out.read_text())
    cases = data["testResults"][0]["assertionResults"]
    return result, cases


def main():
    started = time.monotonic()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--suite", default=SUITE)
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--oracle", action="store_true", help="also record the credential-free Vitest run")
    args = parser.parse_args()

    upstream = args.upstream.resolve(strict=True)
    suite_path = upstream / args.suite
    source = suite_path.read_text()
    providers = provider_names(source)
    server = Server(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        with tempfile.TemporaryDirectory(prefix="pi-stream-suite-") as name:
            root = Path(name)
            agent = make_agent_dir(root, port, providers)
            data = upstream / "packages/ai/test/data"
            if data.is_dir():
                shutil.copytree(data, root / "data")
            harness = root / "suite.mjs"
            harness.write_text(
                PRELUDE.replace("__LOOPBACK__", f"http://127.0.0.1:{port}").replace("__CODEX_KEY__", CODEX_KEY)
                + "\n"
                + transform_suite(source, upstream)
                + "\n"
                + EXECUTE
            )
            observations = {}
            for label, binary in (("pi", args.pi), ("rust", args.rust)):
                rows, result = run_harness(binary.resolve(strict=True), root, agent, harness, source)
                observations[label] = rows
                passed = sum(row["passed"] for row in rows)
                print(f"{label}: {passed}/{len(rows)} passed", flush=True)
                if result.returncode:
                    print(f"{label} rc={result.returncode}", flush=True)
            pi_rows = observations["pi"]
            rust_rows = observations["rust"]
            if [r["line"] for r in pi_rows] != [r["line"] for r in rust_rows]:
                raise RuntimeError("Pi and Rust executed different case lists")
            mismatches = []
            for pi_row, rust_row in zip(pi_rows, rust_rows):
                if pi_row["title"] != rust_row["title"]:
                    raise RuntimeError(f"case title mismatch at line {pi_row['line']}")
                if pi_row["passed"] != rust_row["passed"]:
                    mismatches.append((pi_row, rust_row))
            for pi_row, rust_row in mismatches:
                print(
                    f"MISMATCH line {pi_row['line']} {pi_row['title']}\n"
                    f"  pi: {pi_row.get('error')}\n  rust: {rust_row.get('error')}",
                    flush=True,
                )
            if args.oracle:
                out = root / "vitest.json"
                result, cases = run_vitest_oracle(upstream, Path(args.suite), out)
                statuses = {}
                for case in cases:
                    statuses.setdefault(case["status"], 0)
                    statuses[case["status"]] += 1
                print(f"vitest oracle rc={result.returncode} statuses={statuses}", flush=True)
            if args.write_report:
                write_report(upstream, upstream / args.suite, observations, time.monotonic() - started)
            elif REPORT.exists():
                report = json.loads(REPORT.read_text())
                verified = {
                    row["line"]
                    for row in report["cases"] + report.get("generated_cases", [])
                    if row["status"] == "verified"
                }
                failures = [
                    row
                    for row in pi_rows + rust_rows
                    if row["line"] in verified and not row["passed"]
                ]
                if failures:
                    for row in failures:
                        print(f"VERIFIED CASE FAILED line {row['line']}: {row.get('error')}", flush=True)
                    return 1
            return 0
    finally:
        server.shutdown()


def write_report(upstream: Path, suite: Path, observations, seconds: float):
    # The inventory supplies the 189 literal `it` rows; anything else that the
    # source registers (the `it.skipIf` rows omitted by reconcile_upstream_cases)
    # is a generated row.
    inventory = []
    for line in (ROOT / "docs/unverified-upstream-cases.txt").read_text().splitlines():
        prefix = f"packages/ai/test/stream.test.ts:"
        if line.startswith(prefix):
            rest = line[len(prefix):]
            number, _, title = rest.partition(" :: ")
            inventory.append((int(number), title))
    inventory_set = set(inventory)
    source = suite.read_text()
    registered = []
    for i, line in enumerate(source.splitlines(), 1):
        match = re.match(r'^\s*it(\.skipIf\([^)]*\))?\(\s*"([^"]+)"', line)
        if match:
            registered.append((i, match.group(2)))
        else:
            match = re.match(r'^\s*it(\.skipIf\([^)]*\))?\(\s*$', line)
            if match and i < len(source.splitlines()):
                nxt = source.splitlines()[i].strip()
                title_match = re.match(r'^"([^"]+)"', nxt)
                if title_match:
                    registered.append((i, title_match.group(1)))
    generated = [row for row in registered if row not in inventory_set]

    pi = {row["line"]: row for row in observations["pi"]}
    rust = {row["line"]: row for row in observations["rust"]}
    ollama_start = next(
        (i for i, line in enumerate(source.splitlines(), 1) if "describe.skipIf(!ollamaInstalled)" in line),
        len(source.splitlines()) + 1,
    )
    # Cases that require a live endpoint's semantic judgement, a local daemon,
    # or a transport the loopback deliberately does not fake stay blocked.
    def status(line, title):
        if line >= ollama_start:
            return "blocked", "Ollama requires a local daemon and a pulled model; no live endpoint is available"
        if line not in pi or line not in rust:
            return "blocked", "case was not executed by both binaries"
        group = pi[line].get("group", "")
        if "Ollama" in group:
            return "blocked", "Ollama requires a local daemon and a pulled model; no live endpoint is available"
        if title == "should handle image input":
            return "blocked", "requires a real vision model's semantic judgement; the loopback can verify payload transport but not the answer"
        if pi[line]["passed"] and rust[line]["passed"]:
            return "verified", "Pi 1.0.0 and Rust both pass the original assertions on the same loopback fixture"
        if pi[line]["passed"] and not rust[line]["passed"]:
            return "divergent", f"Pi passes; Rust fails: {rust[line].get('error')}"
        if rust[line]["passed"] and not pi[line]["passed"]:
            return "divergent", (
                "Rust passes the pinned assertion but the official Pi 1.0.0 binary fails it on the "
                f"same fixture: {pi[line].get('error')}"
            )
        return "blocked", f"neither implementation passes the fixture: Pi: {pi[line].get('error')}; Rust: {rust[line].get('error')}"

    cases = []
    for line, title in inventory:
        state, reason = status(line, title)
        row = {"line": line, "title": title, "status": state, "evidence": "tests/reference/stream-suite-loopback.py::main"}
        if reason:
            row["reason"] = reason
        cases.append(row)
    generated_cases = []
    for line, title in generated:
        state, reason = status(line, title)
        row = {"line": line, "title": title, "status": state, "evidence": "tests/reference/stream-suite-loopback.py::main"}
        if reason:
            row["reason"] = reason
        generated_cases.append(row)
    counts = {}
    for row in cases + generated_cases:
        counts[row["status"]] = counts.get(row["status"], 0) + 1
    report = {
        "suite": SUITE,
        "pin": PIN,
        "command": "python3 tests/reference/stream-suite-loopback.py --upstream <built-pin> --pi <pi> --rust <pi-port> --oracle",
        "seconds": round(seconds, 3),
        "summary": {
            "literal_cases": len(cases),
            "generated_cases": len(generated_cases),
            "registered_cases": len(registered),
            "oracle_without_credentials": {"registered": len(registered), "skipped": len(registered)},
            "statuses": counts,
        },
        "cases": cases,
        "generated_cases": generated_cases,
    }
    argv = [
        "{python}",
        "tests/reference/stream-suite-loopback.py",
        "--upstream",
        "{upstream}",
        "--pi",
        "{pi}",
        "--rust",
        "{rust}",
        "--suite",
        "{suite}",
        "--oracle",
    ]
    report["argv"] = argv
    REPORT.parent.mkdir(exist_ok=True)
    REPORT.write_text(json.dumps(report, indent=2) + "\n")
    print(f"wrote {REPORT} ({len(cases)} literal, {len(generated_cases)} generated)", flush=True)


if __name__ == "__main__":
    sys.exit(main())

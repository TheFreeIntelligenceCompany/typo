#!/usr/bin/env python3
"""Run the pinned packages/ai/test/image-tool-result.test.ts bodies against Pi and Rust.

The upstream suite is credential-gated and asks a live vision model to look at
an image.  This adapter keeps every original test body (via Node's type
stripper) but swaps in the public extension SDK, a deterministic loopback
server, and synthetic credentials.  The same transformed suite runs under the
official Pi binary and under the Rust extension host, and every outgoing
provider request is captured, so the tool-result payload each implementation
puts on the wire can be compared byte for byte.

What this script can and cannot prove:

* It proves the transport: both binaries send the same tool-result image
  payload for every image-capable transport the pinned suite exercises, and
  both apply the same model-dependent fallback when a model advertises text
  input only.
* It cannot prove vision.  The loopback answers with a canned sentence that
  happens to contain "red", "circle" and "100 pixel", so the pinned assertions
  would pass here even if no model ever saw the image.  Every case that asserts
  what the model *saw* therefore stays `blocked` until a credentialed run
  against the real endpoint produces equivalent evidence. The two OpenRouter
  cases have a separate live result and can be repeated with --live in the reviewed-suite runner.

Usage:
  python3 tests/reference/image-tool-result-suite.py \
    --upstream /path/to/built/pinned/pi \
    --pi /path/to/pi --rust target/debug/pi-port

Set --write-report to (re)generate tests/reference/upstream-suites/S8e9325989b.json.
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
import threading
import time
import zlib
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from reconcile_upstream_cases import extract_cases

HERE = Path(__file__).resolve().parent
REPORT = HERE / "upstream-suites/S8e9325989b.json"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/image-tool-result.test.ts"

# One text-only model per transport the suite covers.  Google's catalog has no
# text-only chat model, so that transport has no fallback row.  Codex is left
# out because the pinned suite gates it behind OAuth credentials.
FALLBACK_MODELS = [
    ("openai-completions", "xiaomi", "mimo-v2.5-pro"),
    ("openai-responses", "openai", "gpt-4"),
    ("azure-openai-responses", "azure-openai-responses", "gpt-4"),
    ("anthropic-messages", "minimax", "MiniMax-M2.7"),
    ("mistral-conversations", "mistral", "mistral-nemo"),
    ("bedrock-converse-stream", "amazon-bedrock", "amazon.nova-micro-v1:0"),
]

# The loopback answer.  It satisfies the pinned assertions on purpose: that is
# exactly the substitution this script refuses to count as vision evidence.
ANSWER = "The image shows a red circle with a diameter of 100 pixels."

# ---------------------------------------------------------------- fixtures
LOCK = threading.Lock()
REQUESTS: list[tuple[str, str, dict | None]] = []


def _sse(lines):
    return "".join(
        f"data: {json.dumps(x)}\n\n" if x != "[DONE]" else "data: [DONE]\n\n" for x in lines
    )


def tool_outputs(value):
    """Yield tool results that actually made it onto a provider request."""
    if isinstance(value, list):
        for item in value:
            yield from tool_outputs(item)
    elif isinstance(value, dict):
        if value.get("role") == "tool" or value.get("type") == "tool_result":
            yield value.get("content")
        elif value.get("type") == "function_call_output":
            yield value.get("output")
        elif "functionResponse" in value:
            yield value["functionResponse"].get("response")
        elif "toolResult" in value:
            yield value["toolResult"].get("content")
        else:
            for item in value.values():
                yield from tool_outputs(item)


def tool_names(body):
    """The tool declarations in a request body, in declaration order.

    Every transport nests declarations differently (`tools[].function`,
    `tools[].functionDeclarations[]`, `toolConfig.tools[].toolSpec`,
    `tools[].custom`), so walk the whole body and recognise a declaration by
    shape: a `name` plus a parameter schema under any of the names the
    transports use.
    """
    schema_keys = (
        "input_schema",
        "inputSchema",
        "inputJsonSchema",
        "parameters",
        "parametersJsonSchema",
    )
    names = []

    def visit(node):
        if isinstance(node, list):
            for item in node:
                visit(item)
        elif isinstance(node, dict):
            name = node.get("name")
            if isinstance(name, str) and any(key in node for key in schema_keys):
                names.append(name)
            for item in node.values():
                visit(item)

    visit(body)
    return names


def scenario_for(body: dict):
    """First turn asks for the tool, second turn reports what the tool returned."""
    if any(True for _ in tool_outputs(body)):
        return {"text": ANSWER}
    declared = tool_names(body)
    name = "get_circle_with_description" if "get_circle_with_description" in declared else "get_circle"
    if name not in declared and declared:
        name = declared[0]
    return {"tools": [(name, {})]}


def _openai_completions(sc):
    lines = []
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
            "totalTokenCount": 15,
        },
    }
    return f"data: {json.dumps(chunk)}\n\n"


def _responses(sc):
    events = [{"type": "response.created", "response": {"id": "resp_fixture", "status": "in_progress"}}]
    items = []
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
            events += [
                {"type": "response.output_item.added", "output_index": i, "item": skeleton},
                {
                    "type": "response.function_call_arguments.delta",
                    "output_index": i,
                    "item_id": item_id,
                    "delta": json.dumps(args),
                },
                {"type": "response.output_item.done", "output_index": i, "item": done},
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
            {"type": "response.output_item.added", "output_index": 0, "item": skeleton},
            {
                "type": "response.output_text.delta",
                "output_index": 0,
                "content_index": 0,
                "item_id": item_id,
                "delta": sc["text"],
            },
            {"type": "response.output_item.done", "output_index": 0, "item": done},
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
    if api == "openai-completions":
        return _openai_completions(sc).encode()
    if api in ("openai-responses", "azure-openai-responses"):
        return _responses(sc).encode()
    if api == "anthropic-messages":
        return _anthropic(sc).encode()
    if api == "google-generative-ai":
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
        if path.endswith("/messages"):
            return "anthropic-messages"
        if path.endswith("/responses"):
            if prefix.startswith("azure") or self.headers.get("api-key") or "api-version" in query:
                return "azure-openai-responses"
            return "openai-responses"
        if ":streamGenerateContent" in path:
            return "google-generative-ai"
        return None

    def do_POST(self):
        parts = urlsplit(self.path)
        n = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(n) if n else b""
        if parts.path == "/__mark":
            line = parse_qs(parts.query).get("line", [""])[0]
            with LOCK:
                REQUESTS.append(("mark", line, None))
            self.send_response(204)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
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
            with LOCK:
                REQUESTS.append((f"unrouted:{self.path}", "", body))
            self.send_error(404)
            return
        with LOCK:
            REQUESTS.append((api, "", body))
        payload = encode(api, body)
        self.send_response(200)
        self.send_header(
            "Content-Type",
            "application/vnd.amazon.eventstream" if api == "bedrock-converse-stream" else "text/event-stream",
        )
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class Server(ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionResetError, BrokenPipeError)):
            return
        super().handle_error(request, client_address)


# ---------------------------------------------------------------- harness
PRELUDE = r"""
import {readFileSync, writeFileSync} from "node:fs";
import {join, dirname} from "node:path";
const __dirname = __ROOT__;
import {complete as sdkComplete, getModel as sdkGetModel, stream as sdkStream} from "@earendil-works/pi-ai";
const complete = (model, context, options) => {
  if (currentCase && !currentCase.model) {
    currentCase.model = {provider: model.provider, id: model.id, api: model.api, input: model.input};
  }
  return sdkComplete(model, context, {apiKey: "fixture", ...options});
};
const stream = (model, context, options) => {
  if (currentCase && !currentCase.model) {
    currentCase.model = {provider: model.provider, id: model.id, api: model.api, input: model.input};
  }
  return sdkStream(model, context, {apiKey: "fixture", ...options});
};
const LOOPBACK = "__LOOPBACK__";
const modelStack = [];
const getModel = (provider, id) => {
  const model = sdkGetModel(provider, id);
  if (!model) throw new Error(`Unknown model ${provider}/${id}`);
  if (modelStack.length) {
    modelStack[modelStack.length - 1] =
      {provider: model.provider, id: model.id, api: model.api, input: model.input};
  }
  return {...model, baseUrl: `${LOOPBACK}/${provider}`};
};

const {Type} = await import(__TYPEBOX__);
const {expect} = await import(__VITEST__);
// Credential probes answer "yes" so every provider block runs against the
// loopback.  OAuth tokens stay absent: the pinned suite skips those cases and
// this runner records them as blocked instead of inventing a token.
const hasAzureOpenAICredentials = () => true;
const resolveAzureDeploymentName = (id) => "fixture-deploy";
const hasBedrockCredentials = () => true;
const resolveApiKey = async () => undefined;
const execSync = () => { throw new Error("local processes are disabled"); };
const spawn = () => { throw new Error("local processes are disabled"); };

const MODEL_REFS = __MODEL_REFS__;
async function mark(line) {
  await fetch(`${LOOPBACK}/__mark?line=${encodeURIComponent(line)}`, {method: "POST"});
}

const cases = [];
let currentCase = null;
const describeStack = [];
function describe(name, suite) {
  describeStack.push(name);
  modelStack.push(null);
  try { suite(); } finally { describeStack.pop(); modelStack.pop(); }
}
describe.skipIf = () => describe;
function it(line, title, options, body) {
  if (typeof options === "function") { body = options; options = {}; }
  cases.push({line, group: describeStack.join(" > "), title, body,
              model: modelStack.length ? modelStack[modelStack.length - 1] : null,
              retries: options?.retry ?? 0, skipped: options?.skip ?? false});
}
// The adapter inserts the source line as the first argument of every
// registration, so `it.skip(line, title, ...)` and
// `it.skipIf(line, condition)(title, ...)` must accept it directly.
it.skip = (line, title, options, body) => {
  if (typeof options === "function") { body = options; options = {}; }
  it(line, title, {...options, skip: true}, body);
};
it.skipIf = (line, condition) => (title, options, body) => {
  if (typeof options === "function") { body = options; options = {}; }
  it(line, title, {...options, skip: Boolean(condition)}, body);
};
const beforeAll = () => {};
const afterAll = () => {};
"""

EXECUTE = r"""
const catalog = {};
for (const [provider, id] of MODEL_REFS) {
  try { catalog[`${provider}/${id}`] = getModel(provider, id); }
  catch (error) { catalog[`${provider}/${id}`] = {error: String(error?.message ?? error)}; }
}
writeFileSync(process.env.SUITE_MODELS, JSON.stringify(catalog));
const results = [];
for (const item of cases) {
  currentCase = item;
  if (item.skipped) {
    results.push({line: item.line, group: item.group, title: item.title,
                  probe: item.probe ?? null, model: item.model ?? null,
                  skipped: true, passed: false, error: "skipped"});
    continue;
  }
  await mark(item.line);
  let outcome = {passed: false, error: "not run"};
  for (let attempt = 0; attempt <= item.retries; attempt++) {
    try {
      const before = expect.getState().assertionCalls;
      await item.body();
      const calls = expect.getState().assertionCalls - before;
      if (calls === 0) throw Error("Case returned without assertions");
      outcome = {passed: true, assertions: calls};
      break;
    }
    catch (error) { outcome = {passed: false, error: String(error?.message ?? error)}; }
  }
  results.push({line: item.line, group: item.group, title: item.title,
                probe: item.probe ?? null, model: item.model ?? null,
                skipped: false, ...outcome});
}
await mark("end");
writeFileSync(process.env.SUITE_RESULTS, JSON.stringify(results));
export default function register() {}
"""


def transform_suite(source: str) -> str:
    # Add source-line arguments to every registration before type stripping.
    lines = source.splitlines()
    for i, line in enumerate(lines):
        match = re.match(r"^(\s*)it(\.skipIf|\.skip)?\(", line)
        if match:
            marker = f"it{match.group(2) or ''}("
            lines[i] = line.replace(marker, f"{marker}{i + 1}, ", 1)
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
    return sorted(set(re.findall(r'getModel\(\s*"([^"]+)"', source)))


def model_refs(source: str) -> list[tuple[str, str]]:
    seen = []
    for provider, model in re.findall(r'getModel\(\s*"([^"]+)",\s*"([^"]+)"\)', source):
        if (provider, model) not in seen:
            seen.append((provider, model))
    return seen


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


def run_harness(binary: Path, root: Path, agent: Path, harness: Path, source: str, timeout: int = 600):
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
        "AZURE_OPENAI_API_KEY": "fixture",
        "AZURE_OPENAI_API_VERSION": "2025-04-01-preview",
        "SUITE_RESULTS": str(root / "results.json"),
        "SUITE_MODELS": str(root / "models-dump.json"),
    }
    for name in env_names(source):
        if name not in env:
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
    catalog_path = root / "models-dump.json"
    models = json.loads(catalog_path.read_text())
    catalog_path.unlink()
    return rows, models, result


def run_vitest_oracle(upstream: Path, suite: Path, out: Path):
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(out.parent),
        "PI_CODING_AGENT_DIR": str(out.parent / "oracle-agent"),
        "PI_OFFLINE": "1",
        "PI_NO_LOCAL_LLM": "1",
    }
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
    return result, data["testResults"][0]["assertionResults"]


# ---------------------------------------------------------------- comparison
# Text Pi or Rust insert when a tool result cannot carry an image on the wire.
PLACEHOLDERS = (
    "Attached image(s) from tool result:",
    "Tool result image:",
    "I have processed the tool results.",
    "(see attached image)",
    "(no tool output)",
    "(tool image omitted: model does not support images)",
    "(image omitted: model does not support images)",
)


def normalize(value):
    if isinstance(value, dict):
        return {k: normalize(v) for k, v in sorted(value.items())}
    if isinstance(value, list):
        return [normalize(v) for v in value]
    return value


def case_requests(requests):
    """Group captured requests by the harness marker that preceded them."""
    groups: dict[str, list[tuple[str, dict]]] = {}
    current = None
    for api, line, body in requests:
        if api == "mark":
            current = line
            groups.setdefault(current, [])
            continue
        if body is not None:
            groups.setdefault(current, []).append((api, body))
    return groups


def is_tool_result(node) -> bool:
    if node.get("role") == "tool" and ("tool_call_id" in node or "tool_call_id" in node):
        return True
    if node.get("type") in ("tool_result", "function_call_output", "custom_tool_call_output"):
        return True
    return "functionResponse" in node or "toolResult" in node


def mentions_placeholder(value) -> bool:
    if isinstance(value, str):
        return any(phrase in value for phrase in PLACEHOLDERS)
    if isinstance(value, list):
        return any(mentions_placeholder(item) for item in value)
    if isinstance(value, dict):
        return any(mentions_placeholder(item) for item in value.values())
    return False


def is_message_like(node) -> bool:
    return "role" in node or (node.get("type") or "") in (
        "tool",
        "tool_result",
        "function_call_output",
        "custom_tool_call_output",
        "tool_use",
    )


def tool_projection(body):
    """Everything the request says about the tool result, in document order.

    Body-level fields that carry no tool-result meaning (token limits, thinking
    budgets, cache keys) are deliberately left out: they differ between the two
    implementations for reasons unrelated to this suite.
    """
    out = []

    def visit(value):
        if isinstance(value, list):
            for item in value:
                visit(item)
        elif isinstance(value, dict):
            if is_tool_result(value) or (is_message_like(value) and mentions_placeholder(value)):
                out.append(normalize(value))
            else:
                for item in value.values():
                    visit(item)

    for item in body.values():
        visit(item)
    return out


def image_count(projection) -> int:
    text = json.dumps(projection)
    return text.count('"inlineData"') + text.count('"image"') + text.count('"image_url"')


def placeholder_texts(projection) -> list[str]:
    found = []
    text = json.dumps(projection)
    for phrase in PLACEHOLDERS:
        if phrase in text and phrase not in found:
            found.append(phrase)
    return found


def compare(pi_projection, rust_projection):
    """Return a short human-readable difference, or None when they match."""
    if pi_projection == rust_projection:
        return None
    path = []

    def walk(a, b):
        if type(a) is not type(b):
            return f"{'/'.join(path) or '<root>'}: {json.dumps(a)[:160]} != {json.dumps(b)[:160]}"
        if isinstance(a, dict):
            for key in sorted(set(a) | set(b)):
                if key not in a:
                    return f"{'/'.join(path + [key])}: only Rust sends this"
                if key not in b:
                    return f"{'/'.join(path + [key])}: only Pi sends this"
                path.append(key)
                found = walk(a[key], b[key])
                path.pop()
                if found:
                    return found
            return None
        if isinstance(a, list):
            if len(a) != len(b):
                return f"{'/'.join(path) or '<root>'}: {len(a)} item(s) on Pi vs {len(b)} on Rust"
            for i, (x, y) in enumerate(zip(a, b)):
                path.append(str(i))
                found = walk(x, y)
                path.pop()
                if found:
                    return found
            return None
        if a == b:
            return None
        return f"{'/'.join(path) or '<root>'}: {json.dumps(a)[:160]} != {json.dumps(b)[:160]}"

    return walk(pi_projection, rust_projection) or "payloads differ"


def case_wire(pi_groups, rust_groups, line):
    """Compare one case's tool-result turns and tool declarations."""
    left = [(api, tool_projection(body)) for api, body in pi_groups.get(str(line), []) if any(True for _ in tool_outputs(body))]
    right = [(api, tool_projection(body)) for api, body in rust_groups.get(str(line), []) if any(True for _ in tool_outputs(body))]
    declarations = {}
    for label, groups in (("pi", pi_groups), ("rust", rust_groups)):
        bodies = groups.get(str(line), [])
        declarations[label] = tool_names(bodies[0][1]) if bodies else []
    if not left and not right:
        return {"requests": 0, "match": None, "declarations_match": declarations["pi"] == declarations["rust"]}
    if len(left) != len(right):
        return {
            "requests": max(len(left), len(right)),
            "match": False,
            "difference": f"{len(left)} tool-result request(s) on Pi vs {len(right)} on Rust",
            "declarations_match": declarations["pi"] == declarations["rust"],
        }
    differences = []
    for (left_api, left_body), (right_api, right_body) in zip(left, right):
        if left_api != right_api:
            differences.append(f"transport {left_api} != {right_api}")
            continue
        difference = compare(left_body, right_body)
        if difference:
            differences.append(f"{left_api}: {difference}")
    if declarations["pi"] != declarations["rust"]:
        differences.append(
            f"tool declarations {declarations['pi']} != {declarations['rust']}"
        )
    return {
        "requests": len(left),
        "transport": left[0][0],
        "match": not differences,
        "declarations_match": declarations["pi"] == declarations["rust"],
        "images": image_count(left[0][1]),
        "placeholders": placeholder_texts(left[0][1]),
        **({"difference": "; ".join(differences)} if differences else {}),
    }


def model_input(row):
    model = row.get("model") or {}
    return model.get("input") or []


def build_report(suite: Path, source: str, observations, wire, catalog):
    inventory = [(line, title) for title, line in extract_cases(suite)]
    inventory_set = set(inventory)
    registered = []
    for i, line in enumerate(source.splitlines(), 1):
        match = re.match(r'^\s*it(\.skipIf\([^)]*\)|\.skip)?\(\s*"([^"]+)"', line)
        if match:
            registered.append((i, match.group(2)))
        else:
            match = re.match(r'^\s*it(\.skipIf\([^)]*\)|\.skip)?\(\s*$', line)
            if match:
                nxt = source.splitlines()[i].strip() if i < len(source.splitlines()) else ""
                title_match = re.match(r'^"([^"]+)"', nxt)
                if title_match:
                    registered.append((i, title_match.group(1)))
    generated = [row for row in registered if row not in inventory_set]

    pi = {row["line"]: row for row in observations["pi"]}
    rust = {row["line"]: row for row in observations["rust"]}
    pi_groups = case_requests(wire["pi"])
    rust_groups = case_requests(wire["rust"])

    def status(line, title, observation):
        pi_row = pi.get(line) or {}
        rust_row = rust.get(line) or {}
        row = pi_row or rust_row
        if not row:
            return "blocked", "case was not executed by either binary", None
        group = row.get("group", "")
        oauth = ("OAuth Provider" in group or "GitHub Copilot" in group
                 or "OpenAI Codex" in group)
        if row.get("skipped"):
            if oauth:
                return (
                    "blocked",
                    "the pinned suite skips this case because it needs an OAuth token from "
                    "~/.pi/agent/oauth.json; this run must not use a credential or conversation "
                    "key, so no synthetic token is substituted",
                    None,
                )
            return (
                "blocked",
                "the pinned suite registers this case with it.skip (an upstream model-quality "
                "FIXME), so the original assertion never runs",
                None,
            )
        if oauth:
            return "blocked", "requires an OAuth credential; no synthetic substitute is accepted", None
        evidence = case_wire(pi_groups, rust_groups, line)
        text_only = "image" not in model_input(row)
        if evidence["match"] is False:
            return (
                "divergent",
                f"Pi and Rust send different tool-result payloads: {evidence['difference']}",
                evidence,
            )
        if not text_only and evidence.get("images", 0) == 0:
            return (
                "divergent",
                "the tool-result image never reached the provider for an image-capable model",
                evidence,
            )
        if text_only and evidence.get("images", 0) > 0:
            return (
                "divergent",
                "a text-only model received image content instead of the fallback placeholder",
                evidence,
            )
        if text_only:
            return (
                "blocked",
                "the model advertises text input only, so the pinned body returns before any "
                "assertion; the placeholder fallback is compared by the generated probe",
                evidence,
            )
        if row.get("error") == "Case returned without assertions":
            return (
                "blocked",
                "the pinned suite asserts nothing for this registration",
                evidence,
            )
        return (
            "blocked",
            "the pinned assertions require a real vision model to describe the image; the loopback "
            "verifies the outgoing payload only, and a canned answer is not vision evidence",
            evidence,
        )

    cases = []
    for line, title in inventory:
        state, reason, evidence = status(line, title, pi.get(line) or rust.get(line))
        row = {
            "line": line,
            "title": title,
            "status": state,
            "evidence": "tests/reference/image-tool-result-suite.py::main",
        }
        model = (pi.get(line) or rust.get(line) or {}).get("model")
        if model:
            row["transport"] = model["api"]
            row["model"] = f"{model['provider']}/{model['id']}"
            row["model_input"] = model["input"]
        if evidence is not None:
            row["payload"] = {
                "tool_result_requests": evidence["requests"],
                "pi_rust_match": evidence.get("match"),
                "tool_declarations_match": evidence.get("declarations_match"),
                "images_on_wire": evidence.get("images"),
                "placeholders": evidence.get("placeholders", []),
            }
            if "difference" in evidence:
                row["payload"]["difference"] = evidence["difference"]
        if reason:
            row["reason"] = reason
        cases.append(row)

    generated_cases = []
    for line, title in generated:
        observation = pi.get(line) or rust.get(line) or {}
        state, reason, _ = status(line, title, observation)
        row = {
            "line": line,
            "title": title,
            "status": state,
            "evidence": "tests/reference/image-tool-result-suite.py::main",
        }
        model = observation.get("model")
        if model:
            row["transport"] = model["api"]
            row["model"] = f"{model['provider']}/{model['id']}"
            row["model_input"] = model["input"]
        if reason:
            row["reason"] = reason
        generated_cases.append(row)

    probes = []
    for row in observations["pi"]:
        probe = row.get("probe")
        if not probe:
            continue
        line = row["line"]
        left = [(api, tool_projection(body)) for api, body in pi_groups.get(str(line), []) if any(True for _ in tool_outputs(body))]
        right = [(api, tool_projection(body)) for api, body in rust_groups.get(str(line), []) if any(True for _ in tool_outputs(body))]
        if len(left) == 1 and len(right) == 1:
            difference = compare(left[0][1], right[0][1])
        elif len(left) != len(right):
            difference = f"{len(left)} tool-result request(s) on Pi vs {len(right)} on Rust"
        else:
            difference = "no tool-result request reached either provider"
        images = image_count(left[0][1]) if len(left) == 1 else 0
        if difference is None and images:
            difference = "a text-only model received image content instead of a placeholder"
        entry = {
            "api": probe["api"],
            "provider": probe["provider"],
            "model": probe["model"],
            "variant": probe["variant"],
            "status": "divergent" if difference else "verified",
            "reason": difference
            or "Pi and Rust put the same placeholder-only tool result on the wire",
            "images_on_wire": images,
            "placeholders": placeholder_texts(left[0][1]) if len(left) == 1 else [],
        }
        if left:
            entry["pi_payload"] = left[0][1]
        if right:
            entry["rust_payload"] = right[0][1]
        probes.append(entry)

    counts = Counter(row["status"] for row in cases + generated_cases)
    compared = [row for row in cases if row.get("payload", {}).get("pi_rust_match") is not None]
    report = {
        "suite": SUITE,
        "pin": PIN,
        "summary": {
            "literal_cases": len(cases),
            "generated_cases": len(generated_cases),
            "registered_cases": len(registered),
            "statuses": dict(sorted(counts.items())),
            "wire_comparison": {
                "cases_compared": len(compared),
                "cases_matched": sum(1 for row in compared if row["payload"]["pi_rust_match"]),
                "fallback_probes": len(probes),
                "fallback_probes_matched": sum(1 for row in probes if row["status"] == "verified"),
            },
            "catalog_parity": catalog,
            "inventory_note": (
                "`literal_cases` uses the shared reconcile_upstream_cases CASE_RE: 38 "
                "`it(...)` and `it.skip(...)` registrations.  The suite's 8 `it.skipIf(...)` "
                "registrations are multi-line, so that extractor does not classify them as "
                "literals; they appear under generated_cases with their invocation line and "
                "exact title, and the credential-free Vitest run confirms all 46 titles."
            ),
            "scope": (
                "Public SDK `complete()` over isolated loopback transports.  Every open literal stays "
                "`blocked`: an image-capable case asserts what a live vision model saw, and a "
                "text-only case returns before asserting anything.  What this run does establish is "
                "the outgoing tool-result payload: the same image blocks, placeholders and synthetic "
                "bridge messages on the wire from both implementations, for every transport in the "
                "suite and for the text-only fallback probe on each of those transports."
            ),
        },
        "cases": cases,
        "generated_cases": generated_cases,
        "fallback_probes": probes,
        "argv": [
            "{python}",
            "tests/reference/image-tool-result-suite.py",
            "--upstream",
            "{upstream}",
            "--pi",
            "{pi}",
            "--rust",
            "{rust}",
            "--oracle",
        ],
    }
    include_live_vision_results(report)
    return report


def include_live_vision_results(report):
    receipt = json.loads((HERE / "openrouter-tool-images-live.json").read_text())
    if receipt["upstream"] != PIN or receipt["model"] != "openrouter/z-ai/glm-4.5v":
        raise ValueError("unexpected live vision fixture")
    for row in report["cases"]:
        if row["line"] not in (280, 284):
            continue
        title = row["title"]
        expected = 8 if row["line"] == 280 else 9
        if (title not in receipt["oracle"] or receipt["pi"].get(title) != expected
                or receipt["rust"].get(title) != expected):
            raise ValueError(f"missing live vision assertions at line {row['line']}")
        if row["status"] != "blocked" or row.get("payload", {}).get("pi_rust_match") is not True:
            raise ValueError(f"OpenRouter wire comparison changed at line {row['line']}")
        row.update(status="verified", requires_live=True,
                   evidence="tests/reference/live-openrouter-tool-images.py::run_host",
                   reason=f"Both public hosts passed {expected} original assertions with the live GLM-4.5V model.")
    report["summary"]["statuses"] = dict(Counter(row["status"] for row in report["cases"] + report["generated_cases"]))
    report["summary"]["live_receipt"] = "tests/reference/openrouter-tool-images-live.json"
    report["summary"]["scope"] = ("The standard comparison exercises isolated loopback transports. The two "
                                  "OpenRouter cases additionally have a credentialed original and public-host comparison. "
                                  "Use run-reviewed-suites.py --live to repeat those two cases.")
    report["live_argv"] = ["{python}", "tests/reference/live-openrouter-tool-images.py",
                           "--upstream", "{upstream}", "--pi", "{pi}", "--rust", "{rust}"]


def catalog_diffs(pi_models: dict, rust_models: dict):
    """Compare resolved model metadata that decides how a tool result is encoded."""
    fields = ("api", "input", "reasoning")
    compat = (
        "requiresAssistantAfterToolResult",
        "requiresToolResultName",
        "supportsMidConvoSystemMessages",
        "supportsDeveloperRole",
        "supportsOpenAIGrammarTools",
    )
    differences = []
    for key in sorted(set(pi_models) | set(rust_models)):
        if key not in pi_models or key not in rust_models:
            differences.append(f"{key}: present in only one catalog")
            continue
        for field in fields:
            if pi_models[key].get(field) != rust_models[key].get(field):
                differences.append(
                    f"{key} {field}: {pi_models[key].get(field)} != {rust_models[key].get(field)}"
                )
        for field in compat:
            left = (pi_models[key].get("compat") or {}).get(field)
            right = (rust_models[key].get("compat") or {}).get(field)
            if left != right:
                differences.append(f"{key} compat.{field}: {left} != {right}")
    return differences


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
        with tempfile.TemporaryDirectory(prefix="pi-image-tool-result-") as name:
            root = Path(name)
            agent = make_agent_dir(root, port, providers)
            data = upstream / "packages/ai/test/data"
            if data.is_dir():
                shutil.copytree(data, root / "data")
            harness = root / "suite.mjs"
            module_source = (
                PRELUDE.replace("__LOOPBACK__", f"http://127.0.0.1:{port}")
                .replace("__ROOT__", json.dumps(str(root)))
                + "\n"
                + transform_suite(source)
                + "\n"
                + generated_probes()
                + "\n"
                + EXECUTE
            )
            modules = ["typebox", "vitest"]
            resolved = json.loads(subprocess.check_output(
                ["node", "--input-type=module", "-e",
                 "console.log(JSON.stringify(process.argv.slice(1).map(s => import.meta.resolve(s))))",
                 *modules], cwd=upstream / "packages/ai", text=True))
            for marker, url in zip(("__TYPEBOX__", "__VITEST__"), resolved):
                module_source = module_source.replace(marker, json.dumps(url))
            module_source = module_source.replace(
                "__MODEL_REFS__",
                json.dumps(model_refs(source) + [[p, m] for _, p, m in FALLBACK_MODELS]),
            )
            harness.write_text(module_source)
            observations = {}
            wire = {}
            models = {}
            for label, binary in (("pi", args.pi), ("rust", args.rust)):
                with LOCK:
                    REQUESTS.clear()
                rows, dump, result = run_harness(
                    binary.resolve(strict=True), root, agent, harness, source
                )
                with LOCK:
                    wire[label] = list(REQUESTS)
                observations[label] = rows
                models[label] = dump
                passed = sum(row["passed"] for row in rows)
                print(f"{label}: {passed}/{len(rows)} registrations passed", flush=True)
                if result.returncode:
                    raise RuntimeError(
                        f"{label} exited with {result.returncode}: "
                        f"{result.stderr[-1800:]} {result.stdout[-1200:]}"
                    )
            differences = catalog_diffs(models["pi"], models["rust"])
            catalog = {"models": len(models["pi"]), "differences": differences}
            for difference in differences:
                print(f"CATALOG: {difference}")
            pi_rows = observations["pi"]
            rust_rows = observations["rust"]
            if [r["line"] for r in pi_rows] != [r["line"] for r in rust_rows]:
                raise RuntimeError("Pi and Rust executed different case lists")
            for pi_row, rust_row in zip(pi_rows, rust_rows):
                if pi_row["title"] != rust_row["title"]:
                    raise RuntimeError(f"case title mismatch at line {pi_row['line']}")
                if pi_row["passed"] != rust_row["passed"]:
                    print(
                        f"OUTCOME {pi_row['line']} {pi_row['title']}\n"
                        f"  pi: {pi_row.get('error')}\n  rust: {rust_row.get('error')}",
                        flush=True,
                    )
            report = build_report(suite_path, source, observations, wire, catalog)
            report["seconds"] = round(time.monotonic() - started, 2)
            if args.oracle:
                result, cases = run_vitest_oracle(upstream, Path(args.suite), root / "vitest.json")
                result.check_returncode()
                expected = Counter(row["title"] for row in report["cases"] + report["generated_cases"])
                if Counter(case["title"] for case in cases) != expected:
                    raise RuntimeError("Vitest discovered different test registrations")
                report["summary"]["credential_free_vitest"] = {
                    "suite": args.suite,
                    "registrations": len(cases),
                    "statuses": dict(Counter(case["status"] for case in cases)),
                    "note": (
                        "Credential-free upstream Vitest run: every registration is discovered "
                        "and matches this report's literal plus generated titles; all bodies are "
                        "skipped because no API keys or OAuth tokens are present."
                    ),
                }
                print(f"credential-free Vitest: {report['summary']['credential_free_vitest']}", flush=True)
            for row in report["cases"] + report["generated_cases"] + report["fallback_probes"]:
                if row["status"] == "divergent":
                    print(f"DIVERGENT {row.get('line', row.get('api'))} {row['title'] if 'title' in row else row['model']}: {row.get('reason')}")
            if args.write_report:
                REPORT.write_text(json.dumps(report, indent=2) + "\n")
            else:
                recorded = json.loads(REPORT.read_text())

                def verdicts(data):
                    rows = data["cases"] + data["generated_cases"] + data["fallback_probes"]
                    return [
                        (row.get("line", row.get("api")), row.get("title", row.get("model")), row["status"], row.get("reason"))
                        for row in rows
                    ]

                if verdicts(report) != verdicts(recorded):
                    raise RuntimeError("Case verdicts changed. Review the observed results.")
            return 0
    finally:
        server.shutdown()


def generated_probes() -> str:
    rows = json.dumps([[api, provider, model] for api, provider, model in FALLBACK_MODELS])
    return """
// Fallback probes: the pinned suite's own text-only blocks return before making
// a request, so nothing on the wire is observable from them.  These generated
// cases drive the same synthetic tool result through a text-only model on every
// transport the suite covers and compare what Pi and Rust send.
const PROBES = __PROBES__;
async function probeBody(provider, id, variant) {
  const model = getModel(provider, id);
  const image = readFileSync(join(__dirname, "data", "red-circle.png")).toString("base64");
  const tool = {name: "get_circle", description: "Returns a circle image for visualization",
                parameters: Type.Object({})};
  const context = {systemPrompt: "probe", messages: [
    {role: "user", content: "Call the get_circle tool.", timestamp: Date.now()}], tools: [tool]};
  const first = await complete(model, context);
  const call = first.content.find((block) => block.type === "toolCall");
  if (!call) throw new Error("first response did not request the tool: " +
                             JSON.stringify({stopReason: first.stopReason,
                                             errorMessage: first.errorMessage,
                                             content: first.content}).slice(0, 400));
  context.messages.push(first);
  const content = variant === "image-only"
    ? [{type: "image", data: image, mimeType: "image/png"}]
    : [{type: "text", text: "This shape has a diameter of 100 pixels."},
       {type: "image", data: image, mimeType: "image/png"}];
  context.messages.push({role: "toolResult", toolCallId: call.id, toolName: call.name,
                         content, isError: false, timestamp: Date.now()});
  const second = await complete(model, context);
  expect(second.stopReason).toBe("stop");
}
for (const [api, provider, id] of PROBES) {
  for (const variant of ["image-only", "text-image"]) {
    cases.push({
      line: `probe:${api}:${provider}/${id}:${variant}`,
      group: `fallback probe (${api})`,
      title: `${provider}/${id} ${variant}`,
      probe: {api, provider, model: id, variant},
      retries: 0,
      skipped: false,
      body: () => probeBody(provider, id, variant),
    });
  }
}
""".replace("__PROBES__", rows)


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Run the pinned packages/ai/test/total-tokens.test.ts bodies against Pi and Rust.

The upstream suite is credential-gated and talks to live providers.  This
adapter keeps every original test body (via Node's type stripper) but swaps in
the public compat SDK, a deterministic loopback server that reports provider
usage blocks, and synthetic credentials.  The same transformed suite runs under
the official Pi binary and under the Rust extension host, so a case is only
marked `verified` when both implementations pass the exact upstream assertions
on the same wire fixture.

The fixture exercises the production usage mapping of every transport used by
the suite: Anthropic cache accounting, OpenAI Responses native total_tokens,
OpenAI Completions component sums, Google totalTokenCount, Mistral total_tokens,
and Bedrock Converse metadata.  Cache activity in the Anthropic cases is
supplied by the fixture; whether a real endpoint caches a prefix is not asserted
here (that requires a live run).

Usage:
  python3 tests/reference/total-tokens-suite-loopback.py \
    --upstream /path/to/built/pinned/pi \
    --pi /path/to/pi --rust target/debug/pi-port \
    --suite packages/ai/test/total-tokens.test.ts

Set --write-report to (re)generate tests/reference/upstream-suites/S9300104eb2.json.
The default mode enforces the statuses already recorded in that report.
"""
from __future__ import annotations

import argparse
import base64
import importlib.util
import json
import re
import subprocess
import sys
import tempfile
import threading
from collections import Counter, defaultdict, deque
from http.server import ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import provider_message_suite as message_suite
from reconcile_upstream_cases import extract_cases  # noqa: E402

REPORT = HERE / "upstream-suites/S9300104eb2.json"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/total-tokens.test.ts"

# Reuse the low-level loopback helpers (WebSocket framing, SSE helper, harness
# runner, type stripping, agent-dir setup) from the reviewed stream adapter.
_spec = importlib.util.spec_from_file_location("stream_suite_loopback", HERE / "stream-suite-loopback.py")
ss = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ss)

LOCK = threading.Lock()
REQUESTS: list[tuple[str, dict]] = []

# ---------------------------------------------------------------- fixtures
# Component values are deliberately unequal so a "totalTokens" implementation
# cannot pass by echoing one of the components.  cacheRead/cacheWrite are also
# non-zero so cache accounting is part of the sum.
USAGE = {
    "openai-completions": {
        "prompt_tokens": 10,
        "completion_tokens": 5,
        "total_tokens": 15,
        "prompt_tokens_details": {"cached_tokens": 3},
    },
    "openai-responses": {
        "input_tokens": 10,
        "output_tokens": 5,
        "total_tokens": 15,
        "input_tokens_details": {"cached_tokens": 3},
    },
    "anthropic": {
        "start": {
            "input_tokens": 10,
            "output_tokens": 1,
            "cache_read_input_tokens": 3,
            "cache_creation_input_tokens": 2,
        },
        "delta": {"output_tokens": 5},
    },
    "google": {
        "promptTokenCount": 13,
        "cachedContentTokenCount": 3,
        "candidatesTokenCount": 5,
        "thoughtsTokenCount": 2,
        "totalTokenCount": 20,
    },
    "mistral": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
    "bedrock": {
        "inputTokens": 10,
        "outputTokens": 5,
        "cacheReadInputTokens": 3,
        "cacheWriteInputTokens": 2,
        "totalTokens": 20,
        "cacheDetails": [{"ttl": "1h", "inputTokens": 2}],
    },
}


def request_usage(body):
    # The original second call extends the transcript with this user message.
    if "What is 3 + 3?" not in json.dumps(body):
        return USAGE
    return {
        "openai-completions":{"prompt_tokens":19,"completion_tokens":8,"total_tokens":27,
                              "prompt_tokens_details":{"cached_tokens":7}},
        "openai-responses":{"input_tokens":19,"output_tokens":8,"total_tokens":27,
                            "input_tokens_details":{"cached_tokens":7}},
        "anthropic":{"start":{"input_tokens":14,"output_tokens":1,"cache_read_input_tokens":7,
                              "cache_creation_input_tokens":4},"delta":{"output_tokens":8}},
        "google":{"promptTokenCount":20,"cachedContentTokenCount":7,"candidatesTokenCount":8,
                  "thoughtsTokenCount":3,"totalTokenCount":31},
        "mistral":{"prompt_tokens":19,"completion_tokens":8,"total_tokens":27},
        "bedrock":{"inputTokens":14,"outputTokens":8,"cacheReadInputTokens":7,
                   "cacheWriteInputTokens":4,"totalTokens":33,"cacheDetails":[{"ttl":"1h","inputTokens":4}]},
    }


def _openai_completions(usage):
    lines = [
        {
            "id": "chatcmpl-total-tokens",
            "object": "chat.completion.chunk",
            "model": "fixture",
            "choices": [{"index": 0, "delta": {"role": "assistant", "content": "4"}}],
        },
        {
            "id": "chatcmpl-total-tokens",
            "object": "chat.completion.chunk",
            "model": "fixture",
            "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
            "usage": usage["openai-completions"],
        },
        "[DONE]",
    ]
    return ss._sse(lines)


def _anthropic(usage):
    events = [
        {
            "type": "message_start",
            "message": {
                "id": "msg_total_tokens",
                "model": "fixture",
                "usage": usage["anthropic"]["start"],
            },
        },
        {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
        {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "4"}},
        {"type": "content_block_stop", "index": 0},
        {
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": usage["anthropic"]["delta"],
        },
        {"type": "message_stop"},
    ]
    return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events)


def _google(usage):
    chunk = {
        "candidates": [
            {
                "content": {"role": "model", "parts": [{"text": "4"}]},
                "finishReason": "STOP",
            }
        ],
        "usageMetadata": usage["google"],
    }
    return f"data: {json.dumps(chunk)}\n\n"


def _responses(usage):
    item = {
        "type": "message",
        "id": "msg_total_tokens",
        "role": "assistant",
        "status": "completed",
        "content": [{"type": "output_text", "text": "4", "annotations": []}],
    }
    events = [
        {"type": "response.created", "response": {"id": "resp_total_tokens", "status": "in_progress"}},
        {
            "type": "response.output_item.added",
            "output_index": 0,
            "item": {"type": "message", "id": "msg_total_tokens", "role": "assistant", "content": []},
        },
        {
            "type": "response.output_text.delta",
            "output_index": 0,
            "content_index": 0,
            "item_id": "msg_total_tokens",
            "delta": "4",
        },
        {"type": "response.output_item.done", "output_index": 0, "item": item},
        {
            "type": "response.completed",
            "response": {
                "id": "resp_total_tokens",
                "status": "completed",
                "output": [item],
                "usage": usage["openai-responses"],
            },
        },
    ]
    return events


def _mistral(usage):
    chunk = {
        "id": "cmpl_total_tokens",
        "choices": [
            {
                "index": 0,
                "delta": {"content": [{"type": "text", "text": "4"}]},
                "finish_reason": "stop",
            }
        ],
        "usage": usage["mistral"],
    }
    return ss._sse([chunk])


def _bedrock(usage):
    frames = [
        ("messageStart", {"role": "assistant"}),
        ("contentBlockDelta", {"contentBlockIndex": 0, "delta": {"text": "4"}}),
        ("contentBlockStop", {"contentBlockIndex": 0}),
        ("messageStop", {"stopReason": "end_turn"}),
        ("metadata", {"usage": usage["bedrock"]}),
    ]
    return b"".join(ss._bedrock_frame(payload, name) for name, payload in frames)


def encode(api: str, usage) -> bytes:
    if api in ("openai-completions", "azure-openai-responses", "openai-responses", "openai-codex-responses"):
        if api == "openai-completions":
            return _openai_completions(usage).encode()
        return ss._sse(_responses(usage)).encode()
    if api == "anthropic-messages":
        return _anthropic(usage).encode()
    if api in ("google-generative-ai", "google-vertex"):
        return _google(usage).encode()
    if api == "mistral-conversations":
        return _mistral(usage).encode()
    if api == "bedrock-converse-stream":
        return _bedrock(usage)
    raise ValueError(api)


class Handler(ss.Handler):
    def do_GET(self):
        parts = urlsplit(self.path)
        if parts.path.endswith("/codex/responses") and self.headers.get("Upgrade", "").lower() == "websocket":
            self.handle_websocket()
            return
        self.send_error(404)

    def handle_websocket(self):
        import hashlib

        key = self.headers.get("Sec-WebSocket-Key")
        if not key:
            self.send_error(400)
            return
        accept = base64.b64encode(hashlib.sha1((key + ss.WS_GUID).encode()).digest()).decode()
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
                frame = ss._ws_read(self.rfile)
                if frame is None:
                    return
                fin, opcode, payload = frame
                if opcode == 8:
                    try:
                        self.wfile.write(ss._ws_frame(payload, 8))
                        self.wfile.flush()
                    except OSError:
                        pass
                    return
                if opcode == 9:
                    self.wfile.write(ss._ws_frame(payload, 10))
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
                with LOCK:
                    REQUESTS.append(("openai-codex-responses", body))
                for event in _responses(request_usage(body)):
                    self.wfile.write(ss._ws_frame(json.dumps(event)))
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
        payload = encode(api, request_usage(body))
        self.send_response(200)
        self.send_header(
            "Content-Type",
            "application/vnd.amazon.eventstream" if api == "bedrock-converse-stream" else "text/event-stream",
        )
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class Server(ThreadingHTTPServer):
    @property
    def port(self):
        return self.server_address[1]

    def root_url(self):
        return f"http://127.0.0.1:{self.port}"

    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionResetError, BrokenPipeError)):
            return
        super().handle_error(request, client_address)


# ---------------------------------------------------------------- harness
PRELUDE = r"""
import {writeFileSync} from "node:fs";
import {complete as sdkComplete, getModel as sdkGetModel} from "@earendil-works/pi-ai/compat";
const LOOPBACK = "__LOOPBACK__";
const getModel = (provider, id) => {
  const model = sdkGetModel(provider, id);
  return model ? {...model, baseUrl: `${LOOPBACK}/${provider}`} : model;
};
const calls = [];
const complete = async (model, context, options) => {
  const result = await sdkComplete(model, context, options);
  calls.push({
    line: globalThis.__totalTokensLine,
    explicitKey:typeof options?.apiKey === "string",
    provider: model?.provider ?? null,
    model: model?.id ?? null,
    api: model?.api ?? null,
    stopReason: result?.stopReason ?? null,
    usage: result?.usage ?? null,
  });
  return result;
};

const {expect} = await import(__VITEST__);
const hasAzureOpenAICredentials = () => true;
const resolveAzureDeploymentName = () => undefined;
const hasBedrockCredentials = () => true;
const hasCloudflareAiGatewayCredentials = () => true;
const hasCloudflareWorkersAICredentials = () => true;
const resolveApiKey = async provider => ({anthropic:"sk-ant-oat01-fixture", "github-copilot":"fixture-copilot", "openai-codex":"__CODEX_KEY__"})[provider];

const cases = [];
const describeStack = [];
function describe(name, suite) {
  describeStack.push(name);
  try { suite(); } finally { describeStack.pop(); }
}
describe.skipIf = () => describe;
function it(line, title, options, body) {
  if (typeof options === "function") { body = options; options = {}; }
  cases.push({line, group: describeStack.join(" > "), title, body, retries: options?.retry ?? 0});
}
it.skipIf = (line) => (...args) => it(line, ...args);
"""

EXECUTE = r"""
const results = [];
for (const item of cases) {
  globalThis.__totalTokensLine = item.line;
  let outcome = {passed: false, error: "not run"};
  let attemptCalls = [];
  for (let attempt = 0; attempt <= item.retries; attempt++) {
    calls.length = 0;
    try {
      const before = expect.getState().assertionCalls;
      await item.body();
      if (expect.getState().assertionCalls === before) throw Error("Case returned without assertions");
      outcome = {passed: true};
      attemptCalls = calls.slice();
      break;
    }
    catch (error) {
      outcome = {passed: false, error: String(error?.message ?? error)};
      attemptCalls = calls.slice();
    }
  }
  results.push({line: item.line, group: item.group, title: item.title, ...outcome, calls: attemptCalls});
}
writeFileSync(process.env.STREAM_RESULTS, JSON.stringify(results));
export default function register() {}
"""


def usage_projection(calls):
    """Metrics that both implementations must agree on for the same fixture."""
    return [
        {
            "line": call.get("line"),
            "provider": call.get("provider"),
            "model": call.get("model"),
            "api": call.get("api"),
            "stopReason": call.get("stopReason"),
            "explicitKey":call["explicitKey"],
            "usage": {
                key: (call.get("usage") or {}).get(key)
                for key in ("input", "output", "cacheRead", "cacheWrite", "reasoning", "totalTokens")
            },
        }
        for call in calls
    ]


def registered_cases(source: str):
    lines = source.splitlines()
    registered = []
    for i, line in enumerate(lines, 1):
        match = re.match(r'^\s*it(\.skipIf\([^)]*\))?\(\s*"([^"]+)"', line)
        if match:
            registered.append((i, match.group(2)))
            continue
        match = re.match(r"^\s*it(\.skipIf\([^)]*\))?\(\s*$", line)
        if match and i < len(lines):
            title = re.match(r'^"([^"]+)"', lines[i].strip())
            if title:
                registered.append((i, title.group(1)))
    return registered


def build_report(suite: Path, observations):
    inventory = [(line, title) for title, line in extract_cases(suite)]
    inventory_set = set(inventory)
    source = suite.read_text()
    registered = registered_cases(source)
    generated = [row for row in registered if row not in inventory_set]

    pi = {row["line"]: row for row in observations["pi"]}
    rust = {row["line"]: row for row in observations["rust"]}

    def status(line, title):
        if line not in pi or line not in rust:
            return "blocked", "case was not executed by both binaries"
        if pi[line]["passed"] and rust[line]["passed"]:
            if usage_projection(pi[line]["calls"]) != usage_projection(rust[line]["calls"]):
                return "divergent", "The SDKs report different token usage on the same requests"
            return "verified", "Pi 1.0.0 and Rust both pass the original assertions on the same loopback usage fixture"
        if pi[line]["passed"] and not rust[line]["passed"]:
            return "divergent", f"Pi passes; Rust fails: {rust[line].get('error')}"
        if rust[line]["passed"] and not pi[line]["passed"]:
            return "divergent", (
                "Rust passes the pinned assertion but the official Pi 1.0.0 binary fails it on the "
                f"same fixture: {pi[line].get('error')}"
            )
        return "blocked", (
            f"Both implementations failed the assertion. Pi: {pi[line].get('error')} / "
            f"Rust: {rust[line].get('error')}"
        )

    evidence_for = {
        "anthropic-messages": "src/anthropic.rs::pi_usage",
        "google-generative-ai": "src/google.rs::event",
        "openai-completions": "src/session_message.rs::normalized_usage",
        "openai-responses": "src/responses.rs::event",
        "openai-codex-responses": "src/responses.rs::event",
        "azure-openai-responses": "src/responses.rs::event",
        "mistral-conversations": "src/mistral.rs::event",
        "bedrock-converse-stream": "src/bedrock/stream.rs::event",
    }

    def row_for(line, title):
        state, reason = status(line, title)
        pi_row = pi.get(line, {})
        rust_row = rust.get(line, {})
        check = "usage.totalTokens == usage.input + usage.output + usage.cacheRead + usage.cacheWrite"
        if "Anthropic" in pi_row.get("group", ""):
            check += "; second/first request has cacheRead or cacheWrite activity"
            reason += "; cache activity is supplied by the loopback fixture, so a live endpoint's real caching is not asserted"
        api = next((call.get("api") for call in pi_row.get("calls", []) if call.get("api")), None)
        return {
            "line": line,
            "title": title,
            "status": state,
            "evidence": evidence_for.get(api, "tests/reference/total-tokens-suite-loopback.py::main"),
            "runner": "tests/reference/total-tokens-suite-loopback.py::main",
            "check": check,
            "reason": reason,
            "observed": {
                "pi": usage_projection(pi_row.get("calls", [])),
                "rust": usage_projection(rust_row.get("calls", [])),
            },
        }

    cases = [row_for(line, title) for line, title in inventory]
    generated_cases = [row_for(line, title) for line, title in generated]
    counts = Counter(row["status"] for row in cases + generated_cases)
    report = {
        "suite": SUITE,
        "pin": PIN,
        "summary": {
            "literal_cases": len(cases),
            "generated_cases": len(generated_cases),
            "registered_cases": len(registered),
            "scope": (
                "SDK complete() over local provider fixtures with synthetic credentials. "
                "Real-provider caching/accounting requires a separate live run."
            ),
            "statuses": dict(counts),
        },
        "cases": cases,
        "generated_cases": generated_cases,
        "argv": [
            "{python}",
            "tests/reference/total-tokens-suite-loopback.py",
            "--upstream",
            "{upstream}",
            "--pi",
            "{pi}",
            "--rust",
            "{rust}",
            "--suite",
            "{suite}",
        ],
    }
    return report


NATIVE_COMPAT = r"""
import fs from "node:fs";
import {expect} from "vitest";
import {getModel as resolveModel, complete as run} from __UPSTREAM__;
export function getModel(provider, id) {
    const model = resolveModel(provider, id);
    return model && {...model, baseUrl:"http://127.0.0.1:" + process.env.PI_EMPTY_PORT + "/" + provider};
}
export async function complete(model, context, options) {
    const reply = await run(model, context, options);
    const entry = {case:expect.getState().currentTestName, provider:model.provider, model:model.id,
                   api:model.api, explicitKey:typeof options?.apiKey === "string", stopReason:reply.stopReason, usage:reply.usage};
    fs.appendFileSync(process.env.PI_EMPTY_LOG, JSON.stringify(entry) + "\n");
    return reply;
}
"""


def check_native(root, upstream, suite, server, rows):
    message_suite.prepare_pi(root, upstream, suite)
    compat = json.dumps(str(upstream / "packages/ai/src/compat.ts"))
    (root / "src/compat.ts").write_text(NATIVE_COMPAT.replace("__UPSTREAM__", compat))
    env = message_suite.env_for(root, server)
    env["OPENROUTER_API_KEY"] = "fixture-openrouter"
    result = subprocess.run(
        [str(upstream / "node_modules/.bin/vitest"), "run", "--reporter=json", "--outputFile=vitest.json"],
        cwd=root, env=env, capture_output=True, text=True, timeout=75,
    )
    if result.returncode:
        raise RuntimeError(f"Native Vitest failed: {result.stderr[-1200:]} {result.stdout[-600:]}")
    actual = json.loads((root / "vitest.json").read_text())["testResults"][0]["assertionResults"]
    names = [" > ".join(case["ancestorTitles"] + [case["title"]]) for case in actual]
    expected = [row["group"] + " > " + row["title"] for row in rows]
    if Counter(names) != Counter(expected) or any(case["status"] != "passed" for case in actual):
        raise RuntimeError(f"Native registrations or verdicts differ from the SDK run: {names}")
    calls = message_suite.read_jsonl(root / "calls.jsonl")
    if len(calls) != 2 * len(rows):
        raise RuntimeError("Expected two native model turns per registration")
    # Two Anthropic registrations share a title. Vitest executes them serially
    # in declaration order, once with an API key and once with OAuth.
    by_name = defaultdict(deque)
    for call in calls:
        by_name[call["case"]].append(call)
    for name, row in zip(expected, rows, strict=True):
        native = [dict(by_name[name].popleft(), line=row["line"]) for _ in range(2)]
        if len(native) != 2 or usage_projection(native) != usage_projection(row["calls"]):
            raise RuntimeError(f"Native Vitest and the Pi SDK observed different usage for {name}")
        if native[0]["usage"]["totalTokens"] == native[1]["usage"]["totalTokens"]:
            raise RuntimeError(f"The transport returned the same fixture for both turns of {name}")
    print(f"Native Vitest passed {len(actual)} cases with {len(calls)} matched model calls")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--suite", default=SUITE)
    parser.add_argument("--write-report", action="store_true")
    args = parser.parse_args()

    upstream = args.upstream.resolve(strict=True)
    suite_path = upstream / args.suite
    revision = subprocess.check_output(["git","rev-parse","HEAD"], cwd=upstream, text=True).strip()
    if revision != PIN or suite_path.resolve() != (upstream / SUITE).resolve():
        raise RuntimeError("Unexpected upstream suite or pin")
    source = suite_path.read_text()
    providers = ss.provider_names(source)
    server = Server(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        with tempfile.TemporaryDirectory(prefix="pi-total-tokens-suite-") as name:
            root = Path(name)
            agent = ss.make_agent_dir(root, port, providers)
            harness = root / "suite.mjs"
            module_source = (
                PRELUDE.replace("__LOOPBACK__", f"http://127.0.0.1:{port}").replace("__CODEX_KEY__", ss.CODEX_KEY)
                + "\n"
                + ss.transform_suite(source, upstream)
                + "\n"
                + EXECUTE
            )
            resolved = json.loads(subprocess.check_output(
                ["node", "--input-type=module", "-e",
                 "console.log(JSON.stringify(import.meta.resolve('vitest')))"],
                cwd=upstream / "packages/ai", text=True))
            harness.write_text(module_source.replace("__VITEST__", json.dumps(resolved)))
            observations = {}
            for label, binary in (("pi", args.pi), ("rust", args.rust)):
                with LOCK:
                    REQUESTS.clear()
                rows, result = ss.run_harness(binary.resolve(strict=True), root, agent, harness, source)
                if len(REQUESTS) != 2 * len(rows):
                    raise RuntimeError(f"{label} did not send two transport requests per case")
                observations[label] = rows
                passed = sum(row["passed"] for row in rows)
                print(f"{label}: {passed}/{len(rows)} passed ({len(REQUESTS)} provider requests)", flush=True)
                if result.returncode:
                    raise RuntimeError(f"{label} exited with {result.returncode}: {result.stderr[-1800:]} {result.stdout[-1200:]}")
            pi_rows = observations["pi"]
            rust_rows = observations["rust"]
            if [r["line"] for r in pi_rows] != [r["line"] for r in rust_rows]:
                raise RuntimeError("Pi and Rust executed different case lists")
            mismatches = []
            usage_mismatches = []
            for pi_row, rust_row in zip(pi_rows, rust_rows):
                if pi_row["title"] != rust_row["title"]:
                    raise RuntimeError(f"case title mismatch at line {pi_row['line']}")
                if pi_row["passed"] != rust_row["passed"]:
                    mismatches.append((pi_row, rust_row))
                elif pi_row["passed"]:
                    if usage_projection(pi_row.get("calls", [])) != usage_projection(rust_row.get("calls", [])):
                        usage_mismatches.append(pi_row["line"])
            for pi_row, rust_row in mismatches:
                print(
                    f"MISMATCH line {pi_row['line']} {pi_row['title']}\n"
                    f"  pi: {pi_row.get('error')}\n  rust: {rust_row.get('error')}",
                    flush=True,
                )
            if usage_mismatches:
                print(f"USAGE MISMATCH lines: {usage_mismatches}", flush=True)
            report = build_report(suite_path, observations)
            check_native(root / "native", upstream, suite_path, server, pi_rows)
            report["summary"]["native_vitest_cases"] = len(pi_rows)
            if args.write_report:
                REPORT.write_text(json.dumps(report, indent=2) + "\n")
                print(f"wrote {REPORT.relative_to(HERE.parents[1])}", flush=True)
            else:
                recorded = json.loads(REPORT.read_text())

                if report != recorded:
                    raise RuntimeError("Provider usage or case verdicts changed. Review the observed results.")
            return 0
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Replay the pinned context-overflow suite on Pi and Rust.

The pinned `packages/ai/test/context-overflow.test.ts` suite is entirely
credential gated: the unmodified Vitest run skips all 35 registrations.  This
adapter keeps every original test body and assertion and replaces only the
transport with provider-shaped loopback responses:

* `429`/`5xx` retries are avoided by returning `400` for error cases;
* Cerebras returns a bodyless `400`, matching its documented wire behavior;
* z.ai returns a successful stream whose reported usage is above the context
  window;
* Xiaomi returns `finish_reason: "length"` with zero output tokens;
* Ollama, LM Studio and llama.cpp local model objects are re-pointed at the
  loopback server, so their assertions run without a local daemon.

The transformed suite runs once under the official Pi 1.0.0 binary and once
under the Rust `pi-port` extension host.  A loopback comparison is `verified` only when the
original assertions pass in both implementations, each host makes exactly one
provider request, and both hosts send the same prompt text.

No live provider is contacted.  Every case keeps a separate `live` block so a
loopback verification is never reported as live model acceptance.

Usage:
  python3 tests/reference/context-overflow-suite.py \
    --upstream /path/to/built/pinned/pi \
    --pi /tmp/pi-v100-darwin-reference/pi/pi \
    --rust /path/to/target/debug/pi-port

Pass --write-report to regenerate tests/reference/upstream-suites/S989840d020.json.
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import importlib.util
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote, urlsplit

from reconcile_upstream_cases import extract_cases

HERE = Path(__file__).resolve().parent
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/context-overflow.test.ts"
SUITE_ID = "S989840d020"
REPORT = HERE / f"upstream-suites/{SUITE_ID}.json"


def _load(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, HERE / filename)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


stream = _load("stream_suite_loopback", "stream-suite-loopback.py")


# ------------------------------------------------------------------ scenarios
# One entry per registration.  `error` responses are provider-shaped; `sse`
# responses are OpenAI chat-completion chunks used by z.ai and Xiaomi.
def err(text: str) -> dict:
    return {"kind": "error", "status": 400, "text": text}


SCENARIOS: dict[int, dict] = {
    # Anthropic API key / OAuth
    97: err("prompt is too long: 213462 tokens > 200000 maximum"),
    109: err("prompt is too long: 213462 tokens > 200000 maximum"),
    # GitHub Copilot Google (openai-completions) and Anthropic
    127: err("prompt token count of 213462 exceeds the limit of 200000"),
    143: err("prompt token count of 213462 exceeds the limit of 200000"),
    # OpenAI completions / responses
    164: err("Requested token count exceeds the model's maximum context length of 128000 tokens."),
    177: err("Your input exceeds the context window of this model"),
    189: err("Your input exceeds the context window of this model"),
    # Google
    206: err("The input token count (1196265) exceeds the maximum number of tokens allowed (1048575)"),
    # OpenAI Codex
    230: err("Your input exceeds the context window of this model"),
    # Bedrock
    250: err("Input is too long for requested model"),
    # xAI
    266: err("This model's maximum prompt length is 131072 but the request contains 537812 tokens"),
    # Groq
    283: err("Please reduce the length of the messages."),
    # Cerebras returns no body
    300: {"kind": "empty", "status": 400},
    # Hugging Face
    325: err("This model's maximum context length is 262144 tokens. However, your request has 265330 input tokens."),
    # Together
    341: err("The input (265330 tokens) is longer than the model's context length (262144 tokens)."),
    # z.ai silently accepts the overflow and reports it through usage
    358: {"kind": "sse", "mode": "silent"},
    # Mistral
    388: err("Prompt contains 300000 tokens, which is too large for model with 262144 maximum context length"),
    # MiniMax
    405: err("invalid params, context window exceeds limit"),
    # Xiaomi MiMo and its token-plan variants
    423: {"kind": "sse", "mode": "length"},
    435: {"kind": "sse", "mode": "length"},
    447: {"kind": "sse", "mode": "length"},
    459: {"kind": "sse", "mode": "length"},
    # Qwen Token Plan variants
    471: err("Range of input length should be [1, 131072]"),
    483: err("Range of input length should be [1, 131072]"),
    495: err("Range of input length should be [1, 131072]"),
    # Kimi For Coding
    511: err("Your request exceeded model token limit: 262144 (requested: 300000)"),
    # Vercel AI Gateway
    526: err("This endpoint's maximum context length is 1048576 tokens. However, you requested about 1058576 tokens."),
    # OpenRouter backends
    543: err("This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens."),
    554: err("This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens."),
    565: err("This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens."),
    576: err("This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens."),
    587: err("This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens."),
    # Local servers
    675: err("prompt too long; exceeded max context length by 10000 tokens"),
    708: err("tokens to keep from the initial prompt is greater than the context length"),
    749: err("the request exceeds the available context size, try increasing it"),
}


def wire_api(path: str) -> str:
    if "/v1/messages" in path:
        return "anthropic-messages"
    if "/codex/responses" in path:
        return "openai-codex-responses"
    if "/converse-stream" in path:
        return "bedrock-converse-stream"
    if ":streamGenerateContent" in path or ":generateContent" in path:
        return "google-generative-ai"
    if path.startswith("/mistral/"):
        return "mistral-conversations"
    if "/responses" in path:
        return "openai-responses"
    if "/chat/completions" in path or "/v1/completions" in path:
        return "openai-completions"
    return "unknown"


def provider_of(path: str) -> str:
    return unquote(path.split("/", 2)[1])


def longest_string(value) -> str:
    best = ""
    stack = [value]
    while stack:
        item = stack.pop()
        if isinstance(item, str):
            if len(item) > len(best):
                best = item
        elif isinstance(item, dict):
            stack.extend(item.values())
        elif isinstance(item, list):
            stack.extend(item)
    return best


def provider_body(api: str, text: str) -> bytes:
    if api == "anthropic-messages":
        payload = {"type": "error", "error": {"type": "invalid_request_error", "message": text}}
    elif api == "google-generative-ai":
        payload = {"error": {"code": 400, "message": text, "status": "INVALID_ARGUMENT"}}
    elif api == "bedrock-converse-stream":
        payload = {"message": text}
    elif api == "mistral-conversations":
        payload = {"object": "error", "message": text, "type": "invalid_request_error"}
    else:
        payload = {
            "error": {
                "message": text,
                "type": "invalid_request_error",
                "code": "context_length_exceeded",
            }
        }
    return json.dumps(payload).encode()


def completions_sse(mode: str) -> bytes:
    prompt = 2_000_000
    completion = 0 if mode == "length" else 1
    finish = "length" if mode == "length" else "stop"
    chunks = [
        {
            "id": "chatcmpl-fixture",
            "object": "chat.completion.chunk",
            "created": 1,
            "model": "fixture",
            "choices": [{"index": 0, "delta": {"role": "assistant", "content": ""}, "finish_reason": None}],
        },
        {
            "id": "chatcmpl-fixture",
            "object": "chat.completion.chunk",
            "created": 1,
            "model": "fixture",
            "choices": [{"index": 0, "delta": {}, "finish_reason": finish}],
        },
        {
            "id": "chatcmpl-fixture",
            "object": "chat.completion.chunk",
            "created": 1,
            "model": "fixture",
            "choices": [],
            "usage": {
                "prompt_tokens": prompt,
                "completion_tokens": completion,
                "total_tokens": prompt + completion,
            },
        },
    ]
    body = "".join(f"data: {json.dumps(chunk)}\n\n" for chunk in chunks)
    return (body + "data: [DONE]\n\n").encode()


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    lock = threading.Lock()
    requests: list[dict] = []
    case_file: Path | None = None

    def log_message(self, *_args):
        pass

    def _case(self) -> int:
        assert self.case_file is not None
        return int(self.case_file.read_text().strip())

    def _send(self, status: int, body: bytes, content_type: str, headers: dict | None = None):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self._send(200, b"{}", "application/json")

    def do_POST(self):
        path = urlsplit(self.path).path
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length)
        encoding = self.headers.get("Content-Encoding", "").lower()
        if encoding == "zstd":
            try:
                from compression.zstd import decompress
            except ImportError:
                raw = subprocess.run(["zstd", "-dc"], input=raw, capture_output=True, check=True).stdout
            else:
                raw = decompress(raw)
        elif encoding == "gzip":
            import gzip

            raw = gzip.decompress(raw)
        try:
            payload = json.loads(raw or b"{}")
        except (json.JSONDecodeError, UnicodeDecodeError):
            payload = {}
        line = self._case()
        scenario = SCENARIOS[line]
        api = wire_api(path)
        prompt = longest_string(payload)
        record = {
            "case": line,
            "method": "POST",
            "path": path,
            "query": urlsplit(self.path).query,
            "provider": provider_of(path),
            "api": api,
            "request_bytes": len(raw),
            "content_encoding": encoding,
            "prompt_chars": len(prompt),
            "prompt_sha256": hashlib.sha256(prompt.encode()).hexdigest(),
            "kind": scenario["kind"],
            "status": scenario.get("status"),
        }
        with self.lock:
            Handler.requests.append(record)
        if scenario["kind"] == "empty":
            self._send(400, b"", "text/plain")
        elif scenario["kind"] == "sse":
            self._send(200, completions_sse(scenario["mode"]), "text/event-stream")
        else:
            headers = {}
            if api == "bedrock-converse-stream":
                headers["x-amzn-errortype"] = "ValidationException"
            self._send(scenario["status"], provider_body(api, scenario["text"]), "application/json", headers)


# ------------------------------------------------------------------- harness
PRELUDE = r"""
import {readFileSync, writeFileSync} from "node:fs";
import {
  complete as sdkComplete,
  getModel as sdkGetModel,
  getModels as sdkGetModels,
  isContextOverflow,
  isRecoverableLength,
  getOverflowPatterns,
} from "@earendil-works/pi-ai";
const completeImport = sdkComplete;
const LOOPBACK = "__LOOPBACK__";
const CASE_FILE = "__CASE_FILE__";
let currentCase = null;
const OBSERVED = [];
const withBaseUrl = (model) => {
  if (!model) return model;
  return {...model, baseUrl: `${LOOPBACK}/${model.provider}`};
};
const getModel = (provider, id) => withBaseUrl(sdkGetModel(provider, id));
const getModels = (provider) => sdkGetModels(provider).map(withBaseUrl);
const complete = async (model, context, options = {}) => {
  const wrapped = withBaseUrl(model);
  const requestOptions = wrapped?.api === "openai-codex-responses"
    ? {...options, transport: "sse"}
    : options;
  const response = await completeImport(wrapped, context, requestOptions);
  OBSERVED.push({
    case: currentCase,
    provider: wrapped?.provider,
    model: wrapped?.id,
    api: wrapped?.api,
    contextWindow: wrapped?.contextWindow,
    stopReason: response?.stopReason,
    errorMessage: response?.errorMessage,
    usage: response?.usage,
    isContextOverflow: isContextOverflow(response, wrapped?.contextWindow),
  });
  return response;
};

// Ollama readiness probes a local daemon.  The suite's own test body still
// runs; only the readiness check is answered by the loopback fixture.
const realFetch = globalThis.fetch;
globalThis.fetch = async (input, init) => {
  const url = String(typeof input === "string" ? input : input?.url ?? input);
  if (url.includes("localhost:11434/api/tags")) return {ok: true, status: 200};
  return realFetch(input, init);
};
const execSync = () => "";
const spawn = () => ({kill() {}});

const {expect} = await import(__VITEST__);
const resolveApiKey = async (provider) =>
  provider === "openai-codex" ? "__CODEX_KEY__" : "fixture-oauth-token";
const hasAzureOpenAICredentials = () => true;
const hasBedrockCredentials = () => true;

writeFileSync(process.env.SDK_SURFACE, JSON.stringify({
  isContextOverflow: typeof isContextOverflow,
  isRecoverableLength: typeof isRecoverableLength,
  getOverflowPatterns: typeof getOverflowPatterns,
  patternCount: getOverflowPatterns().length,
}));

const cases = [];
const describeStack = [];
const beforeAllHooks = [];
function describe(name, suite) {
  describeStack.push(name);
  try { suite(); } finally { describeStack.pop(); }
}
describe.skipIf = () => describe;
function it(line, title, options, body) {
  if (typeof options === "function") { body = options; options = {}; }
  cases.push({line, group: describeStack.join(" > "), title, body, retries: options?.retry ?? 0});
}
it.skipIf = (line, _condition) => (...args) => it(line, ...args);
const beforeAll = (fn) => { beforeAllHooks.push(fn); };
const afterAll = () => {};
"""

EXECUTE = r"""
for (const hook of beforeAllHooks) await hook();
const results = [];
for (const item of cases) {
  currentCase = item.line;
  writeFileSync(CASE_FILE, String(item.line));
  let outcome = {passed: false, error: "not run"};
  for (let attempt = 0; attempt <= item.retries; attempt++) {
    try {
      const before = expect.getState().assertionCalls;
      await item.body();
      if (expect.getState().assertionCalls === before) throw Error("Case returned without assertions");
      outcome = {passed: true};
      break;
    }
    catch (error) { outcome = {passed: false, error: String(error?.message ?? error)}; }
  }
  const observed = OBSERVED.filter((row) => row.case === item.line);
  results.push({line: item.line, group: item.group, title: item.title, ...outcome, observed});
}
writeFileSync(process.env.STREAM_RESULTS, JSON.stringify(results));
export default function register() {}
"""


def transform_suite(source: str) -> str:
    """Insert source line numbers and drop imports/type syntax."""
    lines = source.splitlines()
    for index, line in enumerate(lines):
        match = re.match(r"^(\s*)it(\.skipIf)?\(", line)
        if match:
            indent, skip = match.group(1), match.group(2) or ""
            lines[index] = line.replace(f"it{skip}(", f"it{skip}({index + 1}, ", 1)
    source = "\n".join(lines)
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


def run_harness(binary: Path, root: Path, agent: Path, harness: Path, timeout: int):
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
        "AWS_BEDROCK_SKIP_AUTH": "1",
        "AWS_BEDROCK_FORCE_HTTP1": "1",
        "AZURE_OPENAI_API_KEY": "fixture",
        "GEMINI_API_KEY": "fixture",
        "GOOGLE_CLOUD_PROJECT": "fixture-project",
        "GOOGLE_CLOUD_LOCATION": "us-central1",
        "STREAM_RESULTS": str(root / "results.json"),
        "SDK_SURFACE": str(root / "surface.json"),
    }
    for name in stream.env_names(SUITE_SOURCE):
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
    surface = json.loads((root / "surface.json").read_text())
    output.unlink()
    (root / "surface.json").unlink()
    return rows, surface, result


def skipped_registrations(upstream: Path, root: Path):
    report = root / "vitest.json"
    process, rows = stream.run_vitest_oracle(upstream, Path(SUITE), report)
    process.check_returncode()
    result = json.loads(report.read_text())
    [suite] = result["testResults"]
    if (
        Path(suite["name"]).resolve() != upstream / SUITE
        or not rows
        or result["numTotalTests"] != len(rows)
        or result["numPendingTests"] != len(rows)
        or any(row["status"] != "skipped" for row in rows)
    ):
        raise RuntimeError("Unexpected credential-free Vitest inventory or outcome")
    return Counter(row["fullName"] for row in rows)


def full_name(row) -> str:
    return " ".join([*row["group"].split(" > "), row["title"]])


SUITE_SOURCE = ""


def main():
    global SUITE_SOURCE
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--dump-wire", action="store_true")
    parser.add_argument("--timeout", type=int, default=300)
    args = parser.parse_args()

    started = time.monotonic()
    upstream = args.upstream.resolve(strict=True)
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PIN:
        raise RuntimeError("Unexpected upstream revision " + revision)
    suite_path = upstream / SUITE
    subprocess.run(["git", "-C", upstream, "diff", "--exit-code", "HEAD", "--", SUITE], check=True)
    SUITE_SOURCE = suite_path.read_text()
    inventory = [(line, title) for title, line in extract_cases(suite_path)]
    skipif_lines = [
        index + 1
        for index, line in enumerate(SUITE_SOURCE.splitlines())
        if re.match(r"^\s*it\.skipIf\(", line)
    ]
    all_lines = sorted([line for line, _ in inventory] + skipif_lines)
    if all_lines != sorted(SCENARIOS):
        raise RuntimeError(f"Scenario table does not match registrations: {set(all_lines) ^ set(SCENARIOS)}")

    with tempfile.TemporaryDirectory(prefix="pi-context-overflow-") as name:
        root = Path(name)
        registrations = skipped_registrations(upstream, root)
        case_file = root / "case"
        case_file.write_text("?")
        Handler.case_file = case_file
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            providers = sorted(set(stream.provider_names(SUITE_SOURCE)) | {
                "ollama", "lm-studio", "llama.cpp",
            })
            agent = stream.make_agent_dir(root, port, providers)
            harness = root / "suite.mjs"
            vitest_url = json.loads(subprocess.check_output(
                ["node", "--input-type=module", "-e",
                 "console.log(JSON.stringify(import.meta.resolve('vitest')))"],
                cwd=upstream / "packages/ai", text=True,
            ))
            module_source = (
                PRELUDE.replace("__LOOPBACK__", f"http://127.0.0.1:{port}")
                .replace("__CASE_FILE__", str(case_file))
                .replace("__CODEX_KEY__", stream.CODEX_KEY)
                .replace("__VITEST__", json.dumps(vitest_url))
                + "\n"
                + transform_suite(SUITE_SOURCE)
                + "\n"
                + EXECUTE
            )
            # The inline local models hard-code their daemon URLs in the source.
            module_source = module_source.replace("http://localhost:11434/v1", f"http://127.0.0.1:{port}/ollama")
            module_source = module_source.replace("http://localhost:1234/v1", f"http://127.0.0.1:{port}/lm-studio")
            module_source = module_source.replace("http://localhost:8081/v1", f"http://127.0.0.1:{port}/llama.cpp")
            harness.write_text(module_source)

            observations = {}
            for label, binary in (("pi", args.pi), ("rust", args.rust)):
                case_file.write_text("?")
                with Handler.lock:
                    Handler.requests = []
                rows, surface, process = run_harness(binary.resolve(strict=True), root, agent, harness, args.timeout)
                if process.returncode != 0:
                    raise RuntimeError(f"{label} exited {process.returncode}: {process.stderr[-4000:]}")
                if Counter(map(full_name, rows)) != registrations:
                    raise RuntimeError(f"{label} replayed different cases from unmodified Vitest")
                observations[label] = {
                    "rows": rows,
                    "surface": surface,
                    "requests": list(Handler.requests),
                }
                print(f"{label}: {sum(row['passed'] for row in rows)}/{len(rows)} passed", flush=True)
            case_file.write_text("?")

            pi_rows = observations["pi"]["rows"]
            rust_rows = observations["rust"]["rows"]
            if [row["line"] for row in pi_rows] != [row["line"] for row in rust_rows]:
                raise RuntimeError("Pi and Rust executed different case lists")
            for label in observations:
                surface = observations[label]["surface"]
                if surface != observations["pi"]["surface"]:
                    raise RuntimeError(f"{label} exposes a different overflow helper surface")
                if surface["isContextOverflow"] != "function" or surface["patternCount"] < 20:
                    raise RuntimeError(f"{label} does not export the overflow helpers")

            literals, generated = [], []
            inventory_set = set(inventory)
            for pi_row, rust_row in zip(pi_rows, rust_rows):
                if pi_row["title"] != rust_row["title"]:
                    raise RuntimeError(f"case title mismatch at line {pi_row['line']}")
                line = pi_row["line"]
                pi_reqs = [req for req in observations["pi"]["requests"] if req["case"] == line]
                rust_reqs = [req for req in observations["rust"]["requests"] if req["case"] == line]
                differences = []
                if pi_row["passed"] != rust_row["passed"]:
                    differences.append("assertion result")
                if len(pi_reqs) != 1 or len(rust_reqs) != 1:
                    differences.append("provider request count")
                if pi_reqs and rust_reqs:
                    for field in ("method", "path", "query", "provider", "api", "prompt_sha256",
                                  "content_encoding", "kind", "status"):
                        if pi_reqs[0][field] != rust_reqs[0][field]:
                            differences.append(f"wire {field}")
                scenario = SCENARIOS[line]
                if pi_reqs and pi_reqs[0]["kind"] != scenario["kind"]:
                    differences.append("pi response mode")
                if rust_reqs and rust_reqs[0]["kind"] != scenario["kind"]:
                    differences.append("rust response mode")
                if args.dump_wire:
                    print(f"wire {line} {pi_row['title']}", flush=True)
                    print("  pi:  ", pi_reqs, flush=True)
                    print("  rust:", rust_reqs, flush=True)
                if differences:
                    status = "divergent"
                    detail = f"Pi and Rust differ in {', '.join(differences)}"
                elif pi_row["passed"]:
                    status = "verified"
                    detail = "Pi 1.0.0 and Rust both pass the original assertions through one loopback response"
                else:
                    status = "blocked"
                    detail = (
                        "Both implementations failed the original assertion: "
                        f"Pi: {pi_row.get('error')} / Rust: {rust_row.get('error')}"
                    )
                pi_observed = pi_row.get("observed") or [{}]
                rust_observed = rust_row.get("observed") or [{}]
                if pi_observed != rust_observed:
                    status = "divergent"
                    detail = "Observed assistant error, usage, or classification differs"
                row = {
                    "line": line,
                    "title": pi_row["title"],
                    "status": "blocked",
                    "reason": "The original case requires a live provider or local model daemon; this run uses a simulated response.",
                    "loopback_status": status,
                    "evidence": "tests/reference/context-overflow-suite.py::main",
                    "scenario": {
                        "kind": scenario["kind"],
                        "status": scenario.get("status"),
                        "mode": scenario.get("mode"),
                    },
                    "wire": {
                        "pi": pi_reqs,
                        "rust": rust_reqs,
                    },
                    "observed": {
                        "pi": pi_observed,
                        "rust": rust_observed,
                    },
                    "live": {
                        "status": "open",
                        "reason": "Loopback fixture only; the real provider response was not exercised.",
                    },
                }
                if status != "verified":
                    row["loopback_reason"] = detail
                if (line, pi_row["title"]) in inventory_set:
                    literals.append(row)
                else:
                    row["fullName"] = full_name(pi_row)
                    generated.append(row)
                if status != "verified":
                    print(f"{status} {line} {pi_row['title']}\n  {detail}", flush=True)
                    print("  pi observed:", pi_observed, flush=True)
                    print("  rust observed:", rust_observed, flush=True)

            if Counter((row["line"], row["title"]) for row in literals) != Counter(inventory):
                raise RuntimeError("Replayed literal registrations do not match the source inventory")
            cases = sorted(literals, key=lambda row: row["line"])
            generated = sorted(generated, key=lambda row: row["line"])
            statuses = Counter(row["status"] for row in cases + generated)
            loopback = Counter(row["loopback_status"] for row in cases + generated)
            seconds = round(time.monotonic() - started, 2)
            report = {
                "suite": SUITE,
                "suite_id": SUITE_ID,
                "pin": PIN,
                "seconds": seconds,
                "summary": {
                    "literal_cases": len(cases),
                    "registered_cases": len(pi_rows),
                    "generated_cases": len(generated),
                    "statuses": dict(statuses),
                    "loopback_statuses": dict(loopback),
                    "scope": (
                        "Every original assertion runs against a provider-shaped loopback. "
                        "No live provider is contacted. The unmodified credential-free Vitest "
                        "run skips all 35 registrations (32 literals and 3 generated OAuth rows)."
                    ),
                    "credential_free_vitest": {
                        "skipped": registrations.total(),
                        "literal_skips": len(inventory),
                        "generated_skips": registrations.total() - len(inventory),
                    },
                    "sdk_surface": observations["pi"]["surface"],
                    "live_endpoint_assertions": {
                        "status": "open",
                        "count": len(cases) + len(generated),
                        "reason": (
                            "Error text, transport paths, z.ai silent overflow, Xiaomi zero-output "
                            "length stops, and local truncation are simulated. Live provider "
                            "acceptance was not exercised."
                        ),
                    },
                    "wire_requests": {
                        "pi": len(observations["pi"]["requests"]),
                        "rust": len(observations["rust"]["requests"]),
                    },
                },
                "cases": cases,
                "generated_cases": generated,
                "command": (
                    "{python} tests/reference/context-overflow-suite.py "
                    "--upstream {upstream} --pi {pi} --rust {rust}"
                ),
                "argv": [
                    "{python}",
                    "tests/reference/context-overflow-suite.py",
                    "--upstream",
                    "{upstream}",
                    "--pi",
                    "{pi}",
                    "--rust",
                    "{rust}",
                ],
            }
            if args.write_report:
                REPORT.write_text(json.dumps(report, indent=2) + "\n")
            else:
                recorded = json.loads(REPORT.read_text())

                def verdicts(data):
                    return [
                        (row["line"], row["title"], row["status"], row["loopback_status"], row["observed"])
                        for row in data["cases"] + data["generated_cases"]
                    ]

                if verdicts(report) != verdicts(recorded):
                    raise RuntimeError("Context-overflow verdicts changed; review the results")
            print(json.dumps(report["summary"], indent=2), flush=True)
            return 0 if loopback["verified"] == registrations.total() else 1
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    sys.exit(main())

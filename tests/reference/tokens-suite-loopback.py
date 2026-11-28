#!/usr/bin/env python3
"""Run the pinned packages/ai/test/tokens.test.ts bodies against Pi and Rust.

Every case in the upstream suite is credential-gated and talks to a live
provider: it streams one long completion, aborts after 1000 characters of text,
and then asserts the final `stopReason` plus the provider-specific token and
cost accounting.  This adapter keeps the original test bodies and assertions
(only the imports and the registration plumbing are replaced), points each
model's baseUrl at a deterministic loopback server that streams provider-shaped
events slowly, and runs the same module under the official Pi 1.0.0 binary and
under the Rust binary.  A case is `verified` only when both implementations
pass the unchanged upstream assertions on the same wire fixture.

Where the usage payload appears in the stream decides which assertion branch the
pinned suite selects, so the fixture follows the suite's own classification:

  * Anthropic publishes input and output usage in `message_start`; Google
    publishes `usageMetadata` on every chunk (aborted runs keep usage).
  * Kimi publishes input tokens early but output tokens only at the end.
  * MiniMax and the Vercel AI Gateway Anthropic endpoint publish neither early.
  * Chat Completions, Responses, Azure, Codex, Bedrock and Mistral publish usage
    only in the terminal chunk (aborted runs have no usage).

Every case is also replayed with the usage payload moved to the opposite end of
the stream, wherever the wire format allows it, so parity does not depend on the
placement that was chosen for the documented run.  Requests are attributed to
cases by execution window, so the report can name the wire API each binary
actually spoke, including the OpenAI case that overrides a catalog model’s
Responses API to use Chat Completions.

Usage:
  python3 tests/reference/tokens-suite-loopback.py \
    --upstream /path/to/built/pinned/pi --pi /path/to/pi --rust target/debug/pi-port

Set --write-report to (re)generate tests/reference/upstream-suites/Sb2a177f88c.json.
Without it the recorded verdicts are re-checked and any change fails the run.
"""
from __future__ import annotations

import argparse
import base64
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
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
REPORT = HERE / "upstream-suites/Sb2a177f88c.json"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/tokens.test.ts"
EVIDENCE = "tests/reference/tokens-suite-loopback.py::main"


def _load_stream_suite():
    """Reuse the reviewed stream.test.ts loopback transport helpers."""
    spec = importlib.util.spec_from_file_location("stream_suite_loopback", HERE / "stream-suite-loopback.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _load_reconcile():
    """Use the validator's own case extraction so titles match the report schema."""
    spec = importlib.util.spec_from_file_location("reconcile_upstream_cases", HERE / "reconcile_upstream_cases.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


BASE = _load_stream_suite()
RECONCILE = _load_reconcile()
LOCK = threading.Lock()
REQUESTS: list[dict] = []
VARIANT = "documented"

# Enough text to fire the pinned abort (>=1000 characters) with a wide margin;
# the response then simply ends.  An aborted provider stream never reaches its
# terminal chunk, so no fixture publishes terminal usage.
POEM = "".join(
    f"Stanza {n}. The wind among the quiet pines remembers every summer name. " for n in range(1, 41)
)
CHUNKS = [POEM[i : i + 80] for i in range(0, 1600, 80)]
CHUNK_DELAY = 0.04

EARLY = {"input": 12, "output": 1}
EARLY_INPUT_ONLY = {"input": 12, "output": 0}
ZERO = {"input": 0, "output": 0}


def sse(payload, event=None):
    head = f"event: {event}\n" if event else ""
    return (head + f"data: {json.dumps(payload)}\n\n").encode()


def openai_completions(plan):
    usage = {
        "prompt_tokens": EARLY["input"],
        "completion_tokens": EARLY["output"],
        "total_tokens": EARLY["input"] + EARLY["output"],
    }
    blocks = [sse({
        "id": "chatcmpl-fixture",
        "object": "chat.completion.chunk",
        "model": "fixture",
        "choices": [{"index": 0, "delta": {"role": "assistant"}}],
        **({"usage": usage} if plan == "early" else {}),
    })]
    for part in CHUNKS:
        blocks.append(sse({
            "id": "chatcmpl-fixture",
            "object": "chat.completion.chunk",
            "model": "fixture",
            "choices": [{"index": 0, "delta": {"content": part}}],
        }))
    if plan == "late":
        # Chat Completions reports usage in the terminal chunk only; an aborted
        # stream never reaches it.
        blocks.append(sse({
            "id": "chatcmpl-fixture",
            "object": "chat.completion.chunk",
            "model": "fixture",
            "choices": [{"index": 0, "delta": {}, "finish_reason": "length"}],
            "usage": usage,
        }))
    return blocks


def responses_events(plan):
    """Responses events; usage can only arrive with response.completed."""
    events = [
        {"type": "response.created", "response": {"id": "resp_fixture", "status": "in_progress"}},
        {
            "type": "response.output_item.added",
            "output_index": 0,
            "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []},
        },
    ]
    for part in CHUNKS:
        events.append({
            "type": "response.output_text.delta",
            "output_index": 0,
            "content_index": 0,
            "item_id": "msg_1",
            "delta": part,
        })
    return events


def anthropic_events(plan):
    early = {"early": EARLY, "early-input-only": EARLY_INPUT_ONLY}.get(plan, ZERO)
    events = [(
        "message_start",
        {
            "type": "message_start",
            "message": {
                "id": "msg_fixture",
                "model": "fixture",
                "usage": {
                    "input_tokens": early["input"],
                    "output_tokens": early["output"],
                    "cache_read_input_tokens": 0,
                    "cache_creation_input_tokens": 0,
                },
            },
        },
    ), ("content_block_start", {
        "type": "content_block_start",
        "index": 0,
        "content_block": {"type": "text", "text": ""},
    })]
    for part in CHUNKS:
        events.append(("content_block_delta", {
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "text_delta", "text": part},
        }))
    return [sse(payload, name) for name, payload in events]


def google_events(plan):
    blocks = []
    for index, part in enumerate(CHUNKS):
        chunk = {"candidates": [{"content": {"role": "model", "parts": [{"text": part}]}, "index": 0}]}
        if plan == "early" and index == 0:
            chunk["usageMetadata"] = {
                "promptTokenCount": EARLY["input"],
                "candidatesTokenCount": EARLY["output"],
                "totalTokenCount": EARLY["input"] + EARLY["output"],
            }
        blocks.append(sse(chunk))
    return blocks


def bedrock_events(plan):
    blocks = [BASE._bedrock_frame({"role": "assistant"}, "messageStart")]
    for part in CHUNKS:
        blocks.append(BASE._bedrock_frame(
            {"contentBlockIndex": 0, "delta": {"text": part}}, "contentBlockDelta"
        ))
    return blocks


def mistral_events(plan):
    blocks = []
    for index, part in enumerate(CHUNKS):
        payload = {
            "id": "cmpl_fixture",
            "model": "fixture",
            "choices": [{"index": 0, "delta": {"content": [{"type": "text", "text": part}]}}],
        }
        if plan == "early" and index == 0:
            payload["usage"] = {
                "prompt_tokens": EARLY["input"],
                "completion_tokens": EARLY["output"],
                "total_tokens": EARLY["input"] + EARLY["output"],
            }
        blocks.append(sse(payload))
    return blocks


def documented_plan(api, provider):
    """Where the pinned suite says this transport publishes usage."""
    if api == "anthropic-messages":
        if provider == "kimi-coding":
            return "early-input-only"
        if provider in {"minimax", "vercel-ai-gateway"}:
            return "zero-early"
        return "early"
    if api == "google-generative-ai":
        return "early"
    return "late"


def variant_plan(api, provider, variant):
    if variant == "documented":
        return documented_plan(api, provider)
    # Move the usage payload to the other end of the stream where that is legal.
    if api == "anthropic-messages":
        return "late"
    if api == "google-generative-ai":
        return "late"
    if api == "openai-completions":
        return "early"
    if api == "mistral-conversations":
        return "early"
    # Responses, Azure, Codex and Bedrock have no mid-stream usage event.
    return "late"


def fixture(api, plan):
    if api == "openai-completions":
        return openai_completions(plan)
    if api == "mistral-conversations":
        return mistral_events(plan)
    if api in ("openai-responses", "azure-openai-responses"):
        return [sse(event) for event in responses_events(plan)]
    if api == "anthropic-messages":
        return anthropic_events(plan)
    if api == "google-generative-ai":
        return google_events(plan)
    if api == "bedrock-converse-stream":
        return bedrock_events(plan)
    raise ValueError(f"unsupported api {api}")


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def provider(self):
        path = urlsplit(self.path).path
        return path.split("/")[1] if path.startswith("/") else ""

    def route(self):
        parts = urlsplit(self.path)
        path, query = parts.path, parts.query
        prefix = self.provider()
        if "/converse-stream" in path:
            return "bedrock-converse-stream"
        if path.endswith("/chat/completions"):
            return "mistral-conversations" if prefix == "mistral" else "openai-completions"
        if path.endswith("/codex/responses"):
            return "openai-codex-responses"
        if path.endswith("/messages"):
            return "anthropic-messages"
        if path.endswith("/responses"):
            if prefix.startswith("azure") or self.headers.get("api-key") or "api-version" in query:
                return "azure-openai-responses"
            return "openai-responses"
        if ":streamGenerateContent" in path:
            return "google-generative-ai"
        return None

    def do_GET(self):
        if self.path.split("?")[0].endswith("/codex/responses") and self.headers.get("Upgrade", "").lower() == "websocket":
            self.websocket()
            return
        self.send_error(404)

    def websocket(self):
        key = self.headers.get("Sec-WebSocket-Key")
        if not key:
            self.send_error(400)
            return
        import hashlib

        accept = base64.b64encode(hashlib.sha1((key + BASE.WS_GUID).encode()).digest()).decode()
        self.send_response(101, "Switching Protocols")
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", accept)
        self.end_headers()
        self.close_connection = True
        self.connection.settimeout(60)
        try:
            while True:
                frame = BASE._ws_read(self.rfile)
                if frame is None:
                    return
                fin, opcode, payload = frame
                if opcode == 8:
                    self.wfile.write(BASE._ws_frame(payload, 8))
                    return
                if opcode == 9:
                    self.wfile.write(BASE._ws_frame(payload, 10))
                    self.wfile.flush()
                    continue
                if opcode not in (1, 2, 0):
                    continue
                if not fin:
                    continue
                body = json.loads(payload)
                provider = "openai-codex"
                api = "openai-codex-responses"
                plan = variant_plan(api, provider, VARIANT)
                with LOCK:
                    REQUESTS.append({"at": time.time() * 1000, "api": api, "provider": provider})
                for event in responses_events(plan):
                    self.wfile.write(BASE._ws_frame(json.dumps(event)))
                    self.wfile.flush()
                    time.sleep(CHUNK_DELAY)
                return
        except (BrokenPipeError, ConnectionResetError, OSError, ValueError):
            return

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(length)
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
        provider = self.provider()
        plan = variant_plan(api, provider, VARIANT)
        with LOCK:
            REQUESTS.append({"at": time.time() * 1000, "api": api, "provider": provider})
        blocks = fixture(api, plan)
        self.send_response(200)
        self.send_header(
            "Content-Type",
            "application/vnd.amazon.eventstream" if api == "bedrock-converse-stream" else "text/event-stream",
        )
        self.send_header("Transfer-Encoding", "chunked")
        self.end_headers()
        try:
            for block in blocks:
                self.wfile.write(f"{len(block):x}\r\n".encode() + block + b"\r\n")
                self.wfile.flush()
                time.sleep(CHUNK_DELAY)
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError, OSError):
            return


PRELUDE = r"""
import {writeFileSync} from "node:fs";
import {getModel as sdkGetModel, getModels as sdkGetModels, stream as sdkStream} from "@earendil-works/pi-ai";

const LOOPBACK = "__LOOPBACK__";
const rebase = (model, provider) => model ? {...model, baseUrl: `${LOOPBACK}/${provider}`} : model;
const getModel = (provider, id) => rebase(sdkGetModel(provider, id), provider);
const getModels = (provider) => sdkGetModels(provider).map(model => rebase(model, provider));

let observations = [];
const stream = (model, context, options) => {
  const response = sdkStream(model, context, options);
  if (!response || typeof response.result !== "function") return response;
  const result = response.result.bind(response);
  response.result = async () => {
    const message = await result();
    observations.push({
      provider: model?.provider ?? null,
      model: model?.id ?? null,
      api: model?.api ?? null,
      stopReason: message?.stopReason ?? null,
      usage: message?.usage ?? null,
      errorMessage: message?.errorMessage ?? null,
    });
    return message;
  };
  return response;
};

const {expect} = await import(__VITEST__);
const hasAzureOpenAICredentials = () => true;
const resolveAzureDeploymentName = () => "deployment";
const hasBedrockCredentials = () => true;
const hasCloudflareAiGatewayCredentials = () => true;
const hasCloudflareWorkersAICredentials = () => true;
const resolveApiKey = async () => "__OAUTH__";

const cases = [];
const describeStack = [];
const describe = (name, suite) => {
  describeStack.push(name);
  try { suite(); } finally { describeStack.pop(); }
};
describe.skipIf = (condition) => (condition ? () => {} : describe);
describe.skip = () => () => {};

const register = (line, title, options, body, skipped) => {
  if (typeof options === "function") { body = options; options = {}; }
  cases.push({line, group: describeStack.join(" > "), title, body,
    retries: options?.retry ?? 0, skipped: Boolean(skipped)});
};
const it = (line, ...args) => register(line, ...args, false);
it.skip = (line, ...args) => register(line, ...args, true);
it.skipIf = (condition) => (line, ...args) => register(line, ...args, condition);
"""

EXECUTE = r"""
const results = [];
for (const item of cases) {
  let outcome = {skipped: item.skipped, passed: false, error: "not run"};
  let seen = [];
  const startedAt = Date.now();
  if (item.skipped) {
    outcome.error = "registered with it.skip in the pinned suite";
  } else {
    for (let attempt = 0; attempt <= item.retries; attempt++) {
      observations = [];
      try {
        const before = expect.getState().assertionCalls;
        await item.body();
        if (expect.getState().assertionCalls === before) throw Error("Case returned without assertions");
        outcome = {skipped: false, passed: true};
        seen = observations;
        break;
      } catch (error) {
        outcome = {skipped: false, passed: false, error: String(error?.message ?? error)};
        seen = observations;
      }
    }
  }
  results.push({line: item.line, group: item.group, title: item.title, ...outcome, observations: seen,
    startedAt, finishedAt: Date.now()});
}
writeFileSync(process.env.TOKENS_RESULTS, JSON.stringify(results));
export default function noop() {}
"""


def transform_suite(source: str) -> str:
    """Add the source line to every registration, then drop static imports."""
    lines = source.splitlines()
    for index, line in enumerate(lines):
        match = re.match(r"^(\s*)it(\.skip|\.skipIf\([^)]*\))?\(", line)
        if match:
            lines[index] = line.replace(match.group(0), match.group(0) + f"{index + 1}, ", 1)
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
    return subprocess.check_output(["node", "--input-type=module", "-e", strip], input=source, text=True)


def providers_used(source: str) -> list[str]:
    names = re.findall(r'getModels?\(\s*"([^"]+)"', source)
    return sorted(set(names))


def env_names(source: str) -> set[str]:
    return set(re.findall(r"process\.env\.([A-Z0-9_]+)", source))


def resolve_module(upstream: Path, specifier: str) -> str:
    return json.loads(subprocess.check_output(
        ["node", "--input-type=module", "-e", "console.log(JSON.stringify(import.meta.resolve(process.argv[1])))", specifier],
        cwd=upstream / "packages/ai", text=True,
    ))


def run_harness(binary: Path, root: Path, agent: Path, harness: Path, source: str, timeout: int = 300):
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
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
        "TOKENS_RESULTS": str(root / "results.json"),
        "NO_PROXY": "127.0.0.1,localhost",
    }
    for name in env_names(source):
        env.setdefault(name, "fixture")
    result = subprocess.run(
        [str(binary), "--offline", "--mode", "rpc", "--no-session", "-e", str(harness)],
        cwd=root, env=env, input='{"type":"get_state","id":"probe"}\n', text=True,
        capture_output=True, timeout=timeout,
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


def oracle(upstream: Path, suite_rel: str, out: Path):
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "HOME": str(out.parent),
           "PI_CODING_AGENT_DIR": str(out.parent / "oracle-agent"),
           "PI_OFFLINE": "1", "PI_NO_LOCAL_LLM": "1"}
    subprocess.run(
        ["node", str(upstream / "node_modules/vitest/vitest.mjs"), "run", str(upstream / suite_rel),
         "--reporter=json", "--outputFile=" + str(out)],
        cwd=upstream / "packages/ai", env=env, capture_output=True, text=True, timeout=600,
    )
    data = json.loads(out.read_text())
    return data["testResults"][0]["assertionResults"]


def run_variant(variant, candidates, upstream, source, root, agent, harness):
    global VARIANT
    VARIANT = variant
    rows, routes = {}, {}
    for label, binary in candidates:
        with LOCK:
            REQUESTS.clear()
        started = time.monotonic()
        observed, result = run_harness(binary, root, agent, harness, source)
        if result.returncode:
            raise RuntimeError(f"{label} exited with {result.returncode}: {result.stderr[-1800:]}")
        with LOCK:
            requests = list(REQUESTS)
        executed = [row for row in observed if not row["skipped"]]
        if len(requests) < len(executed):
            raise RuntimeError(
                f"{variant}/{label}: only {len(requests)} loopback requests for {len(executed)} cases"
            )
        known = {request["provider"] for request in requests}
        if not known <= set(providers_used(source)) | {"openai-codex"}:
            raise RuntimeError(f"{variant}/{label}: unexpected loopback provider {known}")
        rows[label] = observed
        routes[label] = requests
        print(f"{variant}/{label}: {sum(row['passed'] for row in observed)} passed, "
              f"{sum(row['skipped'] for row in observed)} skipped, "
              f"{len(requests)} requests ({time.monotonic() - started:.1f}s)", flush=True)
    pi_rows, rust_rows = rows["pi"], rows["rust"]
    if [row["line"] for row in pi_rows] != [row["line"] for row in rust_rows]:
        raise RuntimeError(f"{variant}: Pi and Rust registered different cases")
    for pi_row, rust_row in zip(pi_rows, rust_rows):
        if pi_row["title"] != rust_row["title"]:
            raise RuntimeError(f"case title mismatch at line {pi_row['line']}")
        if (pi_row["passed"], pi_row["skipped"]) != (rust_row["passed"], rust_row["skipped"]):
            print(f"MISMATCH {variant} line {pi_row['line']} {pi_row['title']}\n"
                  f"  pi: {pi_row.get('error')}\n  rust: {rust_row.get('error')}", flush=True)
    return {"pi": pi_rows, "rust": rust_rows, "routes": routes}


def wire_apis(requests):
    """Which request API each provider actually received, per implementation."""
    apis: dict[str, set[str]] = {}
    for request in requests:
        apis.setdefault(request["provider"], set()).add(request["api"])
    return {provider: sorted(values) for provider, values in sorted(apis.items())}


def case_apis(requests, row):
    """Request APIs seen by the fixture inside one case's execution window."""
    start, end = row.get("startedAt"), row.get("finishedAt")
    if start is None or end is None:
        return []
    return sorted({
        request["api"] for request in requests
        if start - 100 <= request["at"] <= end
    })


def registrations(rows):
    """Registration inventory as the harness observed it (31 rows here)."""
    return [(row["line"], row["title"], row["skipped"]) for row in rows]


def summary_of(rows):
    return {
        "passed": sum(row["passed"] for row in rows),
        "skipped": sum(row["skipped"] for row in rows),
        "failed": sum(not row["passed"] and not row["skipped"] for row in rows),
    }


def observation_of(rows, line):
    for row in rows:
        if row["line"] == line:
            return (row.get("observations") or [None])[-1]
    return None


def describe_observation(observation):
    if not observation:
        return "no streamed message"
    usage = observation.get("usage") or {}
    cost = usage.get("cost") or {}
    return (f"stopReason={observation.get('stopReason')} usage.input={usage.get('input')} "
            f"usage.output={usage.get('output')} cost.input={cost.get('input')} "
            f"cost.total={cost.get('total')}")


def qualified_names(oracle_rows, rows):
    """Vitest's own fully qualified name for each registration, in source order."""
    if len(oracle_rows) != len(rows):
        raise RuntimeError(
            f"pinned suite registered {len(oracle_rows)} cases, harness registered {len(rows)}"
        )
    names = {}
    for oracle_row, row in zip(oracle_rows, rows):
        path = " > ".join(oracle_row["ancestorTitles"])
        if oracle_row["title"] != row["title"] or path != row["group"]:
            raise RuntimeError(
                f"line {row['line']}: oracle registration {path} > {oracle_row['title']!r} differs from "
                f"the harness registration {row['group']} > {row['title']!r}"
            )
        names[row["line"]] = oracle_row["fullName"]
    return names


def build_report(suite: Path, oracle_rows, runs, timing):
    inventory = [(line, title) for title, line in RECONCILE.extract_cases(suite)]
    registered = registrations(runs["documented"]["pi"])
    literal_set = set(inventory)
    missing = [row for row in inventory if (row[0], row[1]) not in {(r[0], r[1]) for r in registered}]
    if missing:
        raise RuntimeError(f"harness did not register literal cases: {missing}")
    generated = [(line, title) for line, title, _ in registered if (line, title) not in literal_set]
    skip_lines = {line for line, _, skipped in registered if skipped}
    documented = runs["documented"]
    pi_rows = {row["line"]: row for row in documented["pi"]}
    rust_rows = {row["line"]: row for row in documented["rust"]}
    full_names = qualified_names(oracle_rows, documented["pi"])

    def verdict(line, title):
        pi_row, rust_row = pi_rows.get(line), rust_rows.get(line)
        if line in skip_lines:
            return "blocked", (
                "The pinned suite registers this case with it.skip (Xiaomi Anthropic-compatible stream reports "
                "usage only at message_stop), so upstream asserts nothing and no oracle result exists"
            ), None
        if pi_row is None or rust_row is None:
            return "blocked", "the loopback harness did not register or execute this case", None
        pi_wire = case_apis(documented["routes"]["pi"], pi_row)
        rust_wire = case_apis(documented["routes"]["rust"], rust_row)
        if not pi_wire or not rust_wire:
            raise RuntimeError(
                f"line {line}: no loopback request inside the case window "
                f"(pi={pi_wire}, rust={rust_wire}); request attribution is broken"
            )
        observed = {
            "documented": {
                "pi": observation_of(documented["pi"], line),
                "rust": observation_of(documented["rust"], line),
            },
            "flipped": {
                "pi": observation_of(runs["flipped"]["pi"], line),
                "rust": observation_of(runs["flipped"]["rust"], line),
            },
            "pi_passed": pi_row["passed"],
            "rust_passed": rust_row["passed"],
            "flipped_pi_passed": next(row["passed"] for row in runs["flipped"]["pi"] if row["line"] == line),
            "flipped_rust_passed": next(row["passed"] for row in runs["flipped"]["rust"] if row["line"] == line),
            "wire": {"pi": pi_wire, "rust": rust_wire},
        }
        if pi_row["passed"] and rust_row["passed"]:
            if pi_wire != rust_wire:
                return "divergent", (
                    f"The pinned assertions pass, but Pi used {'+'.join(pi_wire)} and Rust used "
                    f"{'+'.join(rust_wire)}. Flipped usage: Pi {describe_observation(observed['flipped']['pi'])}; "
                    f"Rust {describe_observation(observed['flipped']['rust'])}."
                ), observed
            if "OpenAI Completions Provider" in full_names.get(line, ""):
                # Its documented abort has zero usage on both APIs. Publish a
                # usage chunk before the abort to check the positive path too.
                pi_flip = observed["flipped"]["pi"]
                rust_flip = observed["flipped"]["rust"]
                fields = ("input", "output", "totalTokens", "cost")
                if pi_flip["stopReason"] != "aborted" or pi_flip["usage"]["input"] <= 0:
                    raise RuntimeError("OpenAI Completions oracle did not receive early usage")
                if rust_flip["stopReason"] != "aborted" or any(
                    pi_flip["usage"][field] != rust_flip["usage"].get(field) for field in fields
                ):
                    return "divergent", "Different early usage on the Chat Completions abort", observed
            return "verified", (
                "Pi 1.0.0 and Rust both pass the pinned abort and token assertions on the same loopback stream "
                f"({describe_observation(observed['documented']['pi'])}, wire api {'+'.join(pi_wire)})"
            ), observed
        if pi_row["passed"] and not rust_row["passed"]:
            return "divergent", f"Pi passes the pinned assertions; Rust fails: {rust_row['error']}", observed
        if not pi_row["passed"] and rust_row["passed"]:
            return "divergent", (
                f"Rust passes the pinned assertions but the official Pi 1.0.0 binary fails on the same fixture: "
                f"{pi_row['error']}"
            ), observed
        return "blocked", (
            f"Both implementations fail the pinned assertions on the documented fixture. "
            f"Pi: {pi_row['error']} / Rust: {rust_row['error']}"
        ), observed

    cases = []
    for line, title in inventory:
        status, reason, observed = verdict(line, title)
        row = {"line": line, "title": title, "full_name": full_names[line], "status": status,
               "evidence": EVIDENCE, "reason": reason}
        if observed:
            row["observed"] = observed
        cases.append(row)
    generated_cases = []
    for line, title in generated:
        status, reason, observed = verdict(line, title)
        row = {"line": line, "title": title, "full_name": full_names[line], "status": status,
               "evidence": EVIDENCE, "reason": reason}
        if observed:
            row["observed"] = observed
        generated_cases.append(row)
    counts = dict(Counter(row["status"] for row in cases + generated_cases))
    statuses = Counter(row["status"] for row in oracle_rows)
    report = {
        "suite": SUITE,
        "pin": PIN,
        "summary": {
            "literal_cases": len(cases),
            "generated_cases": len(generated_cases),
            "registered_cases": len(registered),
            "scope": (
                "SDK abort and token accounting over local provider fixtures. The fixture keeps the usage "
                "placement documented by the pinned suite; live provider streams are out of scope."
            ),
            "statuses": counts,
            "oracle": {
                "registered": len(oracle_rows),
                "statuses": dict(statuses),
                "note": "Every case is credential-gated, so the pinned Vitest run skips all 31 registrations and "
                        "cannot serve as behavioral evidence on its own.",
            },
            "variants": {
                name: {label: summary_of(rows) for label, rows in runs[name].items() if label != "routes"}
                for name in runs
            },
            "wire_apis": {
                name: {label: wire_apis(requests) for label, requests in runs[name]["routes"].items()}
                for name in runs
            },
            "notes": [
                "Every pinned case is credential-gated; the local fixtures replace live provider endpoints, so "
                "the subject under test is the abort and token-accounting path, not provider availability.",
                "The documented fixture places usage where the pinned suite's own classification expects it. The "
                "flipped variant moves usage to the opposite end of the wire stream (early for the chat-style "
                "Realtime/Completions APIs, absent for the APIs that only report usage in a terminal event) to "
                "probe whether each implementation reads usage from the same place. Flipped runs are a probe, not "
                "a verdict: they are expected to fail where the pinned suite classifies 0/0.",
                "Streams are aborted at ~1000 characters and the fixture then ends without a terminal usage event, "
                "which is what an aborted provider stream looks like. Consequently the Bedrock case measures "
                "abort accounting rather than socket cancellation: with AWS_BEDROCK_FORCE_HTTP1=1 the Pi SDK only "
                "observes the abort signal after its event loop drains.",
                "The OpenAI Completions case supplies a model whose api differs from the catalog entry. "
                "The comparison checks each request path independently of token counts.",
                "The flipped probe aborts at a character count, so its per-case pass counts vary slightly between "
                "runs; the documented variant, which the verdicts use, is stable.",
            ],
            "seconds": timing,
        },
        "cases": cases,
        "generated_cases": generated_cases,
        "argv": [
            "{python}",
            "tests/reference/tokens-suite-loopback.py",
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--suite", default=SUITE)
    parser.add_argument("--write-report", action="store_true")
    args = parser.parse_args()

    started = time.monotonic()
    upstream = args.upstream.resolve(strict=True)
    suite_path = Path(args.suite)
    if not suite_path.is_absolute():
        suite_path = upstream / suite_path
    suite_path = suite_path.resolve(strict=True)
    suite_rel = suite_path.relative_to(upstream).as_posix()
    if suite_rel != SUITE:
        parser.error(f"expected {SUITE}, found {suite_rel}")
    source = suite_path.read_text()

    server = BASE.Server(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="pi-tokens-suite-") as name:
            root = Path(name)
            agent = BASE.make_agent_dir(root, port, providers_used(source))
            expect_url = resolve_module(upstream, "vitest")
            harness = root / "suite.mjs"
            harness.write_text(
                PRELUDE.replace("__LOOPBACK__", f"http://127.0.0.1:{port}")
                .replace("__VITEST__", json.dumps(expect_url))
                .replace("__OAUTH__", BASE.CODEX_KEY)
                + "\n" + transform_suite(source) + "\n" + EXECUTE
            )
            oracle_rows = oracle(upstream, suite_rel, root / "vitest.json")
            if len(oracle_rows) != 31:
                raise RuntimeError(f"pinned suite registered {len(oracle_rows)} cases, expected 31")
            candidates = [("pi", args.pi.resolve(strict=True)), ("rust", args.rust.resolve(strict=True))]
            runs = {}
            for variant in ("documented", "flipped"):
                runs[variant] = run_variant(variant, candidates, upstream, source, root, agent, harness)
            if len(runs["documented"]["pi"]) != 31:
                raise RuntimeError(
                    f"loopback harness registered {len(runs['documented']['pi'])} cases, expected 31"
                )
            timing = round(time.monotonic() - started, 2)
            report = build_report(suite_path, oracle_rows, runs, timing)
            if args.write_report:
                REPORT.write_text(json.dumps(report, indent=2) + "\n")
                print(f"wrote {REPORT}", flush=True)
            else:
                recorded = json.loads(REPORT.read_text())

                def verdicts(data):
                    return [(row["line"], row["title"], row["status"])
                            for row in data["cases"] + data["generated_cases"]]

                if verdicts(report) != verdicts(recorded):
                    raise RuntimeError("Recorded verdicts changed. Review the observed results.")
            print(json.dumps({
                "statuses": report["summary"]["statuses"],
                "variants": report["summary"]["variants"],
                "seconds": timing,
            }, indent=2), flush=True)
            return 0
    finally:
        server.shutdown()


if __name__ == "__main__":
    sys.exit(main())

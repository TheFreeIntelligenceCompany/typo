#!/usr/bin/env python3
"""Replay the pinned tool-call-without-result suite on Pi and Rust.

The pinned `packages/ai/test/tool-call-without-result.test.ts` suite is entirely
credential gated: every literal case is wrapped in `describe.skipIf` or
`it.skipIf`, so the unmodified Vitest run reports 30 skipped registrations and exercises no
assertion.  This adapter keeps each original test body (including both
`complete` calls and every assertion) and replaces only the transport:

* all provider models are re-pointed at one deterministic loopback server;
* the first request receives a `calculate` tool call, the follow-up turn
  receives plain text;
* synthetic, provider-specific credentials are supplied through the same
  environment and OAuth helpers the suite already reads.

The transformed suite runs once under the official Pi 1.0.0 binary and once
under the Rust `pi-port` extension host.  A case is `verified` only when the
original assertions pass in both implementations and the provider requests
show the same orphaned-tool-call repair on the wire.  No live provider is
contacted.  The unmodified credential-gated Vitest run is recorded separately
as 30 skips; a skip is never counted as a pass.

Usage:
  python3 tests/reference/tool-call-without-result-suite.py \
    --upstream /path/to/built/pinned/pi \
    --pi /tmp/pi-v100-darwin-reference/pi/pi \
    --rust /path/to/target/debug/pi-port

Pass --write-report to regenerate tests/reference/upstream-suites/S2bace0b2c8.json.
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlsplit

from reconcile_upstream_cases import extract_cases

HERE = Path(__file__).resolve().parent
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/tool-call-without-result.test.ts"
REPORT = HERE / "upstream-suites/S2bace0b2c8.json"


def _load(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, HERE / filename)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


# Reuse the shared stream-suite loopback bodies and the direct-provider frame
# helpers rather than translating the suite into a second set of fixtures.
stream = _load("stream_suite_loopback", "stream-suite-loopback.py")

CALCULATE_QUESTION = "Please calculate 25 * 18 using the calculate tool."
FOLLOW_UP = "Never mind, just tell me what is 2+2?"
SYNTHETIC_RESULT = "No result provided"


def scenario_for(body: dict):
    """Answer the two turns of the pinned scenario on every wire protocol."""
    text = json.dumps(body)
    if FOLLOW_UP in text:
        # The orphaned tool call has already been answered (or filtered) by
        # the implementation under test; return ordinary text.
        return {"thinking": "2+2 is simple.", "text": "2 + 2 = 4."}
    if CALCULATE_QUESTION in text:
        return {"thinking": "Use the calculate tool.", "tools": [("calculate", {"expression": "25 * 18"})]}
    raise ValueError("Unexpected request outside the two pinned conversation turns")


def install_scenario():
    stream.scenario_for = scenario_for


def _json_body(raw: bytes):
    try:
        return json.loads(raw or b"{}")
    except Exception:
        return None


class Handler(BaseHTTPRequestHandler):
    """Deterministic loopback that tags every request with the current case."""

    protocol_version = "HTTP/1.1"
    requests: list[dict] = []
    lock = threading.Lock()
    case_file: Path

    def log_message(self, *args):
        pass

    def api(self):
        parts = urlsplit(self.path)
        path = parts.path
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
            if prefix.startswith("azure") or self.headers.get("api-key") or "api-version" in parts.query:
                return "azure-openai-responses"
            return "openai-responses"
        if ":streamGenerateContent" in path or ":generateContent" in path:
            return "google-vertex" if prefix.startswith("google-vertex") else "google-generative-ai"
        return None

    def record(self, api: str, method: str, body: dict | None, connection: str | None = None):
        try:
            case = self.case_file.read_text().strip()
        except OSError:
            case = "?"
        with Handler.lock:
            Handler.requests.append({
                "case": case,
                "api": api,
                "method": method,
                "path": urlsplit(self.path).path,
                "query": urlsplit(self.path).query,
                "body": body,
                "connection": connection,
            })

    def read_body(self) -> bytes:
        if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
            chunks = []
            while True:
                line = self.rfile.readline().strip()
                if not line:
                    raise ValueError("Unexpected EOF reading a chunk header")
                size = int(line.split(b";", 1)[0], 16)
                if size == 0:
                    self.rfile.readline()
                    break
                chunks.append(self.rfile.read(size))
                self.rfile.read(2)
            return b"".join(chunks)
        return self.rfile.read(int(self.headers.get("Content-Length", "0")))

    def send(self, api: str, payload: bytes):
        self.send_response(200)
        self.send_header(
            "Content-Type",
            "application/vnd.amazon.eventstream"
            if api == "bedrock-converse-stream"
            else "text/event-stream",
        )
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)
        self.wfile.flush()

    def do_POST(self):
        api = self.api()
        if api is None:
            self.send_error(404)
            return
        raw = self.read_body()
        if self.headers.get("Content-Encoding", "").lower() == "zstd":
            try:
                from compression.zstd import decompress
            except ImportError:
                raw = subprocess.run(["zstd", "-dc"], input=raw, capture_output=True, check=True).stdout
            else:
                raw = decompress(raw)
        body = _json_body(raw)
        self.record(api, "POST", body)
        self.send(api, stream.encode(api, body or {}))

    def do_GET(self):
        api = self.api()
        if api is None:
            self.send_error(404)
            return
        if self.headers.get("Upgrade", "").lower() != "websocket":
            self.record(api, "GET", None)
            self.send_error(404)
            return
        key = self.headers.get("Sec-WebSocket-Key")
        if not key:
            self.send_error(400)
            return
        accept = base64.b64encode(hashlib.sha1((key + stream.WS_GUID).encode()).digest()).decode()
        self.send_response(101, "Switching Protocols")
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", accept)
        self.end_headers()
        self.close_connection = True
        self.connection.settimeout(60)
        try:
            while True:
                frame = stream._ws_read(self.rfile)
                if frame is None:
                    return
                _fin, opcode, payload = frame
                if opcode == 8:
                    try:
                        self.wfile.write(stream._ws_frame(payload, 8))
                        self.wfile.flush()
                    except OSError:
                        pass
                    return
                if opcode == 9:
                    self.wfile.write(stream._ws_frame(payload, 10))
                    self.wfile.flush()
                    continue
                if opcode == 10:
                    continue
                if opcode not in (1, 2, 0):
                    continue
                body = _json_body(payload)
                self.record(api, "WS", body, connection="websocket")
                for event in stream._response_events_for_ws(body or {}):
                    self.wfile.write(stream._ws_frame(json.dumps(event)))
                    self.wfile.flush()
                    time.sleep(0.002)
        except (BrokenPipeError, ConnectionResetError, OSError, ValueError):
            return


def make_server(case_file: Path):
    Handler.case_file = case_file
    Handler.requests = []
    server = stream.Server(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, server.server_address[1]


EXECUTE = r"""
const results = [];
for (const item of cases) {
  writeFileSync(process.env.CASE_MARKER, String(item.line));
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
  results.push({line: item.line, group: item.group, title: item.title, ...outcome});
}
writeFileSync(process.env.STREAM_RESULTS, JSON.stringify(results));
export default function register() {}
"""


def run_harness(binary: Path, root: Path, agent: Path, harness: Path, source: str, case_file: Path, timeout: int):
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
        "CASE_MARKER": str(case_file),
        "NO_PROXY": "127.0.0.1,localhost",
        "no_proxy": "127.0.0.1,localhost",
    }
    for name in stream.env_names(source):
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
            f"STDOUT:\n{result.stdout[-5000:]}\nSTDERR:\n{result.stderr[-5000:]}"
        )
    rows = json.loads(output.read_text())
    output.unlink()
    if result.returncode:
        raise RuntimeError(
            f"{binary.name} exited with {result.returncode}:\n"
            f"STDOUT:\n{result.stdout[-3000:]}\nSTDERR:\n{result.stderr[-3000:]}"
        )
    return rows


def messages_on_wire(requests: list[dict], case: str):
    """Extract each provider request's message history for one case."""
    observed = []
    for request in requests:
        if request["case"] != case or request["method"] not in ("POST", "WS"):
            continue
        body = request["body"]
        if not isinstance(body, dict):
            continue
        fields = {key: body[key] for key in ("contents", "input", "messages", "inputs") if key in body}
        if not fields:
            raise RuntimeError(f"Missing wire history for case {case}: {sorted(body)}")
        observed.append({"api": request["api"], "fields": fields})
    return observed


def wire_text(history) -> str:
    return json.dumps(history, sort_keys=True)


def first_request_has_tool_result(history) -> bool:
    return _dp_has_tool_result(history[0]["fields"]) if history else True


def _dp_has_tool_result(value) -> bool:
    if isinstance(value, list):
        return any(_dp_has_tool_result(item) for item in value)
    if isinstance(value, dict):
        if value.get("role") == "tool" or value.get("type") == "tool_result":
            return True
        if value.get("type") == "function_call_output":
            return True
        if "functionResponse" in value or "toolResult" in value:
            return True
        return any(_dp_has_tool_result(item) for item in value.values())
    return False


def synthetic_count(history) -> int:
    return wire_text(history).count(SYNTHETIC_RESULT)


def skipped_registrations(upstream, root):
    report = root / "vitest.json"
    process, rows = stream.run_vitest_oracle(upstream, Path(SUITE), report)
    process.check_returncode()
    result = json.loads(report.read_text())
    [suite] = result["testResults"]
    if (Path(suite["name"]).resolve() != upstream / SUITE or not rows
            or result["numTotalTests"] != len(rows) or result["numPendingTests"] != len(rows)
            or any(row["status"] != "skipped" for row in rows)):
        raise RuntimeError("Unexpected credential-free Vitest inventory or outcome")
    return Counter(row["fullName"] for row in rows)


def full_name(row):
    return " ".join([*row["group"].split(" > "), row["title"]])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--dump-wire", action="store_true", help="print both hosts' wire histories per case")
    parser.add_argument("--timeout", type=int, default=300)
    args = parser.parse_args()

    started = time.monotonic()
    install_scenario()
    upstream = args.upstream.resolve(strict=True)
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PIN:
        raise RuntimeError("Unexpected upstream revision " + revision)
    suite_path = upstream / SUITE
    subprocess.run(["git", "-C", upstream, "diff", "--exit-code", "HEAD", "--", SUITE], check=True)
    source = suite_path.read_text()
    inventory = [(line, title) for title, line in extract_cases(suite_path)]
    providers = stream.provider_names(source)

    with tempfile.TemporaryDirectory(prefix="pi-tool-call-without-result-") as name:
        root = Path(name)
        registrations = skipped_registrations(upstream, root)
        case_file = root / "case"
        case_file.write_text("?")
        server, port = make_server(case_file)
        try:
            agent = stream.make_agent_dir(root, port, providers)
            harness = root / "suite.mjs"
            module_source = (
                stream.PRELUDE.replace("__LOOPBACK__", f"http://127.0.0.1:{port}")
                .replace("__CODEX_KEY__", stream.CODEX_KEY)
                + "\n"
                + stream.transform_suite(source, upstream)
                + "\n"
                + EXECUTE
            )
            modules = ["typebox", "vitest", "@google/genai"]
            resolved = json.loads(subprocess.check_output(
                ["node", "--input-type=module", "-e",
                 "console.log(JSON.stringify(process.argv.slice(1).map(s => import.meta.resolve(s))))",
                 *modules], cwd=upstream / "packages/ai", text=True))
            for marker, url in zip(("__TYPEBOX__", "__VITEST__", "__GENAI__"), resolved):
                module_source = module_source.replace(marker, json.dumps(url))
            helper = upstream / "packages/ai/dist/utils/typebox-helpers.js"
            harness.write_text(module_source.replace("__STRING_ENUM__", json.dumps(helper.resolve(strict=True).as_uri())))

            observations = {}
            for label, binary in (("pi", args.pi), ("rust", args.rust)):
                case_file.write_text("?")
                with Handler.lock:
                    Handler.requests = []
                rows = run_harness(binary.resolve(strict=True), root, agent, harness, source, case_file, args.timeout)
                if Counter(map(full_name, rows)) != registrations:
                    raise RuntimeError(f"{label} replayed different cases from unmodified Vitest")
                observations[label] = {"rows": rows, "requests": list(Handler.requests)}
                print(f"{label}: {sum(row['passed'] for row in rows)}/{len(rows)} passed", flush=True)
            case_file.write_text("?")

            pi_rows = observations["pi"]["rows"]
            rust_rows = observations["rust"]["rows"]
            if [row["line"] for row in pi_rows] != [row["line"] for row in rust_rows]:
                raise RuntimeError("Pi and Rust executed different case lists")

            literals, generated = [], []
            inventory_set = set(inventory)
            for pi_row, rust_row in zip(pi_rows, rust_rows):
                if pi_row["title"] != rust_row["title"]:
                    raise RuntimeError(f"case title mismatch at line {pi_row['line']}")
                line = pi_row["line"]
                pi_wire = messages_on_wire(observations["pi"]["requests"], str(line))
                rust_wire = messages_on_wire(observations["rust"]["requests"], str(line))
                # The loopback is reached by both hosts with the same two turns.
                pi_counts = synthetic_count(pi_wire)
                rust_counts = synthetic_count(rust_wire)
                wire_ok = (
                    len(pi_wire) == 2
                    and len(rust_wire) == 2
                    and pi_counts == 1
                    and rust_counts == 1
                    and not first_request_has_tool_result(pi_wire)
                    and not first_request_has_tool_result(rust_wire)
                )
                differences = [key for key in ("group", "title", "passed") if pi_row[key] != rust_row[key]]
                if not wire_ok:
                    differences.append("wire repair")
                if pi_wire != rust_wire:
                    differences.append("wire history")
                if args.dump_wire:
                    print(f"wire {line} {pi_row['title']}", flush=True)
                    print("  pi:  ", wire_text(pi_wire), flush=True)
                    print("  rust:", wire_text(rust_wire), flush=True)
                if differences:
                    status = "divergent"
                    detail = f"Pi and Rust differ in {', '.join(differences)}"
                elif pi_row["passed"]:
                    status = "verified"
                    detail = "Pi 1.0.0 and Rust both pass the original assertions with one synthetic tool result on the wire"
                else:
                    status = "blocked"
                    detail = (
                        "Both implementations failed the original assertion: "
                        f"Pi: {pi_row.get('error')} / Rust: {rust_row.get('error')}"
                    )
                row = {
                    "line": line,
                    "title": pi_row["title"],
                    "status": status,
                    "evidence": "tests/reference/tool-call-without-result-suite.py::main",
                }
                if status != "verified":
                    row["reason"] = detail
                if (line, pi_row["title"]) in inventory_set:
                    literals.append(row)
                else:
                    row["fullName"] = full_name(pi_row)
                    generated.append(row)
                if status != "verified":
                    print(f"{status} {line} {pi_row['title']}\n  {detail}", flush=True)
                    if not wire_ok:
                        print("  pi wire:", pi_wire, flush=True)
                        print("  rust wire:", rust_wire, flush=True)

            # Every literal registration is executed exactly once under both hosts.
            if Counter((row["line"], row["title"]) for row in literals) != Counter(inventory):
                raise RuntimeError("Replayed literal registrations do not match the source inventory")
            cases = sorted(literals, key=lambda row: row["line"])
            generated = sorted(generated, key=lambda row: row["line"])
            statuses = Counter(row["status"] for row in cases + generated)
            seconds = round(time.monotonic() - started, 2)
            report = {
                "suite": SUITE,
                "pin": PIN,
                "seconds": seconds,
                "summary": {
                    "literal_cases": len(cases),
                    "registered_cases": len(pi_rows),
                    "generated_cases": len(generated),
                    "statuses": dict(statuses),
                    "scope": (
                        "Both original `complete` turns and all assertions run against a synthetic "
                        "loopback. No live provider is contacted. The unmodified credential-free "
                        "Vitest run skips all 30 registrations (26 literals and 4 generated OAuth rows)."
                    ),
                    "credential_free_vitest": {
                        "skipped": registrations.total(),
                        "literal_skips": len(inventory),
                        "generated_skips": registrations.total() - len(inventory),
                    },
                    "live_endpoint_assertions": {
                        "status": "none",
                        "reason": (
                            "Request repair and response handling are compared through the loopback. "
                            "Live provider acceptance was not exercised."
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
                    "{python} tests/reference/tool-call-without-result-suite.py "
                    "--upstream {upstream} --pi {pi} --rust {rust}"
                ),
                "argv": [
                    "{python}",
                    "tests/reference/tool-call-without-result-suite.py",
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
                    return [(row["line"], row["title"], row["status"]) for row in data["cases"] + data["generated_cases"]]
                if verdicts(report) != verdicts(recorded):
                    raise RuntimeError("Tool-call-without-result verdicts changed; review the results")
            print(json.dumps(report["summary"], indent=2), flush=True)
            return 0 if statuses["verified"] == registrations.total() else 1
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    sys.exit(main())

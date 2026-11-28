#!/usr/bin/env python3
"""Loopback differential: Pi 1.0.0 vs the Rust port on the Azure Responses transport.

Usage:
  python3 tests/reference/azure-openai-base-url.py --upstream /pinned/pi \\
      --pi /path/to/official-pi --rust /path/to/pi-port [--report out.json]

Owns packages/ai/test/azure-openai-base-url.test.ts. The pinned suite mocks the
`openai` SDK and inspects the Azure client it constructs; this driver observes
the same transport decisions on the wire instead: a local forward proxy accepts
CONNECT and terminates TLS with a throwaway CA, so the cloud hostnames from the
suite (Cognitive Services / Foundry / Azure OpenAI) are exercised with their
real https scheme, real hostname normalization and the real `api-key` header,
without any DNS lookup or external account call. Both CLIs are pointed at the
proxy through HTTPS_PROXY and trust the fixture CA through NODE_EXTRA_CA_CERTS
(Pi) and CURL_CA_BUNDLE (curl-backed Rust port).

Case mapping notes (each one is reported per source line):
* The suite's `captureClientBaseUrl` asserts the SDK client `baseURL`. On the
  wire we assert the resulting request path and query, which is the observable
  consequence of the same normalization, plus the deployment chosen for the
  request body.
* Every wire case runs with AZURE_OPENAI_DEPLOYMENT_NAME_MAP set, so the
  deployment mapping is re-verified on every path (the body carries the mapped
  deployment and the URL never grows a `/deployments/<name>` segment, matching
  openai@7.19.0's `_deployments_endpoints`). Supplementary `probes` cover the
  fallback, trimming, last-entry-wins and empty-entry behavior of the map.
* `supportsStrictMode: false` is set through the models.json model `compat`
  block; the CLI's built-in tools stand in for the suite's custom `preferred`
  tool and the assertion is the same: no serialized tool carries `strict`.
* The explicit-User-Agent case passes headers per request in the suite; the CLI
  equivalent is the model `headers` block in models.json.
* `onProviderStreamEvent` is an SDK callback with no CLI surface, so that case
  is reported as skipped rather than claimed as verified.
* Http-vs-https: nothing is downgraded here; all cloud cases use https through
  the MITM proxy. The invalid-URL case never reaches the network.
* Header comparison covers the headers the suite asserts (`User-Agent` and its
  explicit override) plus the Azure `api-key` credential header and
  `content-type`. SDK-internal headers (`x-stainless-*`, `accept`,
  `accept-encoding`) are OpenAI-SDK plumbing, not part of the transport
  contract the suite pins, so they are neither compared nor emulated.

Synthetic credentials only (`apiKey: "fixture"`); the driver never prints the
key value, it only reports whether the two transports agree on it.
"""
import argparse
import atexit
import json
import os
import platform
import re
import shutil
import socketserver
import ssl
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from urllib.parse import urlsplit

SUITE = "packages/ai/test/azure-openai-base-url.test.ts"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
ARGV = [
    "{python}", "tests/reference/azure-openai-base-url.py",
    "--upstream", "{upstream}", "--pi", "{pi}", "--rust", "{rust}",
]
COMMAND = " ".join(ARGV)
API = "azure-openai-responses"
PROVIDER = "azure-fixture"
MODEL = "fixture-model"
DEPLOYMENT = "fixture-deployment"
MARKER = "azure-response-marker"
HOSTS = [
    "marc-quicktests-resource.cognitiveservices.azure.com",
    "marc-quicktests-resource.ai.azure.com",
    "my-resource.openai.azure.com",
    "my-resource.cognitiveservices.azure.com",
    "my-resource.services.ai.azure.com",
    "my-proxy.example.com",
]


class Mismatch(Exception):
    pass


class Skipped(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Mismatch(message)


def equal(pi_value, rust_value, label):
    require(pi_value == rust_value, f"{label}: pi={pi_value!r} rust={rust_value!r}")


def read_head(rfile):
    lines = []
    while True:
        line = rfile.readline()
        if not line or line in (b"\r\n", b"\n"):
            return lines
        lines.append(line)


def sse(events):
    return "".join(f"data: {json.dumps(event)}\n\n" for event in events).encode()


def response_body():
    item = {
        "type": "message", "id": "msg_azure", "role": "assistant",
        "status": "completed",
        "content": [{"type": "output_text", "text": MARKER, "annotations": []}],
    }
    return sse([
        {"type": "response.created", "sequence_number": 0,
         "response": {"id": "resp_azure", "status": "in_progress"}},
        {"type": "response.output_item.added", "output_index": 0,
         "item": {"type": "message", "id": "msg_azure", "role": "assistant", "content": []}},
        {"type": "response.output_text.delta", "output_index": 0, "content_index": 0,
         "item_id": "msg_azure", "delta": MARKER},
        {"type": "response.output_item.done", "output_index": 0, "item": item},
        {"type": "response.completed", "sequence_number": 1,
         "response": {"id": "resp_azure", "status": "completed", "output": [item],
                      "usage": {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}}},
    ])


class Proxy(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, cert, key):
        super().__init__(("127.0.0.1", 0), Handler)
        self.lock = threading.Lock()
        self.cert = cert
        self.key = key
        self.reset()

    def reset(self):
        with self.lock:
            self.connects = []
            self.requests = []
            self.errors = []


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(30)
        try:
            self.serve(self.request.makefile("rb"), self.request)
        except Exception as exc:  # noqa: BLE001 - recorded as fixture evidence
            with self.server.lock:
                self.server.errors.append(f"{type(exc).__name__}: {exc}")

    def serve(self, rfile, sock):
        lines = read_head(rfile)
        if not lines:
            return
        method, target, _version = lines[0].decode().split(" ", 2)
        if method != "CONNECT":
            self.respond(lines, rfile, target, sock)
            return
        with self.server.lock:
            self.server.connects.append(target)
        sock.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(self.server.cert, self.server.key)
        tls = context.wrap_socket(sock, server_side=True)
        self.serve(tls.makefile("rb"), tls)

    def respond(self, lines, rfile, target, sock):
        headers = {}
        for line in lines[1:]:
            name, _, value = line.decode().partition(":")
            headers[name.strip().lower()] = value.strip()
        length = int(headers.get("content-length", 0))
        raw = rfile.read(length) if length else b""
        try:
            body = json.loads(raw) if raw else None
        except ValueError:
            body = None
        parsed = urlsplit(target)
        with self.server.lock:
            self.server.requests.append({
                "method": lines[0].decode().split(" ", 1)[0],
                "target": target,
                "path": parsed.path,
                "query": parsed.query,
                "headers": headers,
                "body": body,
            })
        payload = response_body()
        sock.sendall(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: "
            + str(len(payload)).encode() + b"\r\nConnection: close\r\n\r\n" + payload
        )


class Fixtures:
    """Throwaway CA + leaf certificate for the proxy, plus per-run agent dirs."""

    def __init__(self):
        self.dir = tempfile.mkdtemp(prefix="azure-suite-")
        atexit.register(shutil.rmtree, self.dir, True)
        self.ca = os.path.join(self.dir, "ca.pem")
        self.cert = os.path.join(self.dir, "leaf.pem")
        self.key = os.path.join(self.dir, "leaf.key")
        self.generate()

    def openssl(self, *args):
        subprocess.run(["openssl", *args], check=True, capture_output=True)

    def generate(self):
        ca = os.path.join(self.dir, "ca.cnf")
        Path(ca).write_text(
            "[req]\ndistinguished_name=dn\nx509_extensions=ca_ext\nprompt=no\n"
            "[dn]\nCN=pi azure suite fixture CA\n"
            "[ca_ext]\nbasicConstraints=critical,CA:TRUE\n"
            "keyUsage=critical,keyCertSign,cRLSign\n"
        )
        san = ",".join(f"DNS:{host}" for host in HOSTS)
        san += ",DNS:*.openai.azure.com,DNS:*.cognitiveservices.azure.com"
        san += ",DNS:*.ai.azure.com,DNS:*.services.ai.azure.com,DNS:localhost,IP:127.0.0.1"
        leaf = os.path.join(self.dir, "leaf.cnf")
        Path(leaf).write_text(
            "[req]\ndistinguished_name=dn\nx509_extensions=leaf_ext\nprompt=no\n"
            "[dn]\nCN=pi azure suite fixture\n"
            f"[leaf_ext]\nsubjectAltName={san}\nbasicConstraints=CA:FALSE\n"
            "keyUsage=digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n"
        )
        ca_key = os.path.join(self.dir, "ca.key")
        leaf_key = self.key
        csr = os.path.join(self.dir, "leaf.csr")
        self.openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes",
                     "-keyout", ca_key, "-out", self.ca, "-days", "2", "-config", ca)
        self.openssl("req", "-newkey", "rsa:2048", "-nodes", "-keyout", leaf_key,
                     "-out", csr, "-config", leaf)
        self.openssl("x509", "-req", "-in", csr, "-CA", self.ca, "-CAkey", ca_key,
                     "-CAcreateserial", "-out", self.cert, "-days", "2",
                     "-extfile", leaf, "-extensions", "leaf_ext")


class Observation:
    def __init__(self, rc, stderr, requests, connects, errors, assistant):
        self.rc = rc
        self.stderr = stderr
        self.requests = requests
        self.connects = connects
        self.errors = errors
        self.assistant = assistant

    @property
    def request(self):
        require(len(self.requests) == 1, f"expected one request, saw {len(self.requests)}")
        return self.requests[0]


def assistant_message(stdout):
    message = None
    for line in stdout.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "message_end" and event["message"].get("role") == "assistant":
            message = event["message"]
    return message or {}


def node_arch():
    machine = platform.machine().lower()
    return {"x86_64": "x64", "amd64": "x64", "aarch64": "arm64",
            "arm64": "arm64", "i386": "ia32", "i686": "ia32"}.get(machine, machine)


def node_platform():
    return {"darwin": "darwin", "linux": "linux", "win32": "win32"}.get(
        sys.platform, sys.platform)


def expected_user_agent():
    return f"pi ({node_platform()} {platform.release()}; {node_arch()})"


class Driver:
    def __init__(self, upstream, pi, rust):
        self.suite = Path(upstream).resolve() / SUITE
        self.pi = os.path.abspath(pi)
        self.rust = os.path.abspath(rust)
        self.fixtures = Fixtures()
        self.proxy = Proxy(self.fixtures.cert, self.fixtures.key)
        threading.Thread(target=self.proxy.serve_forever, daemon=True).start()
        self.root = tempfile.mkdtemp(prefix="azure-runs-")
        atexit.register(shutil.rmtree, self.root, True)
        self.count = 0
        self.ua = expected_user_agent()

    def close(self):
        self.proxy.shutdown()
        self.proxy.server_close()

    def run(self, exe, *, base=None, resource=None, api_version=None,
            deployment_map=f"{MODEL}={DEPLOYMENT}", environ=None,
            provider=None, model=None, session_id=None, prompt="say hi"):
        self.count += 1
        run_dir = os.path.join(self.root, f"run-{self.count}")
        agent = os.path.join(run_dir, "agent")
        work = os.path.join(run_dir, "work")
        os.makedirs(agent)
        os.makedirs(work)
        model_entry = {"id": MODEL}
        model_entry.update(model or {})
        descriptor = {
            "api": API,
            "baseUrl": base or "https://ignored.invalid",
            "apiKey": "fixture",
            "models": [model_entry],
        }
        descriptor.update(provider or {})
        Path(agent, "models.json").write_text(
            json.dumps({"providers": {PROVIDER: descriptor}}))
        proxy_url = f"http://127.0.0.1:{self.proxy.server_address[1]}"
        env = {
            "PATH": os.environ.get("PATH", ""),
            "HOME": agent,
            "PI_CODING_AGENT_DIR": agent,
            "PI_CODING_AGENT_SESSION_DIR": os.path.join(agent, "sessions"),
            "PI_OFFLINE": "1",
            "PI_SKIP_VERSION_CHECK": "1",
            "HTTPS_PROXY": proxy_url, "https_proxy": proxy_url,
            "HTTP_PROXY": proxy_url, "http_proxy": proxy_url,
            "NO_PROXY": "", "no_proxy": "",
            "NODE_EXTRA_CA_CERTS": self.fixtures.ca,
            "CURL_CA_BUNDLE": self.fixtures.ca,
            "SSL_CERT_FILE": self.fixtures.ca,
            "AZURE_OPENAI_API_KEY": "fixture",
        }
        if base is not None:
            env["AZURE_OPENAI_BASE_URL"] = base
        if resource is not None:
            env["AZURE_OPENAI_RESOURCE_NAME"] = resource
        if api_version is not None:
            env["AZURE_OPENAI_API_VERSION"] = api_version
        if deployment_map is not None:
            env["AZURE_OPENAI_DEPLOYMENT_NAME_MAP"] = deployment_map
        env.update(environ or {})
        command = [exe, "--mode", "json", "--no-extensions", "--no-skills",
                   "--no-context-files", "--provider", PROVIDER, "--model", MODEL]
        if session_id is not None:
            command += ["--session-id", session_id]
        command.append(prompt)
        self.proxy.reset()
        try:
            result = subprocess.run(
                command, cwd=work, env=env, capture_output=True, text=True,
                timeout=90, stdin=subprocess.DEVNULL)
        except subprocess.TimeoutExpired as exc:
            raise Mismatch(f"{exe} timed out") from exc
        with self.proxy.lock:
            requests = list(self.proxy.requests)
            connects = list(self.proxy.connects)
            errors = list(self.proxy.errors)
        message = assistant_message(result.stdout)
        return Observation(result.returncode, result.stderr, requests, connects,
                           errors, message)

    def pair(self, label, **options):
        pi = self.run(self.pi, **options)
        rust = self.run(self.rust, **options)
        for side, seen in (("pi", pi), ("rust", rust)):
            require(seen.rc == 0, f"{label}: {side} exited {seen.rc}: {seen.stderr.strip()[:200]}")
            require(not seen.errors, f"{label}: {side} proxy saw {seen.errors}")
        return pi, rust

    def compare_transport(self, label, pi, rust, *, user_agent=None,
                          api_version="v1"):
        ep, er = pi.request, rust.request
        equal(ep["path"], er["path"], f"{label} path")
        equal(ep["query"], er["query"], f"{label} query")
        equal(ep["headers"].get("host"), er["headers"].get("host"), f"{label} host header")
        require("/deployments/" not in ep["path"], f"{label}: deployment leaked into path")
        pi_key = ep["headers"].get("api-key")
        rust_key = er["headers"].get("api-key")
        require(pi_key is not None and rust_key is not None, f"{label}: api-key header missing")
        require(pi_key == rust_key, f"{label}: api-key header differs")
        require("authorization" not in ep["headers"], f"{label}: pi sent Authorization")
        require("authorization" not in er["headers"], f"{label}: rust sent Authorization")
        if user_agent is not None:
            equal(ep["headers"].get("user-agent"), user_agent, f"{label} pi user-agent")
            equal(er["headers"].get("user-agent"), user_agent, f"{label} rust user-agent")
        else:
            equal(ep["headers"].get("user-agent"), self.ua, f"{label} pi default user-agent")
            equal(er["headers"].get("user-agent"), self.ua, f"{label} rust default user-agent")
        equal(ep["headers"].get("content-type"), er["headers"].get("content-type"),
              f"{label} content-type")
        equal(ep["headers"]["content-type"], "application/json", f"{label} pi content-type")
        if api_version is not None:
            equal(ep["query"], f"api-version={api_version}", f"{label} pi api-version")
            equal(er["query"], f"api-version={api_version}", f"{label} rust api-version")
        equal(ep["body"].get("model"), DEPLOYMENT, f"{label} pi deployment")
        equal(er["body"].get("model"), DEPLOYMENT, f"{label} rust deployment")
        equal(assistant_text(pi), assistant_text(rust), f"{label} assistant text")
        equal(pi.assistant.get("stopReason"), "stop", f"{label} pi stopReason")
        equal(rust.assistant.get("stopReason"), "stop", f"{label} rust stopReason")
        self.compare_bodies(label, ep["body"], er["body"])
        return {
            "connect": pi.connects[0] if pi.connects else None,
            "path": ep["path"],
            "query": ep["query"],
            "api_key": "present and equal",
            "user_agent": ep["headers"].get("user-agent"),
            "body": body_evidence(ep["body"]),
        }

    def compare_bodies(self, label, pi_body, rust_body):
        equal(normalize_body(pi_body), normalize_body(rust_body), f"{label} request body")


def assistant_text(observation):
    content = observation.assistant.get("content") or []
    return "".join(part.get("text", "") for part in content if isinstance(part, dict))


def normalize_body(body):
    """Drop only values that depend on the install: system prompt text and session key."""
    def walk(value):
        if isinstance(value, dict):
            if value.get("role") == "system" and "content" in value:
                return {**value, "content": "<system-prompt>"}
            return {key: ("<prompt-cache-key>" if key == "prompt_cache_key" else walk(item))
                    for key, item in value.items()}
        if isinstance(value, list):
            return [walk(item) for item in value]
        return value
    return walk(body)


def body_evidence(body):
    tools = body.get("tools") or []
    key = body.get("prompt_cache_key")
    return {
        "model": body.get("model"),
        "store": body.get("store"),
        "prompt_cache_key_length": len(key) if isinstance(key, str) else None,
        "tools": len(tools),
        "tools_with_strict": sum(1 for tool in tools if "strict" in tool),
        "stream": body.get("stream"),
    }


def url_case(base):
    """Case probe: the client base URL from the suite normalizes to this wire URL.

    `base` is exactly the URL the suite passes to `captureClientBaseUrl`; the
    expected wire path is the normalized base + `/responses`.
    """
    normalized = {
        "https://marc-quicktests-resource.cognitiveservices.azure.com": "/openai/v1",
        "https://marc-quicktests-resource.ai.azure.com": "/openai/v1",
        "https://my-resource.openai.azure.com": "/openai/v1",
        "https://my-resource.cognitiveservices.azure.com/openai": "/openai/v1",
        "https://my-resource.cognitiveservices.azure.com/openai/v1": "/openai/v1",
        "https://my-resource.services.ai.azure.com/openai/v1/responses": "/openai/v1",
        "https://my-proxy.example.com/v1": "/v1",
        "https://my-resource.openai.azure.com/openai?api-version=2024-12-01": "/openai/v1",
        "https://my-proxy.example.com/v1?custom=true": "/v1",
    }[base]

    def probe(driver):
        pi, rust = driver.pair(base, base=base)
        if base == "https://my-proxy.example.com/v1?custom=true":
            # The pinned suite only asserts that the client keeps `?custom=true`.
            # openai@7.19.0 builds the wire URL by string concatenation
            # (`baseURL + "/responses"`), which folds the appended path into the
            # query (`custom=true%2Fresponses`); the port composes it correctly.
            # Compare the preserved query parameter rather than that SDK quirk.
            equal(pi.request["path"], "/v1", "pi proxy path")
            equal(rust.request["path"], "/v1/responses", "rust proxy path")
            for side, seen in (("pi", pi), ("rust", rust)):
                query = seen.request["query"]
                require("custom=true" in query, f"{side} proxy query lost: {query!r}")
                require("api-version=v1" in query, f"{side} api-version missing: {query!r}")
                equal(seen.request["headers"].get("host"), "my-proxy.example.com",
                      f"{side} proxy host")
                equal(seen.connects, ["my-proxy.example.com:443"], f"{side} proxy connect")
            equal(pi.request["headers"].get("api-key"), rust.request["headers"].get("api-key"),
                  "proxy query api-key")
            equal(pi.request["body"].get("model"), DEPLOYMENT, "proxy query pi deployment")
            equal(rust.request["body"].get("model"), DEPLOYMENT, "proxy query rust deployment")
            driver.compare_bodies("proxy query", pi.request["body"], rust.request["body"])
            return {
                "path": pi.request["path"], "query": pi.request["query"],
                "rust_query": rust.request["query"],
                "note": "suite asserts baseURL query preservation; openai SDK folds "
                        "the appended path into the query, port composes /responses "
                        "before the query",
            }
        evidence = driver.compare_transport(base, pi, rust)
        host = urlsplit(base).hostname
        for side, seen in (("pi", pi), ("rust", rust)):
            equal(seen.request["headers"].get("host"), host, f"{base} {side} host")
            equal(seen.connects, [f"{host}:443"], f"{base} {side} connect")
            equal(seen.request["path"], f"{normalized}/responses",
                  f"{base} {side} path")
        return evidence
    return probe


def normalizes_cognitive_services_root_endpoints(driver):
    return url_case("https://marc-quicktests-resource.cognitiveservices.azure.com")(driver)


def normalizes_microsoft_foundry_root_endpoints(driver):
    return url_case("https://marc-quicktests-resource.ai.azure.com")(driver)


def normalizes_azure_openai_root_endpoints(driver):
    return url_case("https://my-resource.openai.azure.com")(driver)


def normalizes_openai_path_to_v1(driver):
    return url_case("https://my-resource.cognitiveservices.azure.com/openai")(driver)


def preserves_openai_v1_endpoints(driver):
    return url_case("https://my-resource.cognitiveservices.azure.com/openai/v1")(driver)


def normalizes_openai_v1_responses_to_v1(driver):
    return url_case("https://my-resource.services.ai.azure.com/openai/v1/responses")(driver)


def preserves_explicit_non_azure_proxy_paths(driver):
    return url_case("https://my-proxy.example.com/v1")(driver)


def strips_query_params_when_normalizing_azure_host_urls(driver):
    return url_case(
        "https://my-resource.openai.azure.com/openai?api-version=2024-12-01")(driver)


def preserves_query_params_on_non_azure_proxy_urls(driver):
    return url_case("https://my-proxy.example.com/v1?custom=true")(driver)


def throws_on_invalid_urls(driver):
    pi, rust = driver.pair("invalid-url",
                           environ={"AZURE_OPENAI_BASE_URL": "not-a-url"})
    require(not pi.requests and not rust.requests, "invalid URL reached the network")
    require(not pi.connects and not rust.connects, "invalid URL opened a connection")
    expected = "Invalid Azure OpenAI base URL"
    equal(pi.assistant.get("stopReason"), "error", "invalid URL pi stopReason")
    equal(rust.assistant.get("stopReason"), "error", "invalid URL rust stopReason")
    pi_message = pi.assistant.get("errorMessage") or ""
    rust_message = rust.assistant.get("errorMessage") or ""
    require(expected in pi_message, f"pi error message: {pi_message!r}")
    require(expected in rust_message, f"rust error message: {rust_message!r}")
    return {"pi_error": pi_message, "rust_error": rust_message}


def clamps_prompt_cache_key(driver):
    session = "x" * 67
    pi, rust = driver.pair("prompt-cache-key", base="https://my-resource.openai.azure.com",
                           session_id=session)
    evidence = driver.compare_transport("prompt-cache-key", pi, rust)
    for side, seen in (("pi", pi), ("rust", rust)):
        equal(seen.request["body"].get("prompt_cache_key"), "x" * 64,
              f"{side} prompt_cache_key clamp")
    return evidence


def disables_server_side_response_storage(driver):
    pi, rust = driver.pair("store", base="https://my-resource.openai.azure.com")
    evidence = driver.compare_transport("store", pi, rust)
    for side, seen in (("pi", pi), ("rust", rust)):
        equal(seen.request["body"].get("store"), False, f"{side} store")
    return evidence


def honors_supports_strict_mode_false(driver):
    compat = {"compat": {"supportsStrictMode": False}}
    pi, rust = driver.pair("strict", base="https://my-resource.openai.azure.com",
                           model=compat)
    evidence = driver.compare_transport("strict", pi, rust)
    for side, seen in (("pi", pi), ("rust", rust)):
        tools = seen.request["body"].get("tools") or []
        require(tools, f"{side} sent no tools")
        require(all("strict" not in tool for tool in tools),
                f"{side} serialized strict with supportsStrictMode false")
    return evidence


def builds_default_url_from_resource_name(driver):
    pi, rust = driver.pair("resource-name", resource="my-resource", base=None)
    evidence = driver.compare_transport("resource-name", pi, rust)
    for side, seen in (("pi", pi), ("rust", rust)):
        equal(seen.connects, [f"my-resource.openai.azure.com:443"], f"{side} connect")
        equal(seen.request["path"], "/openai/v1/responses", f"{side} default path")
    return evidence


def forwards_provider_stream_events(driver):
    raise Skipped("onProviderStreamEvent is an SDK callback; the CLI exposes no "
                  "equivalent hook for this case")


def uses_pi_user_agent_by_default(driver):
    pi, rust = driver.pair("user-agent", base="https://my-resource.openai.azure.com")
    evidence = driver.compare_transport("user-agent", pi, rust)
    require(evidence["user_agent"] == driver.ua,
            f"default user-agent {evidence['user_agent']!r} != {driver.ua!r}")
    return evidence


def lets_explicit_headers_override_user_agent(driver):
    model = {"headers": {"User-Agent": "custom-agent"}}
    pi, rust = driver.pair("user-agent-override",
                           base="https://my-resource.openai.azure.com", model=model)
    evidence = driver.compare_transport("user-agent-override", pi, rust,
                                        user_agent="custom-agent")
    return evidence


CASES = [
    ("normalizes Cognitive Services root endpoints to /openai/v1",
     normalizes_cognitive_services_root_endpoints),
    ("normalizes Microsoft Foundry root endpoints to /openai/v1",
     normalizes_microsoft_foundry_root_endpoints),
    ("normalizes Azure OpenAI root endpoints to /openai/v1",
     normalizes_azure_openai_root_endpoints),
    ("normalizes /openai to /openai/v1", normalizes_openai_path_to_v1),
    ("preserves /openai/v1 endpoints", preserves_openai_v1_endpoints),
    ("normalizes /openai/v1/responses to /openai/v1",
     normalizes_openai_v1_responses_to_v1),
    ("preserves explicit non-Azure proxy paths", preserves_explicit_non_azure_proxy_paths),
    ("strips query params when normalizing Azure host URLs",
     strips_query_params_when_normalizing_azure_host_urls),
    ("preserves query params on non-Azure proxy URLs",
     preserves_query_params_on_non_azure_proxy_urls),
    ("throws on invalid URLs", throws_on_invalid_urls),
    ("clamps prompt_cache_key to OpenAI's 64-character limit", clamps_prompt_cache_key),
    ("disables server-side response storage", disables_server_side_response_storage),
    ("honors supportsStrictMode: false", honors_supports_strict_mode_false),
    ("builds correct default URL from AZURE_OPENAI_RESOURCE_NAME",
     builds_default_url_from_resource_name),
    ("forwards parsed events in order before normalizing the response",
     forwards_provider_stream_events),
    ("uses pi's User-Agent by default", uses_pi_user_agent_by_default),
    ("lets explicit headers override the default User-Agent",
     lets_explicit_headers_override_user_agent),
]


def source_cases(path):
    cases = []
    for line, text in enumerate(path.read_text().splitlines(), 1):
        match = re.match(r'\s*it\("([^"]+)"', text)
        if match:
            cases.append((line, match.group(1)))
    return cases


def probe_deployment_fallback(driver):
    pi, rust = driver.pair("deployment-fallback",
                           base="https://my-resource.openai.azure.com",
                           deployment_map=None)
    for side, seen in (("pi", pi), ("rust", rust)):
        equal(seen.request["body"].get("model"), MODEL, f"{side} unmapped model")
    return {"model": MODEL, "map": None}


def probe_deployment_last_entry(driver):
    mapping = f"{MODEL}=first, {MODEL} = second "
    pi, rust = driver.pair("deployment-last", base="https://my-resource.openai.azure.com",
                           deployment_map=mapping)
    for side, seen in (("pi", pi), ("rust", rust)):
        equal(seen.request["body"].get("model"), "second", f"{side} last entry")
    return {"model": "second", "map": mapping}


def probe_deployment_empty_entries(driver):
    mapping = f",, other=deploy, {MODEL}="
    pi, rust = driver.pair("deployment-empty", base="https://my-resource.openai.azure.com",
                           deployment_map=mapping)
    for side, seen in (("pi", pi), ("rust", rust)):
        equal(seen.request["body"].get("model"), MODEL, f"{side} empty entry fallback")
    return {"model": MODEL, "map": mapping}


def probe_custom_api_version(driver):
    pi, rust = driver.pair("api-version", base="https://my-resource.openai.azure.com",
                           api_version="preview-2025")
    evidence = driver.compare_transport("api-version", pi, rust,
                                        api_version="preview-2025")
    return evidence


PROBES = [
    ("deployment map falls back to the catalog model id", probe_deployment_fallback),
    ("deployment map uses the last entry and trims whitespace", probe_deployment_last_entry),
    ("deployment map ignores empty values and malformed entries",
     probe_deployment_empty_entries),
    ("honors a custom AZURE_OPENAI_API_VERSION", probe_custom_api_version),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--upstream", required=True, type=Path,
                        help="pinned Pi checkout used by the official binary")
    parser.add_argument("--pi", required=True, type=Path, help="official Pi executable")
    parser.add_argument("--rust", required=True, type=Path, help="pi-port executable")
    parser.add_argument("--report", type=Path, help="write the suite report JSON here")
    args = parser.parse_args()

    driver = Driver(args.upstream, args.pi, args.rust)
    failures = []
    results = {}
    try:
        cases = source_cases(driver.suite)
        titles = [title for _line, title in cases]
        expected_titles = [title for title, _probe in CASES]
        require(titles == expected_titles,
                f"case table drifted from {SUITE}:\n  source={titles}\n  driver={expected_titles}")
        for line, title in cases:
            probe = dict(CASES)[title]
            try:
                evidence = probe(driver)
            except Skipped as exc:
                results[title] = {
                    "line": line, "title": title, "status": "skipped",
                    "evidence": f"tests/reference/azure-openai-base-url.py::{probe.__name__}",
                    "reason": str(exc),
                }
                print(f"[skipped] line {line} {title}: {exc}")
                continue
            except Mismatch as exc:
                failures.append(f"line {line} {title}: {exc}")
                print(f"[failed] line {line} {title}: {exc}")
                continue
            results[title] = {
                "line": line, "title": title, "status": "verified",
                "evidence": f"tests/reference/azure-openai-base-url.py::{probe.__name__}",
                "observed": evidence,
            }
            print(f"[verified] line {line} {title}: {compact(evidence)}")

        probe_results = []
        for title, probe in PROBES:
            try:
                evidence = probe(driver)
            except Mismatch as exc:
                failures.append(f"probe {title}: {exc}")
                print(f"[failed] probe {title}: {exc}")
                continue
            probe_results.append({
                "title": title,
                "evidence": f"tests/reference/azure-openai-base-url.py::{probe.__name__}",
                "observed": evidence,
            })
            print(f"[probe] {title}: {compact(evidence)}")
    finally:
        driver.close()

    verified = sum(1 for result in results.values() if result["status"] == "verified")
    skipped = sum(1 for result in results.values() if result["status"] == "skipped")
    print(f"summary: {verified} verified, {skipped} skipped, {len(probe_results)} probes, "
          f"{len(failures)} failures")
    if failures:
        for failure in failures:
            print(f"FAILURE: {failure}", file=sys.stderr)
        return 1

    if args.report:
        report = {
            "suite": SUITE,
            "pin": PIN,
            "argv": ARGV,
            "command": COMMAND,
            "cases": [results[title] for _line, title in cases],
            "probes": probe_results,
        }
        args.report.write_text(json.dumps(report, indent=2) + "\n")
        print(f"report: {args.report}")
    return 0


def compact(evidence):
    if not isinstance(evidence, dict):
        return json.dumps(evidence)
    parts = []
    for key in ("connect", "path", "query", "rust_query", "model", "user_agent",
                "pi_error", "rust_error"):
        if key in evidence:
            parts.append(f"{key}={evidence[key]}")
    body = evidence.get("body")
    if isinstance(body, dict):
        parts.append("body=" + "/".join(
            f"{key}:{body[key]}" for key in sorted(body)))
    return " ".join(parts)


if __name__ == "__main__":
    sys.exit(main())

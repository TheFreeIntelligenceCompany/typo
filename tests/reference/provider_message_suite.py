#!/usr/bin/env python3
"""Compare pinned provider message cases against Pi and Rust.

Run the pinned Vitest suite, then execute its original case bodies through
both public SDKs. Compare case registrations, assertions, returned messages,
and the ordered message histories received by the loopback transports.
"""

from __future__ import annotations

import argparse
from collections import Counter
import base64
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time

from reconcile_upstream_cases import extract_cases
from http.server import BaseHTTPRequestHandler
from urllib.parse import unquote, urlsplit

PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
REFERENCE = Path(__file__).resolve().parent

# Reuse the loopback protocol bodies from the direct-provider comparison.
_spec = importlib.util.spec_from_file_location("direct_provider_loopback", REFERENCE / "direct-provider-loopback.py")
_dp = importlib.util.module_from_spec(_spec)
assert _spec.loader is not None
_spec.loader.exec_module(_dp)

MARKER = _dp.MARKER
ENV = {
    "GEMINI_API_KEY": "fixture-google",
    "OPENAI_API_KEY": "fixture-openai",
    "AZURE_OPENAI_API_KEY": "fixture-azure",
    "AZURE_OPENAI_BASE_URL": "https://fixture.invalid/azure",
    "ANTHROPIC_API_KEY": "fixture-anthropic",
    "XAI_API_KEY": "fixture-xai",
    "GROQ_API_KEY": "fixture-groq",
    "CEREBRAS_API_KEY": "fixture-cerebras",
    "CLOUDFLARE_API_KEY": "fixture-cloudflare",
    "CLOUDFLARE_ACCOUNT_ID": "fixture-account",
    "CLOUDFLARE_GATEWAY_ID": "fixture-gateway",
    "HF_TOKEN": "fixture-huggingface",
    "TOGETHER_API_KEY": "fixture-together",
    "BASETEN_API_KEY": "fixture-baseten",
    "ZAI_API_KEY": "fixture-zai",
    "MISTRAL_API_KEY": "fixture-mistral",
    "MINIMAX_API_KEY": "fixture-minimax",
    "XIAOMI_API_KEY": "fixture-xiaomi",
    "XIAOMI_TOKEN_PLAN_CN_API_KEY": "fixture-xiaomi-cn",
    "XIAOMI_TOKEN_PLAN_AMS_API_KEY": "fixture-xiaomi-ams",
    "XIAOMI_TOKEN_PLAN_SGP_API_KEY": "fixture-xiaomi-sgp",
    "QWEN_TOKEN_PLAN_API_KEY": "fixture-qwen",
    "QWEN_TOKEN_PLAN_CN_API_KEY": "fixture-qwen-cn",
    "KIMI_API_KEY": "fixture-kimi",
    "AI_GATEWAY_API_KEY": "fixture-vercel",
    "AWS_ACCESS_KEY_ID": "AKIAFIXTURE",
    "AWS_SECRET_ACCESS_KEY": "fixture-secret",
    "AWS_REGION": "us-east-1",
    "AWS_DEFAULT_REGION": "us-east-1",
    "AWS_BEDROCK_FORCE_HTTP1": "1",
}

OAUTH = {
    "anthropic": "fixture-anthropic-oauth",
    # getGitHubCopilotBaseUrl parses this even when model.baseUrl is routed.
    "github-copilot": "tid=1;exp=4102444800000;proxy-ep=proxy.individual.githubcopilot.com;",
    "openai-codex": "",
}


def b64url(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def codex_jwt() -> str:
    header = b64url(json.dumps({"alg": "none", "typ": "JWT"}, separators=(",", ":")).encode())
    payload = b64url(json.dumps({
        "https://api.openai.com/auth": {"chatgpt_account_id": "acct_empty_suite"},
        "exp": 4102444800,
    }, separators=(",", ":")).encode())
    return f"{header}.{payload}.fixture-signature"


OAUTH["openai-codex"] = codex_jwt()


def route_api(path: str, query: str, headers: dict[str, str]) -> str | None:
    """Map a path to an API, matching direct-provider-loopback's routing."""
    if path.startswith("/p/"):
        return unquote(path.split("/", 2)[2].split("/", 1)[0])
    if "/converse-stream" in path:
        return "bedrock-converse-stream"
    if path.endswith("/codex/responses"):
        return "openai-codex-responses"
    if ":streamGenerateContent" in path:
        return "google-vertex" if "/vertex" in path else "google-generative-ai"
    if path.endswith("/v1/chat/completions"):
        return "mistral-conversations"
    if path.endswith("/chat/completions"):
        return "openai-completions"
    if path.endswith("/v1/messages"):
        return "anthropic-messages"
    if path.endswith("/messages"):
        return "pi-messages"
    if path.endswith("/responses"):
        if headers.get("api-key") or "api-version" in query:
            return "azure-openai-responses"
        return "openai-responses"
    return None


class Loopback:
    """One deterministic server for every advertised streaming API."""

    def __init__(self, case_file):
        self.case_file = case_file
        self.requests: list[dict] = []
        self.lock = threading.Lock()
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *args):
                pass

            def api(self):
                parts = urlsplit(self.path)
                headers = {key.lower(): value for key, value in self.headers.items()}
                return route_api(parts.path, parts.query, headers)

            def record(self, api, method, body=b"", parsed=None, connection=None):
                headers = {key.lower(): value for key, value in self.headers.items()}
                with outer.lock:
                    outer.requests.append({
                        "case": outer.case_file.read_text(),
                        "api": api,
                        "method": method,
                        "path": urlsplit(self.path).path,
                        "query": urlsplit(self.path).query,
                        "headers": headers,
                        "bodyLength": len(body),
                        "body": parsed,
                        "connection": connection,
                    })

            def read_body(self):
                if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
                    chunks = []
                    while True:
                        line = self.rfile.readline().strip()
                        if not line:
                            continue
                        size = int(line.split(b";", 1)[0], 16)
                        if size == 0:
                            self.rfile.readline()
                            break
                        chunks.append(self.rfile.read(size))
                        self.rfile.read(2)
                    return b"".join(chunks)
                size = int(self.headers.get("Content-Length", "0"))
                return self.rfile.read(size)

            def send(self, api, body: bytes):
                content_type = ("application/vnd.amazon.eventstream"
                                if api == "bedrock-converse-stream" else "text/event-stream")
                self.send_response(200)
                self.send_header("Content-Type", content_type)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                self.wfile.flush()

            def do_POST(self):
                api = self.api()
                if api is None:
                    self.send_error(404)
                    return
                raw = self.read_body()
                try:
                    parsed = json.loads(raw or b"{}")
                except Exception:
                    parsed = None
                self.record(api, "POST", raw, parsed)
                if api == "bedrock-converse-stream":
                    frames = [
                        ("messageStart", {"role": "assistant"}),
                        ("contentBlockDelta", {"contentBlockIndex": 0, "delta": {"text": MARKER}}),
                        ("contentBlockStop", {"contentBlockIndex": 0}),
                        ("messageStop", {"stopReason": "end_turn"}),
                        ("metadata", {"usage": {"inputTokens": 5, "outputTokens": 2, "totalTokens": 7}}),
                    ]
                    body = b"".join(_dp.bedrock_frame(payload, event_type=name) for name, payload in frames)
                else:
                    body = (_dp.text_body(api, parsed or {}) or "").encode()
                self.send(api, body)

            def do_GET(self):
                api = self.api()
                if api is None:
                    self.send_error(404)
                    return
                if self.headers.get("Upgrade", "").lower() != "websocket":
                    self.record(api, "GET")
                    self.send_error(404)
                    return
                key = self.headers.get("Sec-WebSocket-Key")
                if not key:
                    self.send_error(400)
                    return
                accept = base64.b64encode(hashlib.sha1((key + _dp.WS_GUID).encode()).digest()).decode()
                self.send_response(101, "Switching Protocols")
                self.send_header("Upgrade", "websocket")
                self.send_header("Connection", "Upgrade")
                self.send_header("Sec-WebSocket-Accept", accept)
                self.end_headers()
                self.close_connection = True
                self.connection.settimeout(60)
                try:
                    while True:
                        frame = _dp.ws_read(self.rfile)
                        if frame is None:
                            return
                        _fin, opcode, payload = frame
                        if opcode == 8:
                            try:
                                self.wfile.write(_dp.ws_frame(payload, 8))
                                self.wfile.flush()
                            except OSError:
                                pass
                            return
                        if opcode == 9:
                            self.wfile.write(_dp.ws_frame(payload, 10))
                            self.wfile.flush()
                            continue
                        if opcode == 10:
                            continue
                        if opcode not in (1, 2, 0):
                            continue
                        try:
                            parsed = json.loads(payload)
                        except Exception:
                            parsed = None
                        self.record(api, "WS", payload, parsed, connection="websocket")
                        for event in _dp.responses_event_list(text_marker=MARKER, tool=False):
                            self.wfile.write(_dp.ws_frame(json.dumps(event)))
                            self.wfile.flush()
                            time.sleep(0.002)
                except (BrokenPipeError, ConnectionResetError, OSError, ValueError):
                    return

        self.server = _dp.Server(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def root_url(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def close(self):
        self.server.shutdown()
        self.server.server_close()


PI_COMPAT = r'''
import fs from "node:fs";
import { complete as productionComplete, getModel as productionGetModel } from __UPSTREAM_COMPAT__;

const logPath = process.env.PI_EMPTY_LOG;
const port = process.env.PI_EMPTY_PORT;

function route(model) {
	if (!model) return model;
	return { ...model, baseUrl: `http://127.0.0.1:${port}/p/${model.api}` };
}

export function getModel(provider, id) {
	return route(productionGetModel(provider, id));
}

function contentShape(content) {
	if (typeof content === "string") return content;
	if (!Array.isArray(content)) return content == null ? null : String(content);
	return content.map(part => {
		const text = part && typeof part === "object" && "text" in part ? String(part.text) : "";
		return { type: part && part.type, text };
	});
}

function requestShape(context) {
	return (context?.messages ?? []).map(message => ({
		role: message.role,
		content: contentShape(message.content),
	}));
}

function responseShape(response) {
	if (!response) return null;
	return {
		role: response.role,
		stopReason: response.stopReason,
		errorMessage: response.errorMessage,
		content: (response.content ?? []).map(part => ({
			type: part.type,
			text: typeof part.text === "string" ? part.text : undefined,
			name: part.name,
		})),
	};
}

export async function complete(model, context, options) {
	try {
		const response = await productionComplete(model, context, options);
		fs.appendFileSync(logPath, JSON.stringify({
			provider: model.provider,
			id: model.id,
			api: model.api,
			request: requestShape(context),
			response: responseShape(response),
		}) + "\n");
		return response;
	} catch (error) {
		fs.appendFileSync(logPath, JSON.stringify({
			provider: model.provider,
			id: model.id,
			api: model.api,
			request: requestShape(context),
			threw: String(error && error.message || error),
		}) + "\n");
		throw error;
	}
}

export * from __UPSTREAM_COMPAT__;
'''

PI_OAUTH = r'''
export async function resolveApiKey(provider: string): Promise<string | undefined> {
	if (provider === "anthropic") return process.env.PI_EMPTY_ANTHROPIC_OAUTH;
	if (provider === "github-copilot") return process.env.PI_EMPTY_COPILOT_OAUTH;
	if (provider === "openai-codex") return process.env.PI_EMPTY_CODEX_OAUTH;
	return undefined;
}
'''

VITEST_CONFIG = r'''
import { defineConfig } from "vitest/config";

export default defineConfig({
	test: {
		include: ["test/*.test.ts"],
		testTimeout: 60000,
		hookTimeout: 60000,
		fileParallelism: false,
		pool: "forks",
		poolOptions: { forks: { singleFork: true } },
	},
});
'''

HOST_PRELUDE = r"""
const {expect} = await import(__VITEST__);
const hasAzureOpenAICredentials = () => true;
const hasBedrockCredentials = () => true;
const hasCloudflareAiGatewayCredentials = () => true;
const hasCloudflareWorkersAICredentials = () => true;
const resolveAzureDeploymentName = () => undefined;
const resolveApiKey = async provider => ({
    anthropic: process.env.PI_EMPTY_ANTHROPIC_OAUTH,
    "github-copilot": process.env.PI_EMPTY_COPILOT_OAUTH,
    "openai-codex": process.env.PI_EMPTY_CODEX_OAUTH,
})[provider];
const groups = [], cases = [];
function describe(group, register) {
    groups.push(group);
    try { register(); } finally { groups.pop(); }
}
describe.skipIf = skip => skip ? () => {} : describe;
function it(line, title, options, body) { cases.push({line, title, group:groups.at(-1), run:body ?? options}); }
it.skipIf = (line, skip) => (...args) => { if (!skip) it(line, ...args); };
"""

HOST_EXECUTE = r"""
for (const {line, title, group, run} of cases) {
    fs.writeFileSync(process.env.PI_EMPTY_CASE, process.env.PI_EMPTY_HOST + "-" + line);
    const before = expect.getState().assertionCalls;
    await run();
    const assertions = expect.getState().assertionCalls - before;
    if (assertions < 3) throw Error("Incomplete upstream assertions at line " + line);
    fs.appendFileSync(process.env.PI_EMPTY_RESULTS, JSON.stringify({line,title,group,assertions}) + "\n");
}
"""

EMPTY_MESSAGE_PROBES = r"""
// The Google SDK validates contents after the public payload callback.
const model = getModel("google", "gemini-2.5-flash");
for (const clear of [false, true]) {
    const tag = clear ? "clear" : "supply";
    fs.writeFileSync(process.env.PI_EMPTY_CASE, process.env.PI_EMPTY_HOST + "-" + tag);
    const content = clear ? "will be removed" : [];
    const response = await productionComplete(model, {messages:[{role:"user",content,timestamp:Date.now()}]}, {
        onPayload: params => ({...params, contents:clear ? [] : [{role:"user",parts:[{text:"added by callback"}]}]}),
    });
    if (clear) expect(response.errorMessage).toBe("contents are required");
    else expect(response.content.some(part => part.text === "__MARKER__")).toBe(true);
}
fs.writeFileSync(process.env.PI_EMPTY_CASE, process.env.PI_EMPTY_HOST + "-mixed-text");
const anthropic = getModel("anthropic", "claude-haiku-4-5");
await productionComplete(anthropic, {messages:[
    {role:"user", content:" keep ", timestamp:Date.now()},
    {role:"user", content:["\uFEFF\u00A0", " x ", "\u0085"].map(text => ({type:"text", text})), timestamp:Date.now()},
]}, {cacheRetention:"none"});
"""

UNICODE_PROBES = r"""
const model = getModel("anthropic", "claude-haiku-4-5");
const image = {type:"image",mimeType:"image/png",data:"AQID"};
const text = value => ({type:"text",text:value});
const probes = {
    "unicode-text":[text(""), text("\uDC00a\uD800\uDC00b\uD800"), text("")],
    "empty-tool":[], "only-image":[image], "mixed-image":[{...text(""), textSignature:"fixture"},image,text("end")],
};
for (const [tag, content] of Object.entries(probes)) {
    fs.writeFileSync(process.env.PI_EMPTY_CASE, process.env.PI_EMPTY_HOST + "-" + tag);
    const messages = [
        {role:"user",content:"use tool",timestamp:0},
        {role:"assistant",content:[{type:"toolCall",id:"tool1",name:"read",arguments:{}}],
         api:model.api,provider:model.provider,model:model.id,stopReason:"toolUse",timestamp:0},
        {role:"toolResult",toolCallId:"tool1",toolName:"read",content,isError:false,timestamp:0},
    ];
    const response = await productionComplete(model,{messages},{cacheRetention:"none"});
    expect(response.stopReason).toBe("stop");
}
const chat = getModel("groq", "openai/gpt-oss-20b");
fs.writeFileSync(process.env.PI_EMPTY_CASE, process.env.PI_EMPTY_HOST + "-code-output");
const chatResult = await productionComplete(chat, {messages:[
    {role:"user",content:"run",timestamp:0},
    {role:"assistant",api:chat.api,provider:chat.provider,model:chat.id,stopReason:"toolUse",timestamp:0,
     content:[{type:"toolCall",id:"call1",name:"codemode",arguments:{}}]},
    {role:"toolResult",toolCallId:"call1",toolName:"codemode",timestamp:0,isError:false,
     content:[text("Script completed\nWall time 0.1 seconds\nOutput:\n"),text("replacement")]},
]});
expect(chatResult.stopReason).toBe("stop");
"""

HOST_COMPLETE = r"""
fs.writeFileSync(process.env.PI_EMPTY_RESULTS + ".complete", "ok");
export default function register() {}
"""


def env_for(root: Path, loopback: Loopback) -> dict:
    env = {
        key: os.environ[key]
        for key in ("PATH", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TMPDIR", "TEMP", "TMP")
        if key in os.environ
    }
    env.update(ENV)
    env.update({
        "HOME": str(root / "home"),
        "USERPROFILE": str(root / "home"),
        "PI_CODING_AGENT_DIR": str(root / "agent"),
        "PI_OFFLINE": "1",
        "NO_COLOR": "1",
        "FORCE_COLOR": "0",
        "NO_PROXY": "127.0.0.1,localhost",
        "no_proxy": "127.0.0.1,localhost",
        "PI_EMPTY_PORT": str(loopback.port),
        "PI_EMPTY_LOG": str(root / "calls.jsonl"),
        "PI_EMPTY_ANTHROPIC_OAUTH": OAUTH["anthropic"],
        "PI_EMPTY_COPILOT_OAUTH": OAUTH["github-copilot"],
        "PI_EMPTY_CODEX_OAUTH": OAUTH["openai-codex"],
        # Azure model routing uses the overridden baseUrl; keep the deployment
        # map empty so the suite passes exactly the same options as upstream.
        "AZURE_OPENAI_DEPLOYMENT_NAME_MAP": "",
        "AZURE_OPENAI_BASE_URL": loopback.root_url(),
    })
    return env


def prepare_pi(root: Path, upstream: Path, source: Path) -> None:
    (root / "test").mkdir(parents=True)
    (root / "src").mkdir()
    (root / "home").mkdir()
    (root / "agent").mkdir()
    test_dir = source.parent
    shutil.copy2(source, root / "test" / source.name)
    for helper in ("azure-utils.ts", "bedrock-utils.ts", "cloudflare-utils.ts"):
        shutil.copy2(test_dir / helper, root / "test" / helper)
    (root / "test/oauth.ts").write_text(PI_OAUTH)
    compat_path = json.dumps(str(upstream / "packages/ai/src/compat.ts"))
    (root / "src/compat.ts").write_text(PI_COMPAT.replace("__UPSTREAM_COMPAT__", compat_path))
    (root / "vitest.config.mts").write_text(VITEST_CONFIG)
    (root / "package.json").write_text(json.dumps({"private": True, "type": "module"}) + "\n")
    os.symlink(upstream / "node_modules", root / "node_modules", target_is_directory=True)


def run_pi(root: Path, upstream: Path, loopback: Loopback, timeout: int) -> tuple[int, str, str, dict]:
    env = env_for(root, loopback)
    command = [
        str(upstream / "node_modules/.bin/vitest"), "run",
        "--config", str(root / "vitest.config.mts"),
        "--reporter=json", f"--outputFile={root / 'vitest.json'}",
    ]
    result = subprocess.run(command, cwd=root, env=env, text=True, capture_output=True, timeout=timeout)
    report_path = root / "vitest.json"
    if not report_path.exists():
        return result.returncode, result.stdout, result.stderr, {}
    report = json.loads(report_path.read_text())
    statuses = {}
    for file_result in report.get("testResults", []):
        for item in file_result.get("assertionResults", []):
            ancestors = item.get("ancestorTitles") or []
            block = ancestors[-1] if ancestors else ""
            statuses[(block, item.get("title", ""))] = {
                "status": item.get("status"),
                "messages": item.get("failureMessages") or [],
            }
    return result.returncode, result.stdout, result.stderr, statuses


def run_host(name, binary, root, source, upstream, registrations, loopback, timeout, empty_suite):
    spec = importlib.util.spec_from_file_location("stream_loopback", REFERENCE / "stream-suite-loopback.py")
    stream = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(stream)
    (root / "home").mkdir()
    (root / "agent").mkdir()
    (root / "agent/models.json").write_text(json.dumps({"providers": {
        provider: {"apiKey": "fixture-" + provider, "baseUrl": loopback.root_url()}
        for provider in stream.provider_names(source)
    }}))
    def resolve_module(module):
        return subprocess.check_output(
            ["node", "--input-type=module", "-e", "console.log(import.meta.resolve(process.argv[1]))", module],
            text=True, cwd=upstream / "packages/ai",
        ).strip()
    imports = HOST_PRELUDE.replace("__VITEST__", json.dumps(resolve_module("vitest")))
    if not empty_suite:
        imports += "const {Type} = await import(" + json.dumps(resolve_module("typebox")) + ");\n"
    module = root / "cases.mjs"
    module.write_text(PI_COMPAT.replace("__UPSTREAM_COMPAT__", '"@earendil-works/pi-ai/compat"')
                      + imports + stream.transform_suite(source, upstream) + HOST_EXECUTE
                      + (EMPTY_MESSAGE_PROBES.replace("__MARKER__", MARKER) if empty_suite else UNICODE_PROBES)
                      + HOST_COMPLETE)
    env = env_for(root, loopback)
    env.update(PI_EMPTY_CASE=str(loopback.case_file), PI_EMPTY_HOST=name,
               PI_EMPTY_RESULTS=str(root / "results.jsonl"), PI_SKIP_VERSION_CHECK="1")
    result = subprocess.run(
        [str(binary), "--mode", "rpc", "--offline", "--no-session", "-e", str(module)],
        cwd=root, env=env, text=True, input='{"type":"get_state","id":"ready"}\n',
        capture_output=True, timeout=timeout,
    )
    results = read_jsonl(root / "results.jsonl")
    calls = read_jsonl(root / "calls.jsonl")
    found = [(row["group"], row["title"]) for row in results]
    if result.returncode or not (root / "results.jsonl.complete").exists() or set(found) != set(registrations) or len(set(found)) != len(found) or len(calls) != len(found):
        raise RuntimeError(f"{name} observed {len(results)} cases and {len(calls)} model calls: "
                           + result.stderr[-1600:] + result.stdout[-300:])
    return {row["line"]: {**row, **call} for row, call in zip(results, calls, strict=True)}


def read_jsonl(path):
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def messages_on_wire(requests, case):
    messages = []
    for req in requests:
        if req["case"] != case or req["method"] not in ("WS", "POST"):
            continue
        body = req["body"]
        fields = {key: body[key] for key in ("contents", "input", "messages", "inputs") if key in body}
        if not fields:
            raise RuntimeError(f"Missing wire history for {case} and {req['api']}: {list(body)}")
        messages.append((req["api"], fields))
    return messages


def check_empty_probes(requests, host):
    mixed = messages_on_wire(requests, f"{host}-mixed-text")
    if mixed != [("anthropic-messages", {"messages": [
        {"role":"user", "content":" keep "},
        {"role":"user", "content":[{"type":"text", "text":" x "}, {"type":"text", "text":"\u0085"}]},
    ]})]:
        raise RuntimeError(f"{host} changed Anthropic text or ECMAScript whitespace filtering: {mixed}")
    if messages_on_wire(requests, f"{host}-clear"):
        raise RuntimeError(f"{host} sent a Google request after the callback cleared its contents")
    if messages_on_wire(requests, f"{host}-supply") != [
        ("google-generative-ai", {"contents":[{"role":"user","parts":[{"text":"added by callback"}]}]})
    ]:
        raise RuntimeError(f"{host} did not send the contents supplied by the callback")


def check_unicode_probes(requests, host):
    image = {"type":"image", "source":{"type":"base64", "media_type":"image/png", "data":"AQID"}}
    expected = {
        "unicode-text":"\na𐀀b\n", "empty-tool":"",
        "only-image":[{"type":"text","text":"(see attached image)"}, image],
        "mixed-image":[{"type":"text","text":""}, image, {"type":"text","text":"end"}],
    }
    for tag, content in expected.items():
        wire = messages_on_wire(requests, f"{host}-{tag}")
        if len(wire) != 1:
            raise RuntimeError(f"{host} sent {len(wire)} requests for {tag}")
        result = wire[0][1]["messages"][-1]["content"][0]
        if result["type"] != "tool_result" or result["content"] != content:
            raise RuntimeError(f"{host} produced unexpected tool content for {tag}: {result}")

    wire = messages_on_wire(requests, f"{host}-code-output")
    if len(wire) != 1:
        raise RuntimeError(f"{host} sent {len(wire)} requests for Code Mode output")
    api, fields = wire[0]
    if api != "openai-completions":
        raise RuntimeError(f"{host} used unexpected transport {api}")
    output = next(item["content"] for item in fields["messages"] if item["role"] == "tool")
    if output != "Script completed\nWall time 0.1 seconds\nOutput:\n\nreplacement":
        raise RuntimeError(f"{host} changed Code Mode tool output block boundaries: {output!r}")


def main(suite_name, receipt, driver):
    empty_suite = suite_name == "empty.test.ts"
    suite_path = "packages/ai/test/" + suite_name
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi", type=Path)
    parser.add_argument("rust", type=Path)
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--timeout", type=int, default=240)
    args = parser.parse_args()
    upstream = args.upstream.resolve(strict=True)
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PIN:
        raise RuntimeError("Unexpected upstream revision " + revision)
    suite = upstream / suite_path
    source = suite.read_text()
    inventory = {(line, title) for title, line in extract_cases(suite)}
    with tempfile.TemporaryDirectory(prefix="provider-messages-") as directory:
        root = Path(directory)
        case_file = root / "current-case"
        case_file.write_text("vitest")
        loopback = Loopback(case_file)
        try:
            native = root / "vitest"
            prepare_pi(native, upstream, suite)
            code, out, err, statuses = run_pi(native, upstream, loopback, args.timeout)
            if code or not statuses or any(v["status"] != "passed" for v in statuses.values()):
                raise RuntimeError(f"Vitest returned {code}, {len(statuses)} cases: {out[-600:]} {err[-600:]}")
            hosts = {}
            for name, binary in [("pi", args.pi), ("rust", args.rust)]:
                path = root / name
                path.mkdir()
                hosts[name] = run_host(name, binary.resolve(strict=True), path, source, upstream,
                                       statuses, loopback, args.timeout, empty_suite)
            if set(hosts["pi"]) != set(hosts["rust"]) or len(hosts["pi"]) != len(statuses):
                raise RuntimeError("The hosts executed different source registrations")
            observed = {(line, row["title"]) for line, row in hosts["pi"].items()}
            if not inventory.issubset(observed):
                raise RuntimeError(f"Missing pinned literals: {inventory - observed}")
            native_calls = read_jsonl(native / "calls.jsonl")
            fields = ("provider", "id", "api", "request", "response")
            def observations(calls):
                return Counter(json.dumps([call[key] for key in fields], sort_keys=True) for call in calls)
            if observations(native_calls) != observations(hosts["pi"].values()):
                raise RuntimeError("Original Vitest and the official Pi binary observed different SDK calls")
            check_probes = check_empty_probes if empty_suite else check_unicode_probes
            for host in hosts:
                check_probes(loopback.requests, host)
            literals, conditional = [], []
            for line, pi in sorted(hosts["pi"].items()):
                rust = hosts["rust"][line]
                group, title = pi["group"], pi["title"]
                if (group, title) != (rust["group"], rust["title"]):
                    raise RuntimeError(f"Registration mismatch at {line}")
                rejects_empty = (pi["api"] == "google-generative-ai"
                                 and pi["request"] == [{"role": "user", "content": []}])
                if rejects_empty:
                    if pi["response"].get("errorMessage") != "contents are required":
                        raise RuntimeError(f"Unexpected reference error at {line}")
                elif MARKER not in json.dumps(pi["response"]) or pi["response"]["stopReason"] != "stop":
                    raise RuntimeError(f"Pi did not receive the loopback marker at {line}")
                wire = [messages_on_wire(loopback.requests, f"{host}-{line}") for host in ("pi", "rust")]
                if len(wire[0]) != (0 if rejects_empty else 1):
                    raise RuntimeError(f"Unexpected number of Pi transport requests at {line}")
                row = {"line":line, "title":title, "evidence":driver + "::" + group}
                differences = [key for key in ("provider","id","api","request","response","assertions") if pi[key] != rust[key]]
                if wire[0] != wire[1]:
                    differences.append("wire history")
                if differences:
                    row.update(status="divergent", reason="Pi and Rust differ in " + ", ".join(differences))
                    print(line,group,title,row["reason"],pi["response"],rust["response"],wire,flush=True)
                else:
                    row["status"] = "verified"
                (literals if (line, title) in inventory else conditional).append(row)
            argv = ["{python}", driver, "--upstream", "{upstream}", "{pi}", "{rust}"]
            report = {"suite":suite_path,"pin":PIN,"argv":argv,"command":" ".join(argv),
                      "cases":literals,"generated_cases":conditional}
            path = REFERENCE / "upstream-suites" / receipt
            if args.write_report:
                path.write_text(json.dumps(report, indent=2) + "\n")
            elif json.loads(path.read_text()) != report:
                raise RuntimeError(f"{suite_name} comparisons changed; review case results")
            for group in ("cases","generated_cases"):
                print(group, sum(row["status"] == "verified" for row in report[group]), "/", len(report[group]))
            return 0
        finally:
            loopback.close()

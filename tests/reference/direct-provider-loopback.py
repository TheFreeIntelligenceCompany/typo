#!/usr/bin/env python3
"""Loopback differential: Pi 1.0.0 vs Rust port on direct-provider wire shapes.

Usage: python3 direct-provider-loopback.py /path/to/pi /path/to/pi-port
Serves deterministic responses for all ten advertised chat APIs on
127.0.0.1 (SSE for nine; binary Amazon Event Stream frames for
bedrock-converse-stream), runs streaming + read-tool + resume scenarios
in both CLIs, and compares normalized events and request bodies.
Also runs RPC retry/cancellation scenarios per SSE API: a transient
HTTP 503 then success, exhausted retries, a permanent quota error (no
retry), abort during streaming, and abort_retry during retry backoff.
Bedrock is happy-path only here: the AWS SDK retries transport errors
inside Pi, so request counts cannot isolate the agent retry policy.
Provider (SDK) retries are disabled (retry.provider.maxRetries=0) so
only the agent-level retry policy is observed. Loopback only; synthetic
credentials only (a fixture AWS key pair and an unsigned Codex JWT
whose payload carries a fixture chatgpt_account_id).
"""
import base64, json, os, queue, subprocess, sys, tempfile, threading, time, zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

MARKER = "lumen-68453"
REQUESTS = []  # (api, body)
LOCK = threading.Lock()
COUNTS = {}  # (api, scenario) -> request count, reset per CLI run
SLOW_RELEASE = threading.Event()
SCENARIOS = ("retryonce", "always503", "perm400", "slowstream")

def sse(lines):
    return "".join(f"data: {json.dumps(x)}\n\n" if x != "[DONE]" else "data: [DONE]\n\n" for x in lines)

def chat_body(body):
    msgs = body.get("messages", [])
    if any(m.get("role") == "tool" for m in msgs):
        return sse([{"id": "c2", "model": body.get("model", "m"), "choices": [{"delta": {"content": MARKER}, "finish_reason": "stop"}]}, "[DONE]"])
    call = {"index": 0, "id": "call_1", "type": "function", "function": {"name": "read", "arguments": "{\"path\":\"marker.txt\"}"}}
    return sse([{"id": "c1", "model": body.get("model", "m"), "choices": [{"delta": {"tool_calls": [call]}}]},
                {"id": "c1", "model": body.get("model", "m"), "choices": [{"delta": {}, "finish_reason": "tool_calls"}]}, "[DONE]"])

def anthropic_body(body):
    content = json.dumps(body)
    if "tool_result" in content:
        events = [
            {"type": "message_start", "message": {"id": "m2", "model": body.get("model", "m"), "usage": {"input_tokens": 5, "output_tokens": 1}}},
            {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": MARKER}},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 3}},
            {"type": "message_stop"},
        ]
    else:
        events = [
            {"type": "message_start", "message": {"id": "m1", "model": body.get("model", "m"), "usage": {"input_tokens": 5, "output_tokens": 1}}},
            {"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "read", "input": {}}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"path\": \"marker.txt\"}"}},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 3}},
            {"type": "message_stop"},
        ]
    return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events)

def gemini_body(body):
    content = json.dumps(body)
    if "functionResponse" in content:
        chunk = {"candidates": [{"content": {"role": "model", "parts": [{"text": MARKER}]}, "finishReason": "STOP"}], "usageMetadata": {"promptTokenCount": 5, "candidatesTokenCount": 2, "totalTokenCount": 7}}
    else:
        chunk = {"candidates": [{"content": {"role": "model", "parts": [{"functionCall": {"name": "read", "args": {"path": "marker.txt"}}}]}, "finishReason": "STOP"}], "usageMetadata": {"promptTokenCount": 5, "totalTokenCount": 5}}
    return f"data: {json.dumps(chunk)}\n\n"

RESPONSES_APIS = ("openai-responses", "azure-openai-responses", "openai-codex-responses")
GOOGLE_APIS = ("google-generative-ai", "google-vertex")

def happy_body(api, body):
    """Streaming tool-call (or follow-up text) response bytes for one API."""
    if api == "openai-completions" or api == "mistral-conversations":
        return chat_body(body).encode()
    if api == "anthropic-messages":
        return anthropic_body(body).encode()
    if api in GOOGLE_APIS:
        return gemini_body(body).encode()
    if api in RESPONSES_APIS:
        tool = "function_call_output" not in json.dumps(body)
        return responses_events(text_marker=MARKER, tool=tool).encode()
    if api == "bedrock-converse-stream":
        return bedrock_body(body)
    return pi_messages_body(body).encode()

def text_body(api, body):
    """Single-turn success text (no tool call) for retry/cancel scenarios."""
    if api in ("openai-completions", "mistral-conversations"):
        return sse([{"id": "c9", "model": body.get("model", "m"), "choices": [{"delta": {"content": MARKER}, "finish_reason": "stop"}]}, "[DONE]"])
    if api == "anthropic-messages":
        events = [
            {"type": "message_start", "message": {"id": "m9", "model": body.get("model", "m"), "usage": {"input_tokens": 5, "output_tokens": 1}}},
            {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": MARKER}},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 3}},
            {"type": "message_stop"},
        ]
        return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events)
    if api in RESPONSES_APIS:
        return responses_events(text_marker=MARKER, tool=False)
    if api == "pi-messages":
        usage = {"input": 5, "output": 2, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 7}
        return _sse_data([
            {"type": "start"},
            {"type": "text_start", "contentIndex": 0},
            {"type": "text_delta", "contentIndex": 0, "delta": MARKER},
            {"type": "text_end", "contentIndex": 0, "content": MARKER},
            {"type": "done", "reason": "stop", "usage": usage},
        ])
    chunk = {"candidates": [{"content": {"role": "model", "parts": [{"text": MARKER}]}, "finishReason": "STOP"}], "usageMetadata": {"promptTokenCount": 5, "candidatesTokenCount": 2, "totalTokenCount": 7}}
    return f"data: {json.dumps(chunk)}\n\n"

def partial_body(api):
    """First chunk of a held-open stream for the abort scenario."""
    if api in ("openai-completions", "mistral-conversations"):
        return sse([{"id": "c1", "model": "m", "choices": [{"delta": {"content": "partial-"}}]}]).encode()
    if api == "anthropic-messages":
        events = [
            {"type": "message_start", "message": {"id": "m1", "model": "m", "usage": {"input_tokens": 5, "output_tokens": 1}}},
            {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "partial-"}},
        ]
        return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode()
    if api in RESPONSES_APIS:
        return _sse_data([
            {"type": "response.created", "response": {"id": "resp_3", "status": "in_progress"}},
            {"type": "response.output_item.added", "output_index": 0,
             "item": {"type": "message", "id": "msg_3", "role": "assistant", "content": []}},
            {"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "item_id": "msg_3", "delta": "partial-"},
        ]).encode()
    if api == "pi-messages":
        return _sse_data([
            {"type": "start"},
            {"type": "text_start", "contentIndex": 0},
            {"type": "text_delta", "contentIndex": 0, "delta": "partial-"},
        ]).encode()
    chunk = {"candidates": [{"content": {"role": "model", "parts": [{"text": "partial-"}]}}], "usageMetadata": {"promptTokenCount": 5}}
    return f"data: {json.dumps(chunk)}\n\n".encode()

def _b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()

# Synthetic Codex credential: both CLIs extract the account id from the
# JWT payload claim; the signature is never verified on this path.
CODEX_KEY = ".".join([
    _b64url(b'{"alg":"none","typ":"JWT"}'),
    _b64url(json.dumps({"https://api.openai.com/auth": {"chatgpt_account_id": "acct-fixture"}, "exp": 4102444800}).encode()),
    _b64url(b"fixture"),
])

def _sse_data(events):
    return "".join(f"data: {json.dumps(e)}\n\n" for e in events)

def responses_events(text_marker=None, tool=False):
    """OpenAI Responses SSE (also azure/codex-responses on the wire)."""
    if tool:
        call = {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "read",
                "arguments": "", "status": "in_progress"}
        done_call = dict(call, arguments='{"path":"marker.txt"}', status="completed")
        usage = {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8}
        return _sse_data([
            {"type": "response.created", "response": {"id": "resp_1", "status": "in_progress"}},
            {"type": "response.output_item.added", "output_index": 0, "item": call},
            {"type": "response.function_call_arguments.delta", "output_index": 0, "item_id": "fc_1", "delta": '{"path":"marker.txt"}'},
            {"type": "response.output_item.done", "output_index": 0, "item": done_call},
            {"type": "response.completed", "response": {"id": "resp_1", "status": "completed", "output": [done_call], "usage": usage}},
        ])
    item = {"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": text_marker, "annotations": []}]}
    usage = {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}
    return _sse_data([
        {"type": "response.created", "response": {"id": "resp_2", "status": "in_progress"}},
        {"type": "response.output_item.added", "output_index": 0,
         "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}},
        {"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "item_id": "msg_1", "delta": text_marker},
        {"type": "response.output_item.done", "output_index": 0, "item": item},
        {"type": "response.completed", "response": {"id": "resp_2", "status": "completed", "output": [item], "usage": usage}},
    ])

def bedrock_frame(payload_obj, event_type=None, exception_type=None, message_type="event"):
    """One Amazon Event Stream frame with valid prelude/message CRC32s."""
    headers = b""
    def header(name, value):
        n, v = name.encode(), value.encode()
        return bytes([len(n)]) + n + bytes([7]) + len(v).to_bytes(2, "big") + v
    headers += header(":message-type", message_type)
    if event_type: headers += header(":event-type", event_type)
    if exception_type: headers += header(":exception-type", exception_type)
    payload = json.dumps(payload_obj).encode()
    prelude = (12 + len(headers) + len(payload) + 4).to_bytes(4, "big") + len(headers).to_bytes(4, "big")
    prelude += (zlib.crc32(prelude) & 0xFFFFFFFF).to_bytes(4, "big")
    frame = prelude + headers + payload
    return frame + (zlib.crc32(frame) & 0xFFFFFFFF).to_bytes(4, "big")

def bedrock_body(body):
    if "toolResult" in json.dumps(body):
        frames = [
            ("messageStart", {"role": "assistant"}),
            ("contentBlockDelta", {"contentBlockIndex": 0, "delta": {"text": MARKER}}),
            ("contentBlockStop", {"contentBlockIndex": 0}),
            ("messageStop", {"stopReason": "end_turn"}),
            ("metadata", {"usage": {"inputTokens": 5, "outputTokens": 2, "totalTokens": 7}}),
        ]
    else:
        frames = [
            ("messageStart", {"role": "assistant"}),
            ("contentBlockStart", {"contentBlockIndex": 0, "start": {"toolUse": {"toolUseId": "toolu_1", "name": "read"}}}),
            ("contentBlockDelta", {"contentBlockIndex": 0, "delta": {"toolUse": {"input": '{"path": "marker.txt"}'}}}),
            ("contentBlockStop", {"contentBlockIndex": 0}),
            ("messageStop", {"stopReason": "tool_use"}),
            ("metadata", {"usage": {"inputTokens": 5, "outputTokens": 3, "totalTokens": 8}}),
        ]
    return b"".join(bedrock_frame(payload, event_type=name) for name, payload in frames)

def pi_messages_body(body):
    usage = {"input": 5, "output": 3, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 8}
    if "toolResult" in json.dumps(body):
        events = [
            {"type": "start"},
            {"type": "text_start", "contentIndex": 0},
            {"type": "text_delta", "contentIndex": 0, "delta": MARKER},
            {"type": "text_end", "contentIndex": 0, "content": MARKER},
            {"type": "done", "reason": "stop", "usage": usage},
        ]
    else:
        events = [
            {"type": "start"},
            {"type": "toolcall_start", "contentIndex": 0, "id": "toolu_1", "toolName": "read"},
            {"type": "toolcall_delta", "contentIndex": 0, "delta": '{"path":"marker.txt"}'},
            {"type": "toolcall_end", "contentIndex": 0,
             "toolCall": {"type": "toolCall", "id": "toolu_1", "name": "read", "arguments": {"path": "marker.txt"}}},
            {"type": "done", "reason": "toolUse", "usage": usage},
        ]
    return _sse_data(events)

def error_payload(api, status, message):
    if api == "anthropic-messages":
        kind = "overloaded_error" if status >= 500 else "invalid_request_error"
        return {"type": "error", "error": {"type": kind, "message": message}}
    if api in ("google-generative-ai", "google-vertex"):
        return {"error": {"code": status, "message": message, "status": "UNAVAILABLE" if status >= 500 else "INVALID_ARGUMENT"}}
    if api == "bedrock-converse-stream":
        return {"message": message}
    return {"error": {"message": message, "code": status}}

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def route_api(self):
        """Map request path/headers to an advertised API (most specific first)."""
        parts = urlsplit(self.path)
        path, query = parts.path, parts.query
        if "/converse-stream" in path: return "bedrock-converse-stream"
        if path.endswith("/codex/responses"): return "openai-codex-responses"
        if ":streamGenerateContent" in path:
            return "google-vertex" if "/vertex" in path else "google-generative-ai"
        if path.endswith("/v1/chat/completions"): return "mistral-conversations"
        if path.endswith("/chat/completions"): return "openai-completions"
        if path.endswith("/v1/messages"): return "anthropic-messages"
        if path.endswith("/messages"): return "pi-messages"
        if path.endswith("/responses"):
            # Azure SDK clients send an `api-key` header (Pi) and/or an
            # api-version query (Rust); OpenAI Responses sends neither.
            if self.headers.get("api-key") or "api-version" in query:
                return "azure-openai-responses"
            return "openai-responses"
        return None
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(n)
        if self.headers.get("Content-Encoding", "").lower() == "zstd":
            try:
                from compression.zstd import decompress
            except ImportError:  # Python before 3.14
                data = subprocess.run(["zstd", "-dc"], input=data,
                                      capture_output=True, check=True).stdout
            else:
                data = decompress(data)
        body = json.loads(data or b"{}")
        api = self.route_api()
        if api is None:
            self.send_error(404)
            return
        text = json.dumps(body)
        scenario = next((s for s in SCENARIOS if s in text), "happy")
        with LOCK:
            REQUESTS.append((api, body))
            COUNTS[(api, scenario)] = COUNTS.get((api, scenario), 0) + 1
            count = COUNTS[(api, scenario)]
        content_type = "application/vnd.amazon.eventstream" if api == "bedrock-converse-stream" else "text/event-stream"
        if scenario == "slowstream":
            self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.end_headers()
            try:
                self.wfile.write(partial_body(api))
                self.wfile.flush()
                SLOW_RELEASE.wait(timeout=20)
                self.wfile.write(text_body(api, body).encode())
                self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError, OSError):
                pass
            return
        if scenario in ("retryonce", "always503", "perm400"):
            failing = scenario == "always503" or (scenario == "retryonce" and count == 1) or scenario == "perm400"
            if failing:
                status = 400 if scenario == "perm400" else 503
                message = "insufficient_quota: billing quota exceeded" if status == 400 else "503 service unavailable"
                data = json.dumps(error_payload(api, status, message)).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                if api == "bedrock-converse-stream":
                    kind = "ServiceUnavailableException" if status >= 500 else "ValidationException"
                    self.send_header("x-amzn-errortype", kind)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
                return
            data = text_body(api, body).encode()
        else:
            data = happy_body(api, body)
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

# (provider, api, baseUrl path suffix, apiKey). The vertex suffix keeps its
# :streamGenerateContent path distinct from google-generative-ai.
APIS = [
    ("local-oai", "openai-completions", "", "fixture"),
    ("local-ant", "anthropic-messages", "", "fixture"),
    ("local-gem", "google-generative-ai", "", "fixture"),
    ("local-resp", "openai-responses", "", "fixture"),
    ("local-azure", "azure-openai-responses", "", "fixture"),
    ("local-codex", "openai-codex-responses", "", CODEX_KEY),
    ("local-mistral", "mistral-conversations", "", "fixture"),
    ("local-vertex", "google-vertex", "/vertex", "fixture"),
    ("local-bedrock", "bedrock-converse-stream", "", "fixture"),
    ("local-pi", "pi-messages", "", "fixture"),
]
# Bedrock excluded: Pi's AWS SDK retries transport failures internally,
# so request counts cannot isolate the agent-level retry policy.
RPC_APIS = [entry for entry in APIS if entry[1] != "bedrock-converse-stream"]

FIXTURE_ENV = {
    "AWS_ACCESS_KEY_ID": "fixture", "AWS_SECRET_ACCESS_KEY": "fixture",
    "AWS_REGION": "us-east-1", "AWS_DEFAULT_REGION": "us-east-1",
    "AWS_BEDROCK_FORCE_HTTP1": "1",  # ThreadingHTTPServer serves HTTP/1.x.
}

def models_json(port):
    return {"providers": {p: {"api": a, "baseUrl": f"http://127.0.0.1:{port}{suffix}",
                              "apiKey": key, "models": [{"id": "m"}]} for p, a, suffix, key in APIS}}

def run_cli(exe, agent_dir, work, provider, model, extra):
    env = dict(PATH=os.environ["PATH"], PI_CODING_AGENT_DIR=agent_dir,
               PI_CODING_AGENT_SESSION_DIR=os.path.join(agent_dir, "sessions"), HOME=agent_dir,
               PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1", **FIXTURE_ENV)
    cmd = [exe, "--mode", "json", "--no-extensions", "--no-skills", "--no-context-files",
           "--provider", provider, "--model", model] + extra
    p = subprocess.run(cmd, cwd=work, env=env, capture_output=True, text=True, timeout=20)
    events = [json.loads(line) for line in p.stdout.splitlines()]
    return p.returncode, events, p.stderr

def normalize(events):
    out = []
    for e in events:
        t = e.get("type")
        if t == "tool_execution_start": out.append(f"tool_start:{e.get('toolName')}")
        elif t == "message_update": out.append("update")
        elif t in ("session", "agent_start", "turn_start", "message_start", "message_end", "turn_end", "agent_end"): out.append(t)
    texts = []
    for e in events:
        if e.get("type") == "agent_end":
            for m in e.get("messages", []):
                if m.get("role") == "assistant":
                    texts.append("".join(b.get("text", "") for b in m.get("content", []) if isinstance(b, dict)))
    return out, texts

RETRY_SETTINGS = {"retry": {"enabled": True, "maxRetries": 2, "baseDelayMs": 1, "maxAgentDelayMs": 60000, "provider": {"maxRetries": 0}}}

class Rpc:
    """Minimal RPC client: collects every frame, answers by command id."""
    def __init__(self, exe, agent, work, provider):
        env = dict(PATH=os.environ["PATH"], PI_CODING_AGENT_DIR=agent,
                   PI_CODING_AGENT_SESSION_DIR=os.path.join(agent, "sessions"), HOME=agent,
                   PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1", **FIXTURE_ENV)
        self.proc = subprocess.Popen([exe, "--mode", "rpc", "--no-extensions", "--no-skills",
                                      "--no-context-files", "--provider", provider, "--model", "m"],
                                     cwd=work, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.PIPE, text=True)
        self.frames = queue.Queue()
        self.events = []
        self.thread = threading.Thread(target=self._read, daemon=True)
        self.thread.start()
    def _read(self):
        try:
            for line in self.proc.stdout:
                try: self.frames.put(json.loads(line))
                except ValueError: pass
        finally: self.frames.put(None)
    def send(self, obj): self.proc.stdin.write(json.dumps(obj) + "\n"); self.proc.stdin.flush()
    def wait_for(self, pred, what, timeout=25):
        deadline = time.time() + timeout
        for frame in self.events:
            if pred(frame): return frame
        while time.time() < deadline:
            frame = self.frames.get(timeout=max(1, deadline - time.time()))
            if frame is None: raise RuntimeError(f"RPC exited waiting for {what}: {self.events[-5:]}")
            self.events.append(frame)
            if pred(frame): return frame
        raise RuntimeError(f"timeout waiting for {what}: {[e.get('type') for e in self.events]}")
    def command(self, obj, timeout=25):
        self.send(obj)
        return self.wait_for(lambda f: f.get("id") == obj.get("id") and f.get("type") == "response", obj.get("type", "?"), timeout)
    def settled(self, timeout=25): return self.wait_for(lambda f: f.get("type") == "agent_settled", "agent_settled", timeout)
    def close(self):
        try:
            if self.proc.poll() is None:
                self.proc.stdin.close(); self.proc.wait(timeout=10)
        except Exception:
            self.proc.kill()
        return self.proc.returncode, self.proc.stderr.read() if self.proc.stderr else ""

def assistants(events):
    out = []
    for e in events:
        if e.get("type") == "agent_end":
            for m in e.get("messages", []):
                if m.get("role") == "assistant":
                    out.append(("".join(b.get("text", "") for b in m.get("content", []) if isinstance(b, dict)),
                                m.get("stopReason"), m.get("errorMessage") or ""))
    return out

def retry_summary(events, request_count):
    return {
        "requests": request_count,
        "starts": [(e.get("attempt"), e.get("maxAttempts"), e.get("delayMs")) for e in events if e.get("type") == "auto_retry_start"],
        "ends": [(e.get("success"), e.get("attempt")) for e in events if e.get("type") == "auto_retry_end"],
        "final_errors": [e.get("finalError", "") for e in events if e.get("type") == "auto_retry_end"],
        "will_retry": [e.get("willRetry") for e in events if e.get("type") == "agent_end"],
        "assistants": [(t, s, ("503" in err), ("insufficient_quota" in err)) for t, s, err in assistants(events)],
        "settled": any(e.get("type") == "agent_settled" for e in events),
    }

def run_rpc_scenario(exe, base_models, provider, api, scenario, failures):
    """Run one RPC scenario for one CLI; return its retry_summary."""
    with tempfile.TemporaryDirectory(prefix=f"dp-rpc-{scenario}-") as root:
        agent = os.path.join(root, "agent"); work = os.path.join(root, "work")
        os.makedirs(agent); os.makedirs(work)
        open(os.path.join(agent, "models.json"), "w").write(json.dumps(base_models))
        settings = json.loads(json.dumps(RETRY_SETTINGS))
        if scenario == "provider_retry":
            settings["retry"].update(enabled=False, provider={"maxRetries": 1, "maxRetryDelayMs": 4000})
        if scenario == "abort_retry": settings["retry"]["baseDelayMs"] = 60000
        open(os.path.join(agent, "settings.json"), "w").write(json.dumps(settings))
        with LOCK: COUNTS.clear(); before = len(REQUESTS)
        SLOW_RELEASE.clear()
        prompt_word = {"abort_stream": "slowstream", "abort_retry": "always503", "provider_retry": "retryonce"}.get(scenario, scenario)
        rpc = Rpc(exe, agent, work, provider)
        try:
            # Prompt response is only a preflight ack; do not block on it or
            # the abort below could never be sent while streaming/retrying.
            rpc.send({"type": "prompt", "id": "p1", "message": f"{prompt_word} please reply"})
            if scenario == "abort_stream":
                rpc.wait_for(lambda f: f.get("type") == "message_update"
                             and (f.get("assistantMessageEvent") or {}).get("delta") == "partial-",
                             "delivery of partial text")
                rpc.command({"type": "abort", "id": "a1"})
            elif scenario == "abort_retry":
                rpc.wait_for(lambda f: f.get("type") == "auto_retry_start", "auto_retry_start")
                rpc.command({"type": "abort_retry", "id": "a1"})
            rpc.settled()
            state = rpc.command({"type": "get_state", "id": "gs"})
            streaming = (state.get("data") or {}).get("isStreaming")
        finally:
            SLOW_RELEASE.set()
            rc, stderr = rpc.close()
        with LOCK: count = len([1 for a, _ in REQUESTS[before:] if a == api])
        summary = retry_summary(rpc.events, count)
        summary["streaming_after"] = streaming
        summary["rc"] = rc
        if rc != 0 or stderr.strip(): failures.append(f"{exe} {api}/{scenario} rpc exit rc={rc} stderr={stderr[:200]!r}")
        if not summary["settled"]: failures.append(f"{api}/{scenario} never settled")
        if streaming is not False: failures.append(f"{api}/{scenario} isStreaming after settle={streaming!r}")
        print(f"[{api}] rpc {scenario}: requests={count} starts={summary['starts']} ends={summary['ends']} assistants={summary['assistants']}")
        return summary

# Expected agent-retry shapes (baseDelayMs=1, maxRetries=2 -> delays 1,2).
EXPECTED = {
    "retryonce": {"requests": 2, "starts": [(1, 2, 1)], "ends": [(True, 1)]},
    "always503": {"requests": 3, "starts": [(1, 2, 1), (2, 2, 2)], "ends": [(False, 2)]},
    "provider_retry": {"requests": 2, "starts": [], "ends": []},
    "perm400": {"requests": 1, "starts": [], "ends": []},
    "abort_stream": {"requests": 1, "starts": [], "ends": []},
    "abort_retry": {"requests": 1, "starts": [(1, 2, 60000)], "ends": [(False, 1)]},
}

def check_rpc_scenarios(pi, rust, base_models, failures):
    for provider, api, _suffix, _key in RPC_APIS:
        scenarios = ["retryonce", "always503", "perm400", "abort_stream", "abort_retry"]
        if api in ("anthropic-messages", "openai-completions", "openai-responses", "azure-openai-responses"):
            scenarios.append("provider_retry")
        for scenario in scenarios:
            got = {}
            for label, exe in [("pi", pi), ("rust", rust)]:
                try: got[label] = run_rpc_scenario(exe, base_models, provider, api, scenario, failures)
                except Exception as exc: failures.append(f"{api}/{scenario}/{label} raised {exc!r}"); got[label] = None
            if not all(got.values()): continue
            a, b = got["pi"], got["rust"]
            for key in ("requests", "starts", "ends", "will_retry", "assistants", "settled", "streaming_after"):
                if a[key] != b[key]: failures.append(f"{api}/{scenario} {key} differs pi={a[key]} rust={b[key]}")
            # Error text is compared by token, not exact wording (see assistants).
            if scenario == "abort_retry" and not all("Retry cancelled" in e for e in a["final_errors"] + b["final_errors"]):
                failures.append(f"{api}/abort_retry finalError pi={a['final_errors']} rust={b['final_errors']}")
            exp = EXPECTED[scenario]
            for key, want in exp.items():
                if a[key] != want: failures.append(f"{api}/{scenario} pi {key}={a[key]} expected {want}")
            if scenario in ("retryonce", "provider_retry") and (not a["assistants"] or a["assistants"][-1][0] != MARKER):
                failures.append(f"{api}/{scenario} final text pi={a['assistants']}")
            if scenario == "abort_stream" and (not a["assistants"] or a["assistants"][-1][1] != "aborted"):
                failures.append(f"{api}/abort_stream final stop pi={a['assistants']}")

def tool_names(api, request):
    if api == "bedrock-converse-stream":
        return [t.get("toolSpec", {}).get("name") for t in request.get("toolConfig", {}).get("tools", [])]
    if api == "pi-messages":
        return []  # gateway protocol carries no tool declarations
    tools = request.get("tools", [])
    if api in GOOGLE_APIS:
        tools = [tool for group in tools for tool in group.get("functionDeclarations", [])]
    return [tool.get("function", tool).get("name") for tool in tools]

def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pi, rust = map(os.path.abspath, sys.argv[1:])
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()
    failures = []
    models = models_json(port)
    for provider, api, _suffix, _key in APIS:
        summaries = {}
        for label, exe in [("pi", pi), ("rust", rust)]:
            with tempfile.TemporaryDirectory(prefix=f"dp-{label}-") as root:
                agent = os.path.join(root, "agent"); work = os.path.join(root, "work")
                os.makedirs(agent); os.makedirs(work)
                open(os.path.join(agent, "models.json"), "w").write(json.dumps(models))
                open(os.path.join(work, "marker.txt"), "w").write(MARKER)
                with LOCK: before = len(REQUESTS)
                rc1, ev1, err1 = run_cli(exe, agent, work, provider, "m", ["Use the read tool to read marker.txt. Reply with only the contents."])
                rc2, ev2, err2 = run_cli(exe, agent, work, provider, "m", ["--continue", "From our conversation, repeat the exact marker again. No tools."])
                with LOCK: reqs = [b for a, b in REQUESTS[before:] if a == api]
                seq1, txt1 = normalize(ev1); seq2, txt2 = normalize(ev2)
                summaries[label] = (seq1, txt1, txt2, reqs)
                reads = [event for event in ev1 if event.get("type") == "tool_execution_end"
                         and event.get("toolName") == "read" and event.get("isError") is False]
                ok = (rc1 == rc2 == 0 and txt1 and txt1[-1].strip() == MARKER and txt2
                      and MARKER in txt2[-1] and len(reads) == 1
                      and MARKER in json.dumps(reads[0]["result"]) and len(reqs) == 3
                      and all(MARKER in json.dumps(request) for request in reqs[1:]))
                print(f"[{api}] {label}: rc={rc1}/{rc2} text1={txt1[-1].strip() if txt1 else ''!r} text2_ok={bool(txt2 and MARKER in txt2[-1])} requests={len(reqs)} stderr={err1.strip()[:120]!r}")
                if not ok: failures.append(f"{api}/{label} scenario failed rc={rc1}/{rc2} texts={txt1}/{txt2} err={err1[:300]}")
        # compare shapes
        (s1, t1, t1b, r1), (s2, t2, t2b, r2) = summaries["pi"], summaries["rust"]
        core1 = [x for x in s1 if x != "update"]; core2 = [x for x in s2 if x != "update"]
        if core1 != core2: failures.append(f"{api} event-shape differs pi={core1} rust={core2}")
        if bool(r1) != bool(r2): failures.append(f"{api} request presence differs pi={len(r1)} rust={len(r2)}")
        elif r1 and r2:
            k1, k2 = sorted(r1[0].keys()), sorted(r2[0].keys())
            stream1, stream2 = r1[0].get("stream"), r2[0].get("stream")
            tools1, tools2 = tool_names(api, r1[0]), tool_names(api, r2[0])
            if k1 != k2 or stream1 != stream2 or tools1 != tools2 or (api != "pi-messages" and "read" not in tools1):
                failures.append(f"{api} request shape differs: {(k1, stream1, tools1)} vs {(k2, stream2, tools2)}")
            print(f"[{api}] request0 keys pi={k1} rust={k2} stream pi={stream1} rust={stream2} tools pi={tools1} rust={tools2}")
    check_rpc_scenarios(pi, rust, models, failures)
    server.shutdown()
    server.server_close()
    if failures:
        print("FAILURES:"); [print(" -", f) for f in failures]; sys.exit(1)
    print("ALL DIRECT-PROVIDER LOOPBACK SCENARIOS MATCH")

if __name__ == "__main__":
    main()

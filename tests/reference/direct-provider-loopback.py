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
import base64, hashlib, json, os, queue, struct, subprocess, sys, tempfile, threading, time, zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

MARKER = "lumen-68453"
REQUESTS = []  # (api, body)
SEEN = []  # request observations: api/path/query/headers/body/connection
LOCK = threading.Lock()
COUNTS = {}  # (api, scenario) -> request count, reset per CLI run
SLOW_RELEASE = threading.Event()
SCENARIOS = ("retryonce", "always503", "perm400", "slowstream")
WS_ATTEMPTS = 0
WS_CONNECTIONS = 0
WS_REFUSE = threading.Event()
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

def ws_frame(payload, opcode=1):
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

def ws_read(rfile):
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

def responses_event_list(text_marker=None, tool=False):
    """OpenAI Responses events (also azure/codex-responses on the wire)."""
    if tool:
        call = {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "read",
                "arguments": "", "status": "in_progress"}
        done_call = dict(call, arguments='{"path":"marker.txt"}', status="completed")
        usage = {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8}
        return [
            {"type": "response.created", "response": {"id": "resp_1", "status": "in_progress"}},
            {"type": "response.output_item.added", "output_index": 0, "item": call},
            {"type": "response.function_call_arguments.delta", "output_index": 0, "item_id": "fc_1", "delta": '{"path":"marker.txt"}'},
            {"type": "response.output_item.done", "output_index": 0, "item": done_call},
            {"type": "response.completed", "response": {"id": "resp_1", "status": "completed", "output": [done_call], "usage": usage}},
        ]
    item = {"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": text_marker, "annotations": []}]}
    usage = {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}
    return [
        {"type": "response.created", "response": {"id": "resp_2", "status": "in_progress"}},
        {"type": "response.output_item.added", "output_index": 0,
         "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}},
        {"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "item_id": "msg_1", "delta": text_marker},
        {"type": "response.output_item.done", "output_index": 0, "item": item},
        {"type": "response.completed", "response": {"id": "resp_2", "status": "completed", "output": [item], "usage": usage}},
    ]

def responses_events(text_marker=None, tool=False):
    return _sse_data(responses_event_list(text_marker=text_marker, tool=tool))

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
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def observe(self, api, body, connection=None, method="POST"):
        parts = urlsplit(self.path)
        headers = {k.lower(): v for k, v in self.headers.items()}
        with LOCK:
            REQUESTS.append((api, body))
            SEEN.append({"api": api, "path": parts.path, "query": parts.query,
                         "method": method, "headers": headers, "body": body,
                         "connection": connection,
                         "previous_response_id": body.get("previous_response_id"),
                         "input_items": len(body.get("input") or []) if isinstance(body.get("input"), list) else None})
    def do_GET(self):
        global WS_ATTEMPTS, WS_CONNECTIONS
        parts = urlsplit(self.path)
        if parts.path.endswith("/codex/responses") and self.headers.get("Upgrade", "").lower() == "websocket":
            with LOCK:
                WS_ATTEMPTS += 1
                WS_CONNECTIONS += 1
                connection = WS_CONNECTIONS
            if WS_REFUSE.is_set():
                data = b'{"error":{"message":"websocket unavailable"}}'
                self.send_response(503)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
                return
            self.handle_websocket(connection)
            return
        if parts.path.endswith("/codex/responses"):
            with LOCK:
                WS_ATTEMPTS += 1
        self.send_error(404)
    def handle_websocket(self, connection):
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
        self.connection.settimeout(60)
        pending = b""
        pending_opcode = None
        try:
            while True:
                frame = ws_read(self.rfile)
                if frame is None:
                    return
                fin, opcode, payload = frame
                if opcode == 8:
                    try:
                        self.wfile.write(ws_frame(payload, 8))
                        self.wfile.flush()
                    except OSError:
                        pass
                    return
                if opcode == 9:
                    self.wfile.write(ws_frame(payload, 10))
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
                frame_body = json.loads(message)
                frame_body.pop("type", None)
                text = json.dumps(frame_body)
                scenario = next((s for s in SCENARIOS if s in text), "happy")
                self.observe("openai-codex-responses", frame_body, connection, method="WS")
                with LOCK:
                    COUNTS[("openai-codex-responses", scenario)] = COUNTS.get(("openai-codex-responses", scenario), 0) + 1
                tool = "function_call_output" not in text
                for event in responses_event_list(text_marker=MARKER, tool=tool):
                    self.wfile.write(ws_frame(json.dumps(event)))
                    self.wfile.flush()
                    time.sleep(0.005)
        except (BrokenPipeError, ConnectionResetError, OSError, ValueError):
            return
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
        self.observe(api, body)
        with LOCK:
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

class Server(ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionResetError, BrokenPipeError)):
            return
        super().handle_error(request, client_address)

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

def run_cli(exe, agent_dir, work, provider, model, extra, env_extra=None):
    env = dict(PATH=os.environ["PATH"], PI_CODING_AGENT_DIR=agent_dir,
               PI_CODING_AGENT_SESSION_DIR=os.path.join(agent_dir, "sessions"), HOME=agent_dir,
               PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1", **FIXTURE_ENV)
    env.update(env_extra or {})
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
        if api == "openai-codex-responses":
            # Agent retry policy is observed over HTTP status responses; the
            # WebSocket wire path has its own scenarios below.
            settings["transport"] = "sse"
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

WS_TRANSPORTS = ("websocket", "websocket-cached", "sse")

def ws_diagnostics(events):
    out = []
    for e in events:
        if e.get("type") != "agent_end":
            continue
        for m in e.get("messages", []):
            if m.get("role") != "assistant":
                continue
            for d in m.get("diagnostics") or []:
                if d.get("type") == "provider_transport_failure":
                    details = d.get("details") or {}
                    out.append((details.get("configuredTransport"), details.get("fallbackTransport"),
                                details.get("phase"), details.get("eventsEmitted"),
                                isinstance(details.get("requestBytes"), int) and details.get("requestBytes") > 0))
    return out

def ws_headers(seen):
    out = []
    for r in seen:
        if r["method"] != "WS":
            continue
        h = r["headers"]
        out.append((h.get("openai-beta"), h.get("chatgpt-account-id"),
                    (h.get("authorization") or "").split(" ", 1)[0],
                    bool(h.get("session-id")), bool(h.get("x-client-request-id"))))
    return out

def run_ws_scenario(exe, base_models, transport, failures):
    with tempfile.TemporaryDirectory(prefix=f"dp-ws-{transport}-") as root:
        agent = os.path.join(root, "agent"); work = os.path.join(root, "work")
        os.makedirs(agent); os.makedirs(work)
        open(os.path.join(agent, "models.json"), "w").write(json.dumps(base_models))
        open(os.path.join(agent, "settings.json"), "w").write(json.dumps({"transport": transport}))
        open(os.path.join(work, "marker.txt"), "w").write(MARKER)
        with LOCK:
            before = len(SEEN); attempts0 = WS_ATTEMPTS; conns0 = WS_CONNECTIONS
        rc1, ev1, err1 = run_cli(exe, agent, work, "local-codex", "m", ["Use the read tool to read marker.txt. Reply with only the contents."])
        rc2, ev2, err2 = run_cli(exe, agent, work, "local-codex", "m", ["--continue", "From our conversation, repeat the exact marker again. No tools."])
        with LOCK:
            seen = [r for r in SEEN[before:] if r["api"] == "openai-codex-responses"]
            attempts = WS_ATTEMPTS - attempts0
            connections = WS_CONNECTIONS - conns0
        groups = []
        for r in seen:
            if r["connection"] is not None and r["connection"] not in groups:
                groups.append(r["connection"])
        reads = [e for e in ev1 if e.get("type") == "tool_execution_end"
                 and e.get("toolName") == "read" and e.get("isError") is False]
        summary = {
            "rc": (rc1, rc2),
            "attempts": attempts,
            "connections": connections,
            "requests": len(seen),
            "methods": [r["method"] for r in seen],
            "groups": [None if r["connection"] is None else groups.index(r["connection"]) for r in seen],
            "previous": [r["previous_response_id"] for r in seen],
            "delta_items": [r["input_items"] for r in seen],
            "texts": [[t for t in texts] for texts in (normalize(ev1)[1], normalize(ev2)[1])],
            "reads": len(reads),
            "headers": ws_headers(seen),
            "user_agents": [r["headers"].get("user-agent") for r in seen],
            "stderr": (err1 + err2).strip(),
        }
        if not (rc1 == rc2 == 0) or summary["stderr"]:
            failures.append(f"codex/{transport}/{os.path.basename(exe)} rc={rc1}/{rc2} stderr={summary['stderr'][:200]!r}")
        if summary["reads"] != 1 or MARKER not in summary["texts"][0][-1]:
            failures.append(f"codex/{transport}/{os.path.basename(exe)} turn1 texts={summary['texts'][0]} reads={summary['reads']}")
        if not summary["texts"][1] or MARKER not in summary["texts"][1][-1]:
            failures.append(f"codex/{transport}/{os.path.basename(exe)} turn2 texts={summary['texts'][1]}")
        return summary

def run_ws_fallback(exe, base_models, failures):
    with tempfile.TemporaryDirectory(prefix="dp-ws-fallback-") as root:
        agent = os.path.join(root, "agent"); work = os.path.join(root, "work")
        os.makedirs(agent); os.makedirs(work)
        open(os.path.join(agent, "models.json"), "w").write(json.dumps(base_models))
        open(os.path.join(agent, "settings.json"), "w").write(json.dumps({"transport": "websocket"}))
        open(os.path.join(work, "marker.txt"), "w").write(MARKER)
        with LOCK:
            before = len(SEEN); attempts0 = WS_ATTEMPTS
        WS_REFUSE.set()
        try:
            rc1, ev1, err1 = run_cli(exe, agent, work, "local-codex", "m", ["Use the read tool to read marker.txt. Reply with only the contents."])
        finally:
            WS_REFUSE.clear()
        with LOCK:
            seen = [r for r in SEEN[before:] if r["api"] == "openai-codex-responses"]
            attempts = WS_ATTEMPTS - attempts0
        reads = [e for e in ev1 if e.get("type") == "tool_execution_end"
                 and e.get("toolName") == "read" and e.get("isError") is False]
        summary = {
            "rc": rc1,
            "attempts": attempts,
            "methods": [r["method"] for r in seen],
            "requests": len(seen),
            "texts": normalize(ev1)[1],
            "reads": len(reads),
            "diagnostics": ws_diagnostics(ev1),
            "stderr": err1.strip(),
        }
        if rc1 != 0 or summary["stderr"]:
            failures.append(f"codex/fallback/{os.path.basename(exe)} rc={rc1} stderr={summary['stderr'][:200]!r}")
        return summary

def check_ws_scenarios(pi, rust, base_models, failures):
    for transport in WS_TRANSPORTS:
        got = {}
        for label, exe in [("pi", pi), ("rust", rust)]:
            try: got[label] = run_ws_scenario(exe, base_models, transport, failures)
            except Exception as exc: failures.append(f"codex/{transport}/{label} raised {exc!r}"); got[label] = None
        if not all(got.values()): continue
        a, b = got["pi"], got["rust"]
        for key in ("rc", "attempts", "connections", "requests", "methods", "groups", "previous", "texts", "reads", "headers", "user_agents"):
            if a[key] != b[key]: failures.append(f"codex/{transport} {key} differs pi={a[key]} rust={b[key]}")
        expected = {
            "sse": {"attempts": 0, "connections": 0, "requests": 3, "methods": ["POST"] * 3,
                    "groups": [None] * 3, "previous": [None] * 3, "headers": []},
            "websocket": {"attempts": 2, "connections": 2, "requests": 3, "methods": ["WS"] * 3,
                          "groups": [0, 0, 1], "previous": [None] * 3},
            "websocket-cached": {"attempts": 2, "connections": 2, "requests": 3, "methods": ["WS"] * 3,
                                 "groups": [0, 0, 1], "previous": [None, "resp_1", None]},
        }[transport]
        for key, want in expected.items():
            if a[key] != want: failures.append(f"codex/{transport} pi {key}={a[key]} expected {want}")
        if transport == "websocket-cached" and a["delta_items"][1] != 1:
            failures.append(f"codex/{transport} cached continuation input items={a['delta_items']} expected 1")
        if transport != "sse":
            if not all(h[0] == "responses_websockets=2026-02-06" and h[1] == "acct-fixture"
                       and h[2] == "Bearer" and h[3] and h[4] for h in a["headers"]):
                failures.append(f"codex/{transport} handshake headers={a['headers']}")
        print(f"[openai-codex-responses] ws {transport}: requests={a['requests']} attempts={a['attempts']} groups={a['groups']} previous={a['previous']}")
    got = {}
    for label, exe in [("pi", pi), ("rust", rust)]:
        try: got[label] = run_ws_fallback(exe, base_models, failures)
        except Exception as exc: failures.append(f"codex/fallback/{label} raised {exc!r}"); got[label] = None
    if all(got.values()):
        a, b = got["pi"], got["rust"]
        for key in ("rc", "attempts", "methods", "requests", "texts", "reads", "diagnostics"):
            if a[key] != b[key]: failures.append(f"codex/fallback {key} differs pi={a[key]} rust={b[key]}")
        if a["attempts"] != 1:
            failures.append(f"codex/fallback pi attempts={a['attempts']}")
        if a["requests"] != 2 or a["methods"] != ["POST", "POST"]:
            failures.append(f"codex/fallback pi requests={a['requests']} methods={a['methods']}")
        if a["reads"] != 1 or not a["texts"] or MARKER not in a["texts"][-1]:
            failures.append(f"codex/fallback pi texts={a['texts']} reads={a['reads']}")
        want = ("websocket", "sse", "before_message_stream_start", False, True)
        if a["diagnostics"] != [want]:
            failures.append(f"codex/fallback pi diagnostics={a['diagnostics']} expected {[want]}")
        print(f"[openai-codex-responses] ws fallback: requests={a['requests']} diagnostics={a['diagnostics']}")

AUTH_HEADERS = ("authorization", "x-api-key", "x-goog-api-key", "api-key", "chatgpt-account-id")
AUTH_EXPECT = {
    "openai-completions": {"authorization": "Bearer fixture"},
    "anthropic-messages": {"x-api-key": "fixture"},
    "google-generative-ai": {"x-goog-api-key": "fixture"},
    "openai-responses": {"authorization": "Bearer fixture"},
    "azure-openai-responses": {"api-key": "fixture"},
    "openai-codex-responses": {"authorization": f"Bearer {CODEX_KEY}", "chatgpt-account-id": "acct-fixture"},
    "mistral-conversations": {"authorization": "Bearer fixture"},
    "google-vertex": {"x-goog-api-key": "fixture"},
    "bedrock-converse-stream": {"authorization": "Bearer fixture"},
    "pi-messages": {"authorization": "Bearer fixture"},
}

def auth_shape(seen):
    return [{k: r["headers"][k] for k in AUTH_HEADERS if k in r["headers"]} for r in seen]

def run_azure_config(exe, base_models, failures):
    """Azure deployment map + api-version on the wire (custom loopback base)."""
    models = json.loads(json.dumps(base_models))
    base = models["providers"]["local-azure"]["baseUrl"]
    models["providers"]["local-azure"]["baseUrl"] = base + "/azure"
    env = {"AZURE_OPENAI_DEPLOYMENT_NAME_MAP": "m=fixture-deploy",
           "AZURE_OPENAI_API_VERSION": "2025-04-01-preview"}
    with tempfile.TemporaryDirectory(prefix="dp-azure-config-") as root:
        agent = os.path.join(root, "agent"); work = os.path.join(root, "work")
        os.makedirs(agent); os.makedirs(work)
        open(os.path.join(agent, "models.json"), "w").write(json.dumps(models))
        open(os.path.join(work, "marker.txt"), "w").write(MARKER)
        with LOCK: before = len(SEEN)
        rc, ev, err = run_cli(exe, agent, work, "local-azure", "m",
                              ["Use the read tool to read marker.txt. Reply with only the contents."],
                              env_extra=env)
        with LOCK: seen = [r for r in SEEN[before:] if r["api"] == "azure-openai-responses"]
        texts = normalize(ev)[1]
        if rc != 0 or err.strip():
            failures.append(f"azure/config/{os.path.basename(exe)} rc={rc} stderr={err[:200]!r}")
        if not texts or MARKER not in texts[-1]:
            failures.append(f"azure/config/{os.path.basename(exe)} texts={texts}")
        if not seen:
            failures.append(f"azure/config/{os.path.basename(exe)} made no azure requests")
        shape = [(r["path"], r["query"], r["headers"].get("api-key"),
                  "authorization" in r["headers"], r["body"].get("model")) for r in seen]
        want = [("/azure/responses", "api-version=2025-04-01-preview", "fixture", False,
                 "fixture-deploy")] * len(shape)
        if shape != want:
            failures.append(f"azure/config/{os.path.basename(exe)} shape={shape} expected={want}")
        return {"shape": shape, "texts": texts}

def run_bedrock_sigv4(exe, base_models, failures):
    """SigV4 path selected by AWS_BEDROCK_SKIP_AUTH (bearer is covered above)."""
    with tempfile.TemporaryDirectory(prefix="dp-bedrock-sigv4-") as root:
        agent = os.path.join(root, "agent"); work = os.path.join(root, "work")
        os.makedirs(agent); os.makedirs(work)
        open(os.path.join(agent, "models.json"), "w").write(json.dumps(base_models))
        open(os.path.join(work, "marker.txt"), "w").write(MARKER)
        with LOCK: before = len(SEEN)
        rc, ev, err = run_cli(exe, agent, work, "local-bedrock", "m",
                              ["Use the read tool to read marker.txt. Reply with only the contents."],
                              env_extra={"AWS_BEDROCK_SKIP_AUTH": "1"})
        with LOCK: seen = [r for r in SEEN[before:] if r["api"] == "bedrock-converse-stream"]
        texts = normalize(ev)[1]
        if rc != 0 or err.strip():
            failures.append(f"bedrock/sigv4/{os.path.basename(exe)} rc={rc} stderr={err[:200]!r}")
        if not texts or MARKER not in texts[-1]:
            failures.append(f"bedrock/sigv4/{os.path.basename(exe)} texts={texts}")
        if not seen:
            failures.append(f"bedrock/sigv4/{os.path.basename(exe)} made no bedrock requests")
        auth = []
        for r in seen:
            h = r["headers"]
            auth.append((h.get("authorization", ""), h.get("x-amz-date", "")))
        for authorization, date in auth:
            if not authorization.startswith("AWS4-HMAC-SHA256 Credential=") or "/us-east-1/bedrock/aws4_request" not in authorization:
                failures.append(f"bedrock/sigv4/{os.path.basename(exe)} authorization={authorization[:100]!r}")
            if not date:
                failures.append(f"bedrock/sigv4/{os.path.basename(exe)} missing x-amz-date")
        return {"auth": auth, "texts": texts}

def cache_requests(exe, models, env_retention):
    """Read cache keys, retention, and affinity from real registry streamSimple requests."""
    from pathlib import Path
    models = json.loads(json.dumps(models))
    providers = models["providers"]
    base = providers["local-oai"]["baseUrl"]
    session = {"sessionId": "affinity-fixture"}
    for name, suffix, compat in (
        ("cache-openai", "/api.openai.com", {}),
        ("cache-disabled", "", {"supportsLongCacheRetention": False}),
        ("cache-affinity", "", {"sendSessionAffinityHeaders": True}),
        ("cache-nosession", "/api.openai.com", {"sendSessionAffinityHeaders": True, "sessionAffinityFormat": "openai-nosession"}),
        ("cache-openrouter", "", {"sendSessionAffinityHeaders": True, "sessionAffinityFormat": "openrouter"}),
    ):
        providers[name] = {"api": "openai-completions", "apiKey": "fixture", "baseUrl": base + suffix,
                           "models": [{"id": "m", "compat": compat}]}
    for builtin in ("baseten", "fireworks", "openrouter"):
        providers[builtin] = {"baseUrl": base, "apiKey": "fixture"}
    providers["no-affinity"] = {"baseUrl": base + "/openrouter.ai", "api": "openai-completions",
                                "apiKey": "fixture", "models": [{"id": "m", "compat": {"sendSessionAffinityHeaders": False}}]}
    long_id = "x" * 67
    scenarios = [
        ("cache-openai", session),
        ("cache-openai", dict(session, cacheRetention="long")),
        ("cache-openai", {"sessionId": long_id}),
        ("cache-openai", dict(session, cacheRetention="none")),
        ("cache-disabled", dict(session, cacheRetention="long")),
        ("local-oai", {"cacheRetention": "long"}),
        ("cache-affinity", session),
        ("cache-nosession", session),
        ("cache-openrouter", session),
        ("cache-affinity", dict(session, cacheRetention="none")),
        ("cache-affinity", dict(session, headers={"session_id": "override-session",
                                                  "x-client-request-id": "override-request",
                                                  "x-session-affinity": "override-affinity"})),
        ("local-azure", {"sessionId": long_id}),
        ("local-azure", {"cacheRetention": "none", "sessionId": long_id}),
        ("local-codex", {"sessionId": long_id, "transport": "sse"}),
        ("local-resp", {"cacheRetention": "none", "sessionId": long_id}),
        ("cache-openai", dict(session, cacheRetention="short")),
        ("baseten/zai-org/GLM-5.2", session),
        ("fireworks/accounts/fireworks/models/glm-5p3", session),
        ("fireworks/accounts/fireworks/routers/glm-5p3-fast", session),
        ("openrouter/auto", session),
        ("no-affinity", session),
    ]
    ext = """
    import fs from "node:fs";
    export default function (pi) {
      pi.on("session_start", async (_event, ctx) => {
        const results = [];
        for (const [name, options] of CASES) {
          const [provider, ...parts] = name.split("/");
          const model = ctx.modelRegistry.find(provider, parts.join("/") || "m");
          if (!model || new URL(model.baseUrl).hostname !== "127.0.0.1") {
            throw new Error("Expected loopback model for " + name);
          }
          const context = {messages:[{role:"user", content:[{type:"text", text:"hi"}], timestamp:0}]};
          const headers = {...options.headers, "x-fixture-index": String(results.length)};
          const result = await ctx.modelRegistry.streamSimple(model, context, {...options, headers}).result();
          results.push([result.stopReason, result.errorMessage]);
        }
        fs.writeFileSync("results.json", JSON.stringify(results));
      });
    }
    """.replace("CASES", json.dumps(scenarios))
    with tempfile.TemporaryDirectory(prefix="pi-cache-") as tmp:
        root = Path(tmp)
        (root / "models.json").write_text(json.dumps(models))
        (root / "probe.ts").write_text(ext)
        env = {"HOME": tmp, "PATH": os.environ["PATH"], "PI_CODING_AGENT_DIR": tmp, "PI_OFFLINE": "1"}
        if env_retention:
            env["PI_CACHE_RETENTION"] = env_retention
        with LOCK:
            before = len(SEEN)
        result = subprocess.run([exe, "--mode", "rpc", "--no-session", "--provider", "local-oai",
                                 "--model", "m", "-e", "./probe.ts"], env=env, cwd=tmp,
                                input='{"type":"get_commands","id":"done"}\n', capture_output=True,
                                text=True, timeout=90, check=True)
        if not (root / "results.json").is_file():
            raise AssertionError(f"Registry cache probe did not finish: {result.stderr}")
        completed = json.loads((root / "results.json").read_text())
        assert len(completed) == len(scenarios) and all(
            stop in ("stop", "toolUse") for stop, _ in completed), completed
        with LOCK:
            requests = SEEN[before:]
    assert len(requests) == len(scenarios), (len(requests), len(scenarios))
    assert [r["headers"].get("x-fixture-index") for r in requests] == [str(i) for i in range(len(scenarios))]
    body_fields = ("session_id", "prompt_cache_key", "prompt_cache_retention", "prompt_cache_options")
    header_fields = ("session_id", "session-id", "x-session-id", "x-client-request-id", "x-session-affinity")
    return [(name, opts, {k: req["body"][k] for k in body_fields if k in req["body"]},
             {k: req["headers"][k] for k in header_fields if k in req["headers"]})
            for (name, opts), req in zip(scenarios, requests)]


def check_prompt_cache(pi, rust, models, failures):
    for retention in (None, "long"):
        reference = cache_requests(pi, models, retention)
        candidate = cache_requests(rust, models, retention)
        for expected, actual in zip(reference, candidate, strict=True):
            if expected != actual:
                failures.append(f"cache env={retention} case={expected[:2]} pi={expected[2:]} rust={actual[2:]}")
        print(f"[prompt cache] compared {len(reference)} wire requests with PI_CACHE_RETENTION={retention}")


def check_transport_config(pi, rust, base_models, failures):
    for name, run in (("azure", run_azure_config), ("bedrock-sigv4", run_bedrock_sigv4)):
        got = {}
        for label, exe in [("pi", pi), ("rust", rust)]:
            try: got[label] = run(exe, base_models, failures)
            except Exception as exc: failures.append(f"{name}/{label} raised {exc!r}"); got[label] = None
        if not all(got.values()): continue
        a, b = got["pi"], got["rust"]
        if name == "azure":
            if a["shape"] != b["shape"]:
                failures.append(f"azure/config shape differs pi={a['shape']} rust={b['shape']}")
            print(f"[azure-openai-responses] config: {a['shape']}")
        else:
            def scope(auth):
                out = []
                for authorization, _ in auth:
                    credential = authorization.split("Credential=", 1)[1].split(",", 1)[0]
                    parts = credential.split("/")
                    out.append(tuple(parts[1:]))
                return out
            pa, pb = scope(a["auth"]), scope(b["auth"])
            if pa != pb:
                failures.append(f"bedrock/sigv4 scope differs pi={pa} rust={pb}")
            print(f"[bedrock-converse-stream] sigv4: requests={len(a['auth'])} scope={pa}")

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
    server = Server(("127.0.0.1", 0), Handler)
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
                with LOCK:
                    reqs = [b for a, b in REQUESTS[before:] if a == api]
                    auth = auth_shape([r for r in SEEN[before:] if r["api"] == api])
                seq1, txt1 = normalize(ev1); seq2, txt2 = normalize(ev2)
                summaries[label] = (seq1, txt1, txt2, reqs, auth)
                reads = [event for event in ev1 if event.get("type") == "tool_execution_end"
                         and event.get("toolName") == "read" and event.get("isError") is False]
                ok = (rc1 == rc2 == 0 and txt1 and txt1[-1].strip() == MARKER and txt2
                      and MARKER in txt2[-1] and len(reads) == 1
                      and MARKER in json.dumps(reads[0]["result"]) and len(reqs) == 3
                      and all(MARKER in json.dumps(request) for request in reqs[1:]))
                print(f"[{api}] {label}: rc={rc1}/{rc2} text1={txt1[-1].strip() if txt1 else ''!r} text2_ok={bool(txt2 and MARKER in txt2[-1])} requests={len(reqs)} stderr={err1.strip()[:120]!r}")
                if not ok: failures.append(f"{api}/{label} scenario failed rc={rc1}/{rc2} texts={txt1}/{txt2} err={err1[:300]}")
        # compare shapes
        (s1, t1, t1b, r1, a1), (s2, t2, t2b, r2, a2) = summaries["pi"], summaries["rust"]
        core1 = [x for x in s1 if x != "update"]; core2 = [x for x in s2 if x != "update"]
        if core1 != core2: failures.append(f"{api} event-shape differs pi={core1} rust={core2}")
        if a1 != a2:
            failures.append(f"{api} auth headers differ pi={a1} rust={a2}")
        if not a1 or not all(item.get(k, "").startswith(v) if k == "authorization" else item.get(k) == v
                             for item in a1 for k, v in AUTH_EXPECT[api].items()):
            failures.append(f"{api} auth headers={a1} expected {AUTH_EXPECT[api]}")
        if bool(r1) != bool(r2): failures.append(f"{api} request presence differs pi={len(r1)} rust={len(r2)}")
        elif r1 and r2:
            k1, k2 = sorted(r1[0].keys()), sorted(r2[0].keys())
            stream1, stream2 = r1[0].get("stream"), r2[0].get("stream")
            tools1, tools2 = tool_names(api, r1[0]), tool_names(api, r2[0])
            if k1 != k2 or stream1 != stream2 or tools1 != tools2 or (api != "pi-messages" and "read" not in tools1):
                failures.append(f"{api} request shape differs: {(k1, stream1, tools1)} vs {(k2, stream2, tools2)}")
            print(f"[{api}] request0 keys pi={k1} rust={k2} stream pi={stream1} rust={stream2} tools pi={tools1} rust={tools2}")
    check_rpc_scenarios(pi, rust, models, failures)
    check_ws_scenarios(pi, rust, models, failures)
    check_transport_config(pi, rust, models, failures)
    check_prompt_cache(pi, rust, models, failures)
    server.shutdown()
    server.server_close()
    if failures:
        print("FAILURES:"); [print(" -", f) for f in failures]; sys.exit(1)
    print("ALL DIRECT-PROVIDER LOOPBACK SCENARIOS MATCH")

if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Loopback differential: Pi 1.0.0 vs Rust port on direct-provider wire shapes.

Usage: python3 direct-provider-loopback.py /path/to/pi /path/to/pi-port
Serves deterministic SSE for openai-completions, anthropic-messages and
google-generative-ai on 127.0.0.1, runs streaming + read-tool + resume
scenarios in both CLIs, and compares normalized events and request bodies.
"""
import json, os, subprocess, sys, tempfile, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

MARKER = "lumen-68453"
REQUESTS = []  # (api, body)
LOCK = threading.Lock()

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

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        body = json.loads(self.rfile.read(n) or b"{}")
        path = urlsplit(self.path).path
        if path.endswith("/chat/completions"): api, out = "openai-completions", chat_body(body)
        elif path.endswith("/messages"): api, out = "anthropic-messages", anthropic_body(body)
        elif ":streamGenerateContent" in path: api, out = "google-generative-ai", gemini_body(body)
        else:
            self.send_error(404)
            return
        with LOCK: REQUESTS.append((api, body))
        data = out.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

APIS = [("local-oai", "openai-completions"), ("local-ant", "anthropic-messages"), ("local-gem", "google-generative-ai")]

def run_cli(exe, agent_dir, work, provider, model, extra):
    env = dict(PATH=os.environ["PATH"], PI_CODING_AGENT_DIR=agent_dir,
               PI_CODING_AGENT_SESSION_DIR=os.path.join(agent_dir, "sessions"), HOME=agent_dir,
               PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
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

def tool_names(api, request):
    tools = request.get("tools", [])
    if api == "google-generative-ai":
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
    for provider, api in APIS:
        base = f"http://127.0.0.1:{port}"
        models = {"providers": {p: {"api": a, "baseUrl": base, "apiKey": "fixture", "models": [{"id": "m"}]} for p, a in APIS}}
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
            if k1 != k2 or stream1 != stream2 or tools1 != tools2 or "read" not in tools1:
                failures.append(f"{api} request shape differs: {(k1, stream1, tools1)} vs {(k2, stream2, tools2)}")
            print(f"[{api}] request0 keys pi={k1} rust={k2} stream pi={stream1} rust={stream2} tools pi={tools1} rust={tools2}")
    server.shutdown()
    server.server_close()
    if failures:
        print("FAILURES:"); [print(" -", f) for f in failures]; sys.exit(1)
    print("ALL DIRECT-PROVIDER LOOPBACK SCENARIOS MATCH")

if __name__ == "__main__":
    main()

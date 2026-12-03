#!/usr/bin/env python3
"""Deterministic local model server. The model ID selects the behaviour.

Speaks OpenAI chat completions, OpenAI Responses and Anthropic Messages (SSE).
A user message "CALL [[tool, args], ...]" makes the model call those tools; the
following request is answered with "RESULTS:" plus the tool outputs.
"""
import collections, json, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG = []
HITS = collections.Counter()


def text_of(content):
    if isinstance(content, str):
        return content
    return "".join(p.get("text", "") for p in content or [] if isinstance(p, dict))


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, status, body, headers=()):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        for k, v in headers:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def sse_start(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()

    def sse(self, obj, event=None):
        line = ("event: %s\n" % event if event else "") + "data: %s\n\n" % (obj if isinstance(obj, str) else json.dumps(obj))
        self.wfile.write(line.encode())
        self.wfile.flush()

    def do_POST(self):
        try:
            self.route()
        except (BrokenPipeError, ConnectionResetError):
            LOG.append({"disconnected": True, "t": time.time()})

    def route(self):
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        model = body.get("model", "")
        LOG.append({"path": self.path, "headers": {k.lower(): v for k, v in self.headers.items()}, "body": body, "t": time.time()})
        HITS[model] += 1
        n = HITS[model]
        route = self.path.split("?")[0]
        if route.endswith("/messages") and self.scripted_anthropic(body, model, n):
            return
        if route.endswith("/responses") and self.scripted_responses(body, model, n):
            return
        if route.endswith("/messages"):
            return self.anthropic(model)
        if route.endswith("/responses"):
            return self.responses_api(model)
        if model == "flaky" and n <= 2:
            return self.reply(500, {"error": {"message": "upstream overloaded", "type": "server_error"}})
        if model == "ratelimit" and n == 1:
            return self.reply(429, {"error": {"message": "Rate limit reached", "type": "rate_limit"}}, [("retry-after", "1")])
        if model == "quota":
            return self.reply(429, {"error": {"message": "You exceeded your current quota: insufficient_quota", "code": "insufficient_quota"}})
        if model == "alwaysfail":
            return self.reply(503, {"error": {"message": "service unavailable"}})
        msgs = body.get("messages", [])
        everything = json.dumps(msgs)
        if model == "overflow" and "OVERFLOW-NOW" in text_of(msgs[-1].get("content")) and not HITS["overflowed"]:
            HITS["overflowed"] += 1
            return self.reply(400, {"error": {"message": "This model's maximum context length is 1000 tokens. context_length_exceeded", "code": "context_length_exceeded"}})
        self.sse_start()

        def chunk(delta, finish=None, usage=None):
            c = {"id": "x", "object": "chat.completion.chunk", "model": model,
                 "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
            if usage:
                c["usage"] = usage
            self.sse(c)

        def done(finish="stop", prompt=100):
            chunk({}, finish, {"prompt_tokens": prompt, "completion_tokens": 10, "total_tokens": prompt + 10})
            self.sse("[DONE]")

        if model == "stall":
            time.sleep(12)
            return
        if model == "garbage":
            self.sse("{this is not json")
            return
        if model == "cutoff":
            chunk({"content": "partial answer"})
            return
        if model == "slow":
            for i in range(100):
                chunk({"content": "word%d " % i})
                time.sleep(0.2)
            return done()
        if model == "trunc" and msgs[-1]["role"] != "tool":
            chunk({"tool_calls": [{"index": 0, "id": "t1", "type": "function", "function": {"name": "write", "arguments": '{"path":"trunc.txt","content":"hal'}}]})
            return done("length")
        if model == "think":
            chunk({"reasoning_content": "SECRET-REASONING"})
            chunk({"content": "VISIBLE-ANSWER"})
            return done()
        if model == "evil":
            chunk({"content": "safe \x1b]0;PWNED-TITLE\x07 \x1b]52;c;UFdORUQ=\x07 \x1b[2J\x1b[31mAFTER-ESCAPES"})
            return done()
        last = msgs[-1]
        user = text_of(last.get("content"))
        if last["role"] == "tool" or (last["role"] == "user" and len(msgs) > 1 and msgs[-2]["role"] == "tool"):
            outs = [text_of(m.get("content")) for m in msgs if m["role"] == "tool"]
            chunk({"content": "RESULTS:" + "\n---\n".join(outs)[:4000]})
            return done()
        if last["role"] == "user" and user.startswith("RAW "):
            # Tool calls with argument strings sent exactly as given.
            calls = json.loads(user[4:])
            chunk({"tool_calls": [{"index": i, "id": "raw_%d_%d" % (n, i), "type": "function",
                   "function": {"name": name, "arguments": text}} for i, (name, text) in enumerate(calls)]})
            return done("tool_calls")
        if last["role"] == "user" and user.startswith("SSE "):
            # The reply's SSE data lines, verbatim; strings are sent unencoded.
            for item in json.loads(user[4:]):
                self.sse(item)
            return
        if last["role"] == "user" and user.startswith("CALL "):
            calls = json.loads(user[5:])
            chunk({"tool_calls": [{"index": i, "id": "call_%d_%d" % (n, i), "type": "function",
                   "function": {"name": name, "arguments": json.dumps(args)}} for i, (name, args) in enumerate(calls)]})
            return done("tool_calls")
        if "context summarization" in everything.lower() or "<conversation>" in everything:
            chunk({"content": "## Goal\nMOCK-SUMMARY"})
            return done()
        chunk({"content": "ECHO:" + user[-1500:]})
        return done(prompt=195000 if model == "big" and "GROW" in user else 100)

    def scripted_anthropic(self, body, model, n):
        """CALL / EVENTS prompts for the Messages API. False for anything else."""
        last = body.get("messages", [{}])[-1]
        blocks = last.get("content")
        blocks = [{"type": "text", "text": blocks}] if isinstance(blocks, str) else blocks or []
        results = [b for b in blocks if b.get("type") == "tool_result"]
        user = "".join(b.get("text", "") for b in blocks if b.get("type") == "text")
        if not (results or user.startswith(("CALL ", "EVENTS "))):
            return False
        self.sse_start()
        if user.startswith("EVENTS "):
            for name, data in json.loads(user[7:]):
                self.sse(data, name)
            return True
        e = lambda t, **kw: self.sse(dict(type=t, **kw), t)
        e("message_start", message={"id": "m%d" % n, "type": "message", "role": "assistant", "model": model,
                                    "content": [], "usage": {"input_tokens": 5, "output_tokens": 0}})
        if results:
            e("content_block_start", index=0, content_block={"type": "text", "text": ""})
            e("content_block_delta", index=0, delta={"type": "text_delta", "text": "RESULTS-SEEN"})
            e("content_block_stop", index=0)
            e("message_delta", delta={"stop_reason": "end_turn"}, usage={"output_tokens": 3})
        else:
            for i, (name, args) in enumerate(json.loads(user[5:])):
                e("content_block_start", index=i, content_block={"type": "tool_use", "id": "toolu_%d_%d" % (n, i), "name": name, "input": {}})
                e("content_block_delta", index=i, delta={"type": "input_json_delta", "partial_json": json.dumps(args)})
                e("content_block_stop", index=i)
            e("message_delta", delta={"stop_reason": "tool_use"}, usage={"output_tokens": 3})
        e("message_stop")
        return True

    def scripted_responses(self, body, model, n):
        """CALL / EVENTS prompts for the Responses API. False for anything else."""
        items = body.get("input") or [{}]
        last = items[-1]
        content = last.get("content")
        user = content if isinstance(content, str) else "".join(p.get("text", "") for p in content or [])
        result = last.get("type") == "function_call_output"
        if not (result or user.startswith(("CALL ", "EVENTS "))):
            return False
        self.sse_start()
        if user.startswith("EVENTS "):
            for name, data in json.loads(user[7:]):
                self.sse(data, name)
            return True
        e = lambda t, **kw: self.sse(dict(type=t, **kw), t)
        e("response.created", response={"id": "resp_%d" % n})
        output = []
        if result:
            part = {"type": "output_text", "text": "RESULTS-SEEN", "annotations": []}
            item = {"type": "message", "id": "msg_%d" % n, "role": "assistant", "status": "completed", "content": [part]}
            e("response.output_item.added", output_index=0, item=dict(item, status="in_progress", content=[]))
            e("response.content_part.added", output_index=0, content_index=0, item_id=item["id"], part=dict(part, text=""))
            e("response.output_text.delta", output_index=0, content_index=0, item_id=item["id"], delta="RESULTS-SEEN")
            e("response.output_item.done", output_index=0, item=item)
        else:
            for i, (name, args) in enumerate(json.loads(user[5:])):
                item = {"type": "function_call", "id": "fc_%d_%d" % (n, i), "call_id": "call_%d_%d" % (n, i),
                        "name": name, "arguments": json.dumps(args), "status": "completed"}
                e("response.output_item.added", output_index=i, item=dict(item, arguments="", status="in_progress"))
                e("response.function_call_arguments.delta", output_index=i, item_id=item["id"], delta=item["arguments"])
                e("response.function_call_arguments.done", output_index=i, item_id=item["id"], arguments=item["arguments"])
                e("response.output_item.done", output_index=i, item=item)
        e("response.completed", response={"id": "resp_%d" % n, "status": "completed",
          "usage": {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8, "input_tokens_details": {"cached_tokens": 0}}})
        return True

    def anthropic(self, model):
        self.sse_start()
        e = lambda t, **kw: self.sse(dict(type=t, **kw), t)
        e("message_start", message={"id": "m", "type": "message", "role": "assistant", "model": model, "content": [],
                                    "usage": {"input_tokens": 5, "output_tokens": 0}})
        e("content_block_start", index=0, content_block={"type": "text", "text": ""})
        e("content_block_delta", index=0, delta={"type": "text_delta", "text": "ANTHROPIC-OK"})
        e("content_block_stop", index=0)
        e("message_delta", delta={"stop_reason": "end_turn"}, usage={"output_tokens": 3})
        e("message_stop")

    def responses_api(self, model):
        self.sse_start()
        e = lambda t, **kw: self.sse(dict(type=t, **kw), t)
        item = {"type": "message", "id": "msg_1", "role": "assistant", "status": "in_progress", "content": []}
        e("response.created", response={"id": "r"})
        e("response.output_item.added", output_index=0, item=item)
        e("response.content_part.added", output_index=0, content_index=0, item_id="msg_1", part={"type": "output_text", "text": "", "annotations": []})
        e("response.output_text.delta", output_index=0, content_index=0, item_id="msg_1", delta="RESPONSES-OK")
        part = {"type": "output_text", "text": "RESPONSES-OK", "annotations": []}
        e("response.output_item.done", output_index=0, item=dict(item, status="completed", content=[part]))
        e("response.completed", response={"id": "r", "status": "completed",
          "usage": {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8, "input_tokens_details": {"cached_tokens": 0}}})


def start():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1]

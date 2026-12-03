"""Round 6: request shape, streams and tool replay across three provider APIs."""
CASES = []
APIS = {"completions": "openai-completions", "anthropic": "anthropic-messages", "responses": "openai-responses"}
T = ("-t", "read,bash,edit,write")
CALL = [["bash", {"command": "echo one"}], ["read", {"path": "f"}]]
PNG = bytes.fromhex("89504e470d0a1a0a0000000d4948445200000001000000010806000000 1f15c4890000000d49444154789c63f8cfc0f01f0005000 1ff56c7b4 0000000049454e44ae426082".replace(" ", ""))


def add(name, api, **kw):
    kw.setdefault("files", {"f": "file-body\n"})
    CASES.append(Case(f"api_{api}_{name}", api=APIS[api], **kw))


for api in APIS:
    add("params", api, prompt="hello", params=True, args=T)
    add("params_reasoning", api, prompt="hello", params=True, args=T + ("--thinking", "high"),
        model={"reasoning": True})
    add("params_reasoning_off", api, prompt="hello", params=True, args=T + ("--thinking", "off"),
        model={"reasoning": True})
    add("params_no_tools", api, prompt="hello", params=True, args=("--no-tools",))
    add("params_small_window", api, prompt="hello " * 400, params=True, args=("--no-tools",),
        model={"contextWindow": 6000, "maxTokens": 5000})
    add("params_headers", api, prompt="hello", params=True, args=("--no-tools",),
        provider={"headers": {"X-Custom": "one"}, "authHeader": True})
    add("params_long_cache", api, prompt="hello", params=True, args=("--no-tools",),
        env={"PI_CACHE_RETENTION": "long"})
    add("tool_roundtrip", api, calls=CALL, args=T)
    add("tool_error", api, calls=[["read", {"path": "missing"}]], args=T)
    add("tool_empty_output", api, calls=[["bash", {"command": "true"}]], args=T)
    add("tool_image_vision", api, calls=[["read", {"path": "p.png"}]], args=T, files={"p.png": PNG},
        model={"input": ["text", "image"]})
    add("image_attachment", api, prompt="look", args=("@p.png",), files={"p.png": PNG},
        model={"input": ["text", "image"]})
    add("odd_tool_text", api, calls=[["bash", {"command": "printf 'a\\0b \\342\\200\\250 end'"}]], args=T)
    add("empty_prompt_file", api, prompt="", args=("@e",), files={"e": ""})


def ev(type, **kw):
    return [type, dict(type=type, **kw)]


START = ev("message_start", message={"id": "m", "type": "message", "role": "assistant", "model": "echo", "content": [],
                                     "usage": {"input_tokens": 5, "output_tokens": 0}})
TEXT = [ev("content_block_start", index=0, content_block={"type": "text", "text": ""}),
        ev("content_block_delta", index=0, delta={"type": "text_delta", "text": "hi"}),
        ev("content_block_stop", index=0)]
STOP = [ev("message_delta", delta={"stop_reason": "end_turn"}, usage={"output_tokens": 2}), ev("message_stop")]


def anth(name, *events, **kw):
    add("stream_" + name, "anthropic", prompt="EVENTS " + __import__("json").dumps(list(events)), **kw)


anth("plain", START, *TEXT, *STOP)
anth("no_message_stop", START, *TEXT, STOP[0])
anth("no_stop_reason", START, *TEXT, ev("message_stop"))
anth("truncated", START, TEXT[0], TEXT[1])
anth("empty")
anth("ping", START, ev("ping"), *TEXT, ev("ping"), *STOP)
anth("unknown_event", START, ev("hologram", data=1), *TEXT, *STOP)
anth("error_overloaded", START, ev("error", error={"type": "overloaded_error", "message": "Overloaded"}))
anth("error_midtext", START, TEXT[0], TEXT[1], ev("error", error={"type": "api_error", "message": "mid"}))
anth("delta_without_start", START, TEXT[1], *STOP)
anth("no_message_start", *TEXT, *STOP)
anth("sparse_index", START, ev("content_block_start", index=7, content_block={"type": "text", "text": "seed"}),
     ev("content_block_delta", index=7, delta={"type": "text_delta", "text": "+more"}), ev("content_block_stop", index=7), *STOP)
anth("thinking", START, ev("content_block_start", index=0, content_block={"type": "thinking", "thinking": ""}),
     ev("content_block_delta", index=0, delta={"type": "thinking_delta", "thinking": "T"}),
     ev("content_block_delta", index=0, delta={"type": "signature_delta", "signature": "SIG"}),
     ev("content_block_stop", index=0), *STOP)
anth("redacted_thinking", START, ev("content_block_start", index=0, content_block={"type": "redacted_thinking", "data": "R"}),
     ev("content_block_stop", index=0), *STOP)
for reason in ("max_tokens", "stop_sequence", "pause_turn", "refusal", "tool_use", "model_context_window_exceeded", "mystery"):
    anth("reason_" + reason, START, *TEXT, ev("message_delta", delta={"stop_reason": reason}, usage={"output_tokens": 2}), ev("message_stop"))
anth("tool_initial_input", START, ev("content_block_start", index=0, content_block={"type": "tool_use", "id": "t", "name": "bash", "input": {"command": "echo init"}}),
     ev("content_block_stop", index=0), ev("message_delta", delta={"stop_reason": "max_tokens"}, usage={"output_tokens": 2}), ev("message_stop"), args=T)

RC = ev("response.created", response={"id": "r"})
USAGE = {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8, "input_tokens_details": {"cached_tokens": 0}}


def done(status="completed", **extra):
    return ev("response.completed" if status == "completed" else "response." + status,
              response=dict({"id": "r", "status": status, "usage": USAGE}, **extra))


MSG = {"type": "message", "id": "m1", "role": "assistant", "status": "in_progress", "content": []}
ADD = [ev("response.output_item.added", output_index=0, item=MSG),
       ev("response.content_part.added", output_index=0, content_index=0, item_id="m1", part={"type": "output_text", "text": "", "annotations": []}),
       ev("response.output_text.delta", output_index=0, content_index=0, item_id="m1", delta="hi")]
FIN = ev("response.output_item.done", output_index=0, item=dict(MSG, status="completed", content=[{"type": "output_text", "text": "hi", "annotations": []}]))


def resp(name, *events, **kw):
    add("stream_" + name, "responses", prompt="EVENTS " + __import__("json").dumps(list(events)), **kw)


resp("plain", RC, *ADD, FIN, done())
resp("no_completed", RC, *ADD, FIN)
resp("truncated", RC, *ADD)
resp("empty")
resp("completed_only", done())
resp("incomplete_tokens", RC, *ADD, FIN, done("incomplete", incomplete_details={"reason": "max_output_tokens"}))
resp("incomplete_filter", RC, *ADD, FIN, done("incomplete", incomplete_details={"reason": "content_filter"}))
resp("failed", RC, done("failed", error={"code": "server_error", "message": "broke"}))
resp("error_event", RC, ev("error", code="rate_limit", message="slow down"))
resp("delta_without_item", RC, ADD[2], done())
resp("item_done_only", RC, FIN, done())
resp("unknown_event", RC, ev("response.hologram"), *ADD, FIN, done())
resp("refusal", RC, ADD[0], ev("response.content_part.added", output_index=0, content_index=0, item_id="m1", part={"type": "refusal", "refusal": ""}),
     ev("response.refusal.delta", output_index=0, content_index=0, item_id="m1", delta="no"),
     ev("response.output_item.done", output_index=0, item=dict(MSG, status="completed", content=[{"type": "refusal", "refusal": "no"}])), done())
resp("reasoning", RC, ev("response.output_item.added", output_index=0, item={"type": "reasoning", "id": "rs1", "summary": []}),
     ev("response.reasoning_summary_part.added", output_index=0, summary_index=0, item_id="rs1", part={"type": "summary_text", "text": ""}),
     ev("response.reasoning_summary_text.delta", output_index=0, summary_index=0, item_id="rs1", delta="why"),
     ev("response.output_item.done", output_index=0, item={"type": "reasoning", "id": "rs1", "summary": [{"type": "summary_text", "text": "why"}], "encrypted_content": "ENC"}),
     *[[n, dict(d, output_index=1)] for n, d in ADD], [FIN[0], dict(FIN[1], output_index=1)], done())

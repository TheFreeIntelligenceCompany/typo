"""Reply streams in the three wire formats, and stream_json.rs's own expectations."""
import json


def sse(*events, done=False, named=False):
    out = []
    for event in events:
        if named:
            out.append(f"event: {event['type']}\n")
        out.append(f"data: {json.dumps(event)}\n\n")
    if done:
        out.append("data: [DONE]\n\n")
    return "".join(out).encode()


def chat_delta(delta, finish=None, **extra):
    return {"id": "chatcmpl-1", "model": "m2", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}], **extra}


def call(index, arguments, identity=None, name=None):
    value = {"index": index, "function": {"arguments": arguments}}
    if identity:
        value["id"] = identity
        value["type"] = "function"
    if name:
        value["function"]["name"] = name
    return value


USAGE = {"prompt_tokens": 100, "completion_tokens": 20, "total_tokens": 120,
         "prompt_tokens_details": {"cached_tokens": 30}, "completion_tokens_details": {"reasoning_tokens": 5}}

CHAT = sse(
    chat_delta({"role": "assistant", "content": None}),
    chat_delta({"reasoning_content": "think "}),
    chat_delta({"reasoning_content": "more"}),
    chat_delta({"content": "Héllo \U0001f328"}),
    chat_delta({"content": " world"}),
    chat_delta({"tool_calls": [call(0, '{"pa', "call_a", "read")]}),
    chat_delta({"tool_calls": [call(0, 'th":"x\\u2603"}')]}),
    chat_delta({"tool_calls": [call(1, '{"command":"ls"}', "call_b", "bash")]}),
    chat_delta({}, "tool_calls"),
    {"id": "chatcmpl-1", "choices": [], "usage": USAGE},
    done=True)

RESPONSES = sse(
    {"type": "response.created", "response": {"id": "resp_1"}},
    {"type": "response.output_item.added", "output_index": 0, "item": {"type": "reasoning", "id": "rs_1", "summary": []}},
    {"type": "response.reasoning_summary_part.added", "output_index": 0, "summary_index": 0, "part": {"type": "summary_text", "text": ""}},
    {"type": "response.reasoning_summary_text.delta", "output_index": 0, "summary_index": 0, "delta": "plan"},
    {"type": "response.reasoning_summary_part.done", "output_index": 0, "summary_index": 0},
    {"type": "response.output_item.done", "output_index": 0, "item": {"type": "reasoning", "id": "rs_1", "summary": [{"type": "summary_text", "text": "plan"}], "encrypted_content": "enc"}},
    {"type": "response.output_item.added", "output_index": 1, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}},
    {"type": "response.content_part.added", "output_index": 1, "content_index": 0, "part": {"type": "output_text", "text": ""}},
    {"type": "response.output_text.delta", "output_index": 1, "content_index": 0, "delta": "Héllo"},
    {"type": "response.output_item.done", "output_index": 1, "item": {"type": "message", "id": "msg_1", "role": "assistant", "phase": "final_answer", "content": [{"type": "output_text", "text": "Héllo"}]}},
    {"type": "response.output_item.added", "output_index": 2, "item": {"type": "function_call", "id": "fc_1", "call_id": "call_a", "name": "read", "arguments": ""}},
    {"type": "response.function_call_arguments.delta", "output_index": 2, "delta": '{"path":'},
    {"type": "response.function_call_arguments.delta", "output_index": 2, "delta": '"x"}'},
    {"type": "response.function_call_arguments.done", "output_index": 2, "arguments": '{"path":"x"}'},
    {"type": "response.output_item.done", "output_index": 2, "item": {"type": "function_call", "id": "fc_1", "call_id": "call_a", "name": "read", "arguments": '{"path":"x"}'}},
    {"type": "response.completed", "response": {"id": "resp_1", "status": "completed", "service_tier": "default",
        "usage": {"input_tokens": 100, "output_tokens": 20, "total_tokens": 120, "input_tokens_details": {"cached_tokens": 30}, "output_tokens_details": {"reasoning_tokens": 5}}}},
    named=True)

ANTHROPIC = sse(
    {"type": "message_start", "message": {"id": "msg_1", "model": "m", "usage": {"input_tokens": 70, "output_tokens": 1, "cache_read_input_tokens": 30, "cache_creation_input_tokens": 0}}},
    {"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}},
    {"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "hmm"}},
    {"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "c2ln"}},
    {"type": "content_block_stop", "index": 0},
    {"type": "content_block_start", "index": 1, "content_block": {"type": "redacted_thinking", "data": "blob"}},
    {"type": "content_block_stop", "index": 1},
    {"type": "ping"},
    {"type": "content_block_start", "index": 2, "content_block": {"type": "text", "text": ""}},
    {"type": "content_block_delta", "index": 2, "delta": {"type": "text_delta", "text": "Héllo"}},
    {"type": "content_block_stop", "index": 2},
    {"type": "content_block_start", "index": 3, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "read", "input": {}}},
    {"type": "content_block_delta", "index": 3, "delta": {"type": "input_json_delta", "partial_json": '{"path":'}},
    {"type": "content_block_delta", "index": 3, "delta": {"type": "input_json_delta", "partial_json": '"x"}'}},
    {"type": "content_block_stop", "index": 3},
    {"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 25}},
    {"type": "message_stop"},
    named=True)

STREAMS = {"openai-completions": CHAT, "openai-responses": RESPONSES, "anthropic-messages": ANTHROPIC}

# (text, value) from the tests of src/stream_json.rs
PARTIAL = [
    (r'{"x":1e2 junk,"y":7}', r'{"x":1,"y":7}'),
    (r'{"x":1e2 junk,"later":7}', "{}"),
    (r'{"x":1e--2,"y":7}', r'{"x":1,"y":7}'),
    (r'{"x":[1,1E+]}', r'{"x":[1]}'),
    (r'{"x":[1,1 2]}', r'{"x":[1]}'),
    (r'{"x":[nullfalse]}', r'{"x":[null,false]}'),
    (r'{"x":9e308}', r'{"x":null}'),
    (r'{"x":9007199254740993}', r'{"x":9007199254740992}'),
    ("n", "{}"),
    ("NaN", "null"),
    (r'{"command":"printf hello","timeout":', r'{"command":"printf hello"}'),
    (r'{"nested":[{"x":"snow \u2603 and \ud83c\udf28', '{"nested":[{"x":"snow \u2603 and \U0001f328"}]}'),
    (r'{"x":"part\u12', r'{"x":"part"}'),
    (r'{"x":[1,2e', r'{"x":[1,2]}'),
    (r'{"x":fal', r'{"x":false}'),
]

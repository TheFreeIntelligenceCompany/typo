"""Round 2: provider stream edges."""
CASES = []


def c(delta, finish=None, index=0, **extra):
    return dict({"id": "x", "object": "chat.completion.chunk", "model": "echo",
                 "choices": [{"index": index, "delta": delta, "finish_reason": finish}]}, **extra)


def tc(index=0, id=None, name=None, args=None, **extra):
    call = dict(extra)
    if index is not None:
        call["index"] = index
    if id is not None:
        call.update(id=id, type="function")
    function = {}
    if name is not None:
        function["name"] = name
    if args is not None:
        function["arguments"] = args
    if function:
        call["function"] = function
    return {"tool_calls": [call]}


DONE = "[DONE]"
USAGE = {"prompt_tokens": 7, "completion_tokens": 3, "total_tokens": 10}


def add(name, *chunks, **kw):
    kw.setdefault("files", {"f": "file-body\n"})
    CASES.append(Case("stream_" + name, sse=list(chunks), **kw))


add("plain", c({"content": "hi"}), c({}, "stop"), DONE)
add("no_done", c({"content": "hi"}), c({}, "stop"))
add("data_after_done", c({"content": "a"}), c({}, "stop"), DONE, c({"content": "LATE"}))
add("no_finish_reason", c({"content": "a"}), DONE)
add("empty_stream")
add("only_done", DONE)
add("empty_reply", c({}, "stop"), DONE)
add("null_content", c({"content": None}), c({"content": "ok"}), c({}, "stop"), DONE)
add("content_array", c({"content": [{"type": "text", "text": "parts"}]}), c({}, "stop"), DONE)
add("empty_choices", {"id": "x", "choices": []}, c({"content": "ok"}), c({}, "stop"), DONE)
add("usage_only_chunk", c({"content": "ok"}), c({}, "stop"), {"id": "x", "choices": [], "usage": USAGE}, DONE)
add("no_choices_key", {"id": "x", "usage": USAGE}, c({"content": "ok"}), c({}, "stop"), DONE)
add("second_choice", c({"content": "first"}), c({"content": "second"}, index=1), c({}, "stop"), DONE)
add("finish_length", c({"content": "cut"}), c({}, "length"), DONE)
add("finish_content_filter", c({"content": "x"}), c({}, "content_filter"), DONE)
add("finish_function_call", c({"content": "x"}), c({}, "function_call"), DONE)
add("finish_unknown", c({"content": "x"}), c({}, "weird_reason"), DONE)
add("finish_end", c({"content": "x"}), c({}, "end"), DONE)
add("finish_network_error", c({"content": "x"}), c({}, "network_error"), DONE)
add("content_after_finish", c({"content": "a"}), c({}, "stop"), c({"content": "b"}), DONE)
add("error_midstream", c({"content": "a"}), {"error": {"message": "mid-stream boom", "code": 500}}, DONE)
add("error_only", {"error": {"message": "immediate boom"}})
add("error_string", {"error": "string boom"})
add("invalid_json_line", c({"content": "a"}), "{nope", c({}, "stop"), DONE)
add("json_array_line", "[1,2]", c({"content": "ok"}), c({}, "stop"), DONE)
add("json_null_line", "null", c({"content": "ok"}), c({}, "stop"), DONE)
add("keepalive_text", "", c({"content": "ok"}), c({}, "stop"), DONE)
add("split_surrogate", '{"choices":[{"index":0,"delta":{"content":"a\\ud83d"}}]}',
    '{"choices":[{"index":0,"delta":{"content":"\\ude00b"},"finish_reason":"stop"}]}', DONE)
add("lone_surrogate", '{"choices":[{"index":0,"delta":{"content":"a\\ud800b"},"finish_reason":"stop"}]}', DONE)
add("reasoning_content", c({"reasoning_content": "think"}), c({"content": "ok"}), c({}, "stop"), DONE)
add("reasoning_field", c({"reasoning": "think"}), c({"content": "ok"}), c({}, "stop"), DONE)
add("reasoning_only", c({"reasoning_content": "only-thought"}), c({}, "stop"), DONE)
add("refusal", c({"refusal": "I cannot"}), c({}, "stop"), DONE)
add("interleaved_text_think", c({"content": "a"}), c({"reasoning_content": "t"}), c({"content": "b"}), c({}, "stop"), DONE)

# tool calls. A mock cannot answer after a raw stream, so the follow-up request
# repeats it; retries are disabled and the run ends when the binary gives up.
FIN = c({}, "tool_calls")


def tool(name, *chunks, **kw):
    kw.setdefault("timeout", 12)
    kw.setdefault("args", ("-t", "read,bash,write"))
    add("tool_" + name, *chunks, **kw)


for_text = c({"content": "no tools run"})
tool("truncated_args", c(tc(0, "a", "read", '{"path":')), c({}, "length"), DONE)
tool("truncated_args_stop", c(tc(0, "a", "read", '{"path":"f"')), c({}, "stop"), DONE)
tool("no_finish", c(tc(0, "a", "read", '{"path":"f"}')), DONE)
tool("eof_midcall", c(tc(0, "a", "read", '{"path":"f"}')))
tool("finish_without_calls", for_text, FIN, DONE)
tool("name_never", c(tc(0, "a", None, '{"path":"f"}')), c({}, "length"), DONE)
tool("length_complete_args", c(tc(0, "a", "write", '{"path":"w","content":"x"}')), c({}, "length"), DONE)
tool("content_filter_call", c(tc(0, "a", "write", '{"path":"w","content":"x"}')), c({}, "content_filter"), DONE)
tool("error_after_call", c(tc(0, "a", "write", '{"path":"w","content":"x"}')), {"error": {"message": "late boom"}})

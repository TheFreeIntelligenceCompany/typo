"""Round 3: stored sessions that are old, damaged or unusual."""
CASES = []
HEAD = {"type": "session", "version": 3, "id": "s1", "timestamp": "2026-01-01T00:00:00.000Z", "cwd": "{cwd}"}
USAGE = {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2,
         "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}}


def msg(id, parent, role, content, **extra):
    message = dict({"role": role, "content": content, "timestamp": 1}, **extra)
    if role == "assistant":
        base = dict(api="openai-completions", provider="mock", model="echo", usage=USAGE, stopReason="stop")
        message = dict(base, **message)
    return {"type": "message", "id": id, "parentId": parent, "timestamp": "2026-01-01T00:00:00.000Z",
            "message": message}


def text(value):
    return [{"type": "text", "text": value}]


U = msg("u1", None, "user", text("old question"))
A = msg("a1", "u1", "assistant", text("old answer"))


def entry(type, id, parent, **extra):
    return dict({"type": type, "id": id, "parentId": parent, "timestamp": "2026-01-01T00:00:00.000Z"}, **extra)


def add(name, *lines, **kw):
    CASES.append(Case("session_" + name, prompt="next", session=list(lines), **kw))


def call(id="c1", name="read", args=None):
    return {"type": "toolCall", "id": id, "name": name, "arguments": args or {"path": "x"}}


def result(id, parent, call_id="c1", value="tool output", **extra):
    return msg(id, parent, "toolResult", text(value), toolCallId=call_id, toolName="read", isError=False, **extra)


add("normal", HEAD, U, A)
add("header_only", HEAD)
add("empty_file")
add("blank_lines", HEAD, "", U, "", "", A, "")
add("garbage_middle", HEAD, U, "{broken", A)
add("garbage_last", HEAD, U, A, "{\"type\":\"mess")
add("garbage_first", "not json", HEAD, U, A)
add("non_object_lines", HEAD, U, "42", "[]", "null", "\"s\"", A)
add("unknown_entry_type", HEAD, U, entry("hologram", "h1", "u1", data=1), msg("a1", "h1", "assistant", text("old answer")))
add("unknown_role", HEAD, U, msg("n1", "u1", "narrator", text("aside")), msg("a1", "n1", "assistant", text("old answer")))
add("missing_parent", HEAD, U, msg("a1", "ghost", "assistant", text("orphan")))
add("parent_cycle", HEAD, msg("u1", "a1", "user", text("q")), msg("a1", "u1", "assistant", text("a")))
add("self_parent", HEAD, U, msg("a1", "a1", "assistant", text("self")))
add("duplicate_ids", HEAD, U, A, msg("a1", "u1", "assistant", text("second a1")))
add("string_content", HEAD, msg("u1", None, "user", "plain string"), A)
add("empty_user_content", HEAD, msg("u1", None, "user", []), A)
add("empty_assistant", HEAD, U, msg("a1", "u1", "assistant", []))
add("errored_assistant", HEAD, U, msg("a1", "u1", "assistant", text("half"), stopReason="error", errorMessage="boom"))
add("aborted_assistant", HEAD, U, msg("a1", "u1", "assistant", text("half"), stopReason="aborted"))
add("call_without_result", HEAD, U, msg("a1", "u1", "assistant", [call()], stopReason="toolUse"))
add("two_calls_one_result", HEAD, U, msg("a1", "u1", "assistant", [call(), call("c2")], stopReason="toolUse"), result("r1", "a1"))
add("result_without_call", HEAD, U, A, result("r1", "a1", "ghost"))
add("result_twice", HEAD, U, msg("a1", "u1", "assistant", [call()], stopReason="toolUse"), result("r1", "a1"), result("r2", "r1"))
add("results_reordered", HEAD, U, msg("a1", "u1", "assistant", [call(), call("c2")], stopReason="toolUse"),
    result("r2", "a1", "c2", "second"), result("r1", "r2", "c1", "first"))
add("user_between_call_and_result", HEAD, U, msg("a1", "u1", "assistant", [call()], stopReason="toolUse"),
    msg("u2", "a1", "user", text("interrupt")), result("r1", "u2"))
add("aborted_with_call", HEAD, U, msg("a1", "u1", "assistant", [call()], stopReason="aborted"))
add("foreign_model", HEAD, U, msg("a1", "u1", "assistant",
    [{"type": "thinking", "thinking": "foreign thought", "thinkingSignature": "sig"}, {"type": "text", "text": "from elsewhere"}],
    provider="anthropic", model="claude-x", api="anthropic-messages"))
add("foreign_call_ids", HEAD, U, msg("a1", "u1", "assistant", [call("toolu_01|" + "x" * 80)], stopReason="toolUse",
    provider="openai", model="o", api="openai-responses"), result("r1", "a1", "toolu_01|" + "x" * 80))
add("compaction", HEAD, U, A, entry("compaction", "k1", "a1", summary="SUMMARY-TEXT", firstKeptEntryId="a1", tokensBefore=999))
add("compaction_unknown_keep", HEAD, U, A, entry("compaction", "k1", "a1", summary="S", firstKeptEntryId="ghost", tokensBefore=9))
add("compaction_keeps_nothing", HEAD, U, A, entry("compaction", "k1", "a1", summary="S", firstKeptEntryId="k1", tokensBefore=9))
add("two_compactions", HEAD, U, A, entry("compaction", "k1", "a1", summary="ONE", firstKeptEntryId="a1", tokensBefore=9),
    msg("u2", "k1", "user", text("more")), entry("compaction", "k2", "u2", summary="TWO", firstKeptEntryId="u2", tokensBefore=9))
add("branch_summary", HEAD, U, A, entry("branch_summary", "b1", "a1", fromId="zz", summary="BRANCH-TEXT"))
add("custom_message", HEAD, U, A, entry("custom_message", "x1", "a1", customType="n", content="CUSTOM-TEXT", display=True))
add("custom_entry", HEAD, U, A, entry("custom", "x1", "a1", customType="n", data={"a": 1}))
add("bash_execution", HEAD, U, msg("b1", "u1", "bashExecution", None, command="echo hi", output="hi\n", exitCode=0, cancelled=False, truncated=False))
add("bash_excluded", HEAD, U, msg("b1", "u1", "bashExecution", None, command="secret", output="s", exitCode=0, cancelled=False, truncated=False, excludeFromContext=True))
add("bash_failed", HEAD, U, msg("b1", "u1", "bashExecution", None, command="false", output="", exitCode=1, cancelled=False, truncated=False))
add("bash_cancelled_truncated", HEAD, U, msg("b1", "u1", "bashExecution", None, command="x", output="o", exitCode=None, cancelled=True, truncated=True, fullOutputPath="/tmp/full.log"))
add("label_and_name", HEAD, U, A, entry("label", "l1", "a1", targetId="u1", label="mark"), entry("session_info", "i1", "l1", name="named"))
add("model_change_missing", HEAD, U, A, entry("model_change", "m1", "a1", provider="gone", modelId="vanished"))
add("thinking_change_junk", HEAD, U, A, entry("thinking_level_change", "t1", "a1", thinkingLevel="ultra"))
add("image_user", HEAD, msg("u1", None, "user", [{"type": "text", "text": "look"}, {"type": "image", "data": "aGk=", "mimeType": "image/png"}]), A)
add("surrogate_text", HEAD, '{"type":"message","id":"u1","parentId":null,"message":{"role":"user","content":[{"type":"text","text":"a\\ud800b"}],"timestamp":1}}', A)
add("version_2", dict(HEAD, version=2), U, msg("h1", "u1", "hookMessage", text("hook says"), customType="h"), msg("a1", "h1", "assistant", text("old answer")))
add("version_1", {"type": "session", "id": "s1", "timestamp": "2026-01-01T00:00:00.000Z", "cwd": "{cwd}"},
    {"type": "message", "timestamp": "2026-01-01T00:00:00.000Z", "message": {"role": "user", "content": "v1 question", "timestamp": 1}},
    {"type": "message", "timestamp": "2026-01-01T00:00:00.000Z", "message": {"role": "assistant", "content": text("v1 answer"), "api": "openai-completions", "provider": "mock", "model": "echo", "usage": USAGE, "stopReason": "stop", "timestamp": 2}})
add("future_version", dict(HEAD, version=99), U, A)
add("header_extra_fields", dict(HEAD, surprise={"a": 1}), U, A)
add("missing_cwd", {"type": "session", "version": 3, "id": "s1", "timestamp": "2026-01-01T00:00:00.000Z"}, U, A)
add("crlf_lines", "{\"type\":\"session\",\"version\":3,\"id\":\"s1\",\"timestamp\":\"2026-01-01T00:00:00.000Z\",\"cwd\":\"{cwd}\"}\r",
    '{"type":"message","id":"u1","parentId":null,"message":{"role":"user","content":"crlf","timestamp":1}}\r')

"""Round 7: malformed and unusual RPC input. stdin is sent whole, then closed."""
import json
CASES = []


def add(name, *lines, **kw):
    text = "".join((line if isinstance(line, str) else json.dumps(line)) + "\n" for line in lines)
    CASES.append(Case("rpc_" + name, mode="rpc", stdin=text, **kw))


state = {"id": "z", "type": "get_session_stats"}
add("not_json", "hello", state)
add("truncated_json", '{"type":"get_state"', state)
add("json_array", "[1,2]", state)
add("json_number", "42", state)
add("json_null", "null", state)
add("json_string", '"get_state"', state)
add("blank_lines", "", "   ", state)
add("crlf", json.dumps(state) + "\r")
add("bom", "﻿" + json.dumps(state))
add("no_type", {"id": "a"}, state)
add("type_number", {"id": "a", "type": 7}, state)
add("unknown_type", {"id": "a", "type": "teleport"}, state)
add("empty_type", {"id": "a", "type": ""}, state)
add("no_id", {"type": "get_session_stats"})
add("id_number", {"id": 5, "type": "get_session_stats"})
add("id_object", {"id": {"a": 1}, "type": "get_session_stats"})
add("id_null", {"id": None, "type": "get_session_stats"})
add("extra_fields", {"id": "a", "type": "get_session_stats", "surprise": True})
add("duplicate_keys", '{"id":"a","type":"teleport","type":"get_session_stats"}')
add("deep_nesting", "[" * 600 + "]" * 600, state)
add("huge_line", {"id": "a", "type": "set_session_name", "name": "n" * 100000}, {"id": "z", "type": "get_session_stats"})
add("unicode_separators", {"id": "a", "type": "set_session_name", "name": "x y z"}, {"id": "b", "type": "get_session_stats"})
for command, field, bad in [
        ("prompt", "message", [None, 5, [], ""]), ("steer", "message", [None, 5]), ("follow_up", "message", [None]),
        ("set_model", "provider", [None, "nope"]), ("set_thinking_level", "level", [None, "ultra", 3]),
        ("set_steering_mode", "mode", [None, "some"]), ("set_follow_up_mode", "mode", ["x"]),
        ("set_auto_compaction", "enabled", [None, "yes"]), ("set_auto_retry", "enabled", ["no"]),
        ("bash", "command", [None, 5, ""]), ("set_session_name", "name", [None, "", "  ", 5]),
        ("switch_session", "sessionPath", [None, 5, ""]), ("fork", "entryId", [None, "ghost", 5]),
        ("export_html", "outputPath", [5, ""]), ("compact", "customInstructions", [5])]:
    for index, value in enumerate(bad):
        line = {"id": "a", "type": command}
        if value is not None:
            line[field] = value
        add(f"{command}_bad_{index}", line, {"id": "z", "type": "get_session_stats"})
for command in ("abort", "abort_bash", "abort_retry", "cycle_model", "cycle_thinking_level", "get_fork_messages",
                "get_last_assistant_text", "compact", "clone", "get_commands"):
    add("idle_" + command, {"id": "a", "type": command})
add("prompt_images_bad", {"id": "a", "type": "prompt", "message": "m", "images": "x"}, {"id": "z", "type": "get_session_stats"})
add("prompt_behaviour_bad", {"id": "a", "type": "prompt", "message": "m", "streamingBehavior": "sideways"})

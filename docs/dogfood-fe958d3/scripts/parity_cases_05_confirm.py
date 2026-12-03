"""Variants that confirm differences found in earlier rounds."""
CASES = []
GATE = 'export default function (pi) { pi.on("tool_call", () => ({ block: true, reason: "GATED" })); }\n'
RUN = 'CALL [["bash", {"command": "touch RAN"}]]'


def cli(name, *args, **kw):
    kw.setdefault("prompt", RUN)
    CASES.append(Case("confirm_ext_" + name, args=args, mode="text", **kw))


cli("missing_relative_gate", "-e", "./gate.js")
cli("missing_absolute", "-e", "/nonexistent/gate.js")
cli("missing_beside_real", "-e", "gate.js", "-e", "typo.js", files={"gate.js": GATE})
cli("missing_directory", "-e", "emptydir", files={"emptydir/readme.txt": "x"})
cli("missing_with_discovery_off", "-ne", "-e", "gone.js")
cli("missing_in_settings", settings={"extensions": ["./gone.js"]})
cli("present_gate", "-e", "gate.js", files={"gate.js": GATE})


def stream(name, *chunks):
    CASES.append(Case("confirm_surrogate_" + name, sse=list(chunks)))


# An emoji whose two UTF-16 halves arrive in different tool-argument chunks.
stream("split_tool_args",
       '{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"a","type":"function","function":{"name":"write","arguments":"{\\"path\\":\\"o\\",\\"content\\":\\"x\\ud83d"}}]}}]}',
       '{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\\ude00y\\"}"}}]},"finish_reason":"length"}]}',
       "[DONE]")
stream("split_reasoning", '{"choices":[{"index":0,"delta":{"reasoning_content":"\\ud83d"}}]}',
       '{"choices":[{"index":0,"delta":{"reasoning_content":"\\ude00","content":"ok"},"finish_reason":"stop"}]}', "[DONE]")

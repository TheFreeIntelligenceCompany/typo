"""The provider module: requests compared with the Rust executable, the reply decoder
on crafted streams, and both programs against a real llama.cpp server.

The server tests run when TYPO_LLAMA_SERVER names llama-server, TYPO_GGUF_PY names
llama.cpp's gguf-py folder and TYPO_LLAMA_TEMPLATE names its
models/templates/mistralai-Mistral-Nemo-Instruct-2407.jinja."""
import concurrent.futures
import json
import os
import random
import re
import socket
import subprocess
import sys
import time
import urllib.request

import provider_diff as diff
from provider_streams import PARTIAL, STREAMS
from support import ASM, Skip, same

PROVIDER = diff.PROVIDER
USAGE = {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2,
         "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}}


def model(api, **extra):
    return {"id": "m", "api": api, **extra}


def user(text):
    return {"role": "user", "content": [{"type": "text", "text": text}], "timestamp": 1}


def assistant(api, content, stop="stop", provider="t", name="m", **extra):
    return {"role": "assistant", "content": content, "api": api, "provider": provider, "model": name,
            "stopReason": stop, "timestamp": 2, "usage": USAGE, **extra}


def result(identity, content, name="read", error=False):
    return {"role": "toolResult", "toolCallId": identity, "toolName": name, "content": content,
            "isError": error, "timestamp": 3}


def text(value):
    return {"type": "text", "text": value}


def call(identity, name="read"):
    return {"type": "toolCall", "id": identity, "name": name,
            "arguments": {"path": "a.txt", "n": 1.5, "u": "\u00e9\u2028\x01"}}


IMAGE = {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="}
LONG = "call|with/odd+chars" + "x" * 80


def histories(api):
    signature = {"openai-completions": "reasoning_content",
                 "openai-responses": '{"type":"reasoning","id":"rs_1","summary":[],"encrypted_content":"zzz"}',
                 "anthropic-messages": "c2ln"}[api]
    said = text("calling")
    identity = "call_1"
    if api == "openai-responses":
        said["textSignature"] = '{"v":1,"id":"msg_abc","phase":"commentary"}'
        identity = "call_1|fc_1"
    bash = {"role": "bashExecution", "command": "ls", "output": "a\nb", "exitCode": 2, "cancelled": False,
            "truncated": True, "fullOutputPath": "/tmp/o", "timestamp": 1}
    return {
        "tool": [user("do it"),
                 assistant(api, [{"type": "thinking", "thinking": "hmm", "thinkingSignature": signature},
                                 said, call(identity)], "toolUse"),
                 result(identity, [text("line1"), text("line2")]), assistant(api, [text("done")])],
        "foreign": [user("x"),
                    assistant("google-generative-ai",
                              [{"type": "thinking", "thinking": "other", "thinkingSignature": "s"}, text("t"),
                               call(LONG, "bad.name:x"), call("call_2")], "toolUse", "google", "g"),
                    result(LONG, [text("r1")], "bad.name:x"),
                    {"role": "user", "content": "plain string", "timestamp": 1},
                    result("nobody", [text("orphan")]),
                    assistant("openai-responses", [call("call_3|" + "y" * 70)], "toolUse", "openai", "o"),
                    user("after")],
        "errors": [user("a"), assistant(api, [text("partial")], "error", errorMessage="boom"),
                   assistant(api, [text("half")], "aborted"), assistant(api, [text("")]), user(""),
                   {"role": "user", "content": "   ", "timestamp": 1},
                   assistant(api, [call(identity), call(identity)], "toolUse"), result(identity, [text("one")]),
                   result(identity, [text("two")], error=True)],
        "images": [{"role": "user", "content": [text("look"), IMAGE, IMAGE, text("")], "timestamp": 1},
                   assistant(api, [call(identity), call("call_9")], "toolUse"), result(identity, [IMAGE]),
                   result("call_9", [text("see"), IMAGE])],
        "other": [{"role": "compactionSummary", "summary": "we did things", "tokensBefore": 5, "timestamp": 1},
                  {"role": "branchSummary", "summary": "other branch", "fromId": "x", "timestamp": 1},
                  bash,
                  {**bash, "command": "secret", "excludeFromContext": True},
                  {"role": "bashExecution", "command": "sleep", "output": "", "cancelled": True,
                   "truncated": False, "timestamp": 1},
                  {"role": "custom", "customType": "note", "content": "a custom note", "display": True,
                   "timestamp": 1},
                  assistant(api, [text("ok")])],
    }


VARIANTS = {
    "openai-completions": [
        {}, {"reasoning": True, "input": ["text", "image"]},
        {"compat": {"requiresToolResultName": True, "requiresAssistantAfterToolResult": True,
                    "requiresThinkingAsText": True, "supportsStrictMode": True, "maxTokensField": "max_tokens",
                    "supportsStore": True, "supportsUsageInStreaming": False}},
        {"compat": {"cacheControlFormat": "anthropic", "requiresStringContent": True,
                    "openRouterRouting": {"order": ["a"]}, "vercelGatewayRouting": {"only": ["x"]},
                    "sendSessionAffinityHeaders": True}, "samplingParams": {"temperature": 0.5, "top_p": 1}},
        {"reasoning": True, "compat": {"thinkingFormat": "deepseek",
                                       "requiresReasoningContentOnAssistantMessages": True}},
        {"reasoning": True, "compat": {"thinkingFormat": "qwen-chat-template", "supportsLongCacheRetention": True},
         "headers": {"x-extra": "1", "x-empty": ""}},
        {"reasoning": True, "compat": {"thinkingFormat": "openrouter"},
         "thinkingLevelMap": {"off": None, "high": "hard"}},
    ],
    "openai-responses": [
        {}, {"reasoning": True, "input": ["text", "image"]},
        {"compat": {"supportsStrictMode": True, "supportsDeveloperRole": False, "supportsMaxOutputTokens": False,
                    "sendSessionAffinityHeaders": False}, "reasoning": True},
        {"compat": {"supportsExplicitPromptCacheMode": True}},
    ],
    "anthropic-messages": [
        {}, {"reasoning": True, "input": ["text", "image"]},
        {"reasoning": True, "compat": {"forceAdaptiveThinking": True, "allowEmptySignature": True,
                                       "supportsStrictTools": True, "supportsEagerToolInputStreaming": False},
         "samplingParams": {"temperature": 0.2}},
        {"reasoning": True, "compat": {"supportsMidConvoEffort": True, "sendSessionAffinityHeaders": True,
                                       "allowedFallbackModels": [{"provider": "t", "model": "n", "cost": {
                                           "input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0}}]}},
        {"samplingParams": {"temperature": 0.2},
         "headers": {"anthropic-beta": "a-1, b-2,a-1", "anthropic-version": "x"}},
    ],
}


def requests_match(case, api):
    """argv, headers and body are the Rust executable's, byte for byte."""
    home, work = case.home, case.work
    count, wrong = 0, []
    for number, extra in enumerate(VARIANTS[api]):
        for name, history in histories(api).items():
            levels = [None, "high"] if extra.get("reasoning") and name == "tool" else [None]
            for thinking in levels:
                case.home, case.work = f"{home}/{count}", f"{work}/{count}"
                os.makedirs(case.work)
                case.env["HOME"] = case.home
                count += 1
                rust, asm = diff.both(case, model(api, **extra), history, thinking=thinking)
                if "test-key" in " ".join(asm[0]):
                    wrong.append("the key is in argv")
                found = diff.differences(rust, asm)
                if found:
                    wrong.append(f"variant {number} {name} {thinking}: {found}")
    case.home, case.work = home, work
    assert not wrong, f"{len(wrong)} of {count} differ\n" + "\n".join(wrong[:5])


def test_chat_requests_match_rust(case):
    requests_match(case, "openai-completions")


def test_responses_requests_match_rust(case):
    requests_match(case, "openai-responses")


def test_anthropic_requests_match_rust(case):
    requests_match(case, "anthropic-messages")


# ---- the reply decoder ----

def decode(case, api, data, chunk=0):
    if not os.path.exists(PROVIDER):
        raise Skip("build/provider is not built")
    head = {"model": {"id": "m", "api": api, "provider": "t", "reasoning": True}, "messages": [],
            "auth": {}, "chunk": chunk}
    done = case.run(PROVIDER, "parse", input=json.dumps(head).encode() + b"\n" + data)
    assert done.code == 0, done
    lines = [json.loads(line) for line in done.out.decode().split("\n")[:-1]]
    for line in lines:
        line.pop("timestamp", None)
        line.get("message", {}).pop("timestamp", None)
    ends = [line for line in lines if line.get("type") in ("done", "error")]
    assert len(ends) == 1 and lines[-2] is ends[0], done
    return ends[0], lines


def test_whole_streams_decode_the_same_in_any_pieces(case):
    expected = {"openai-completions": ["thinking", "text", "toolCall", "toolCall"],
                "openai-responses": ["thinking", "text", "toolCall"],
                "anthropic-messages": ["thinking", "thinking", "text", "toolCall"]}
    for api, data in STREAMS.items():
        end, lines = decode(case, api, data)
        message = end["message"]
        same(end["type"], "done", api)
        same(message["stopReason"], "toolUse", api)
        same([part["type"] for part in message["content"]], expected[api], api)
        same({key: message["usage"][key] for key in ("input", "cacheRead")}, {"input": 70, "cacheRead": 30}, api)
        for chunk in (1, 2, 3, 13):
            same(decode(case, api, data, chunk)[1], lines, f"{api} in pieces of {chunk}")
        for variant in (data.replace(b"\n", b"\r\n"), data.replace(b"\n", b"\r"), b"\xef\xbb\xbf" + data,
                        b": keep alive\n\n" + data):
            same(decode(case, api, variant, 5)[1], lines, f"{api} with other line ends")


def test_broken_streams_end_in_one_error(case):
    for api, data in STREAMS.items():
        for broken in (b"", data[:len(data) // 2], data[:data.index(b"\n\n") + 2], b"data: {oops\n\n",
                       b'data: {"error":{"message":"Rate limit exceeded"}}\n\n'
                       if api == "openai-completions" else
                       b'event: error\ndata: {"type":"error","error":{"message":"Rate limit exceeded"}}\n\n',
                       b'{"error":{"message":"not a stream"}}'):
            end, _ = decode(case, api, broken)
            same(end["type"], "error", f"{api} {broken[:40]}")
            assert end["message"]["errorMessage"], end


ATOMS = [b"", b"null", b"0", b"-1", b"99999999999999999999", b"[]", b"{}", b'""', b'"x"', b"true", b"[null]",
         b'{"a":1}', b"1e999", b'"\\ud800"', b"\xff\xfe", b"\x00", b"\r", b"\n\n", b"data: ", b"event: error\n"]


def mutate(rng, data):
    for _ in range(rng.randint(1, 4)):
        kind = rng.randrange(6)
        if kind == 0:
            data = data[:rng.randrange(len(data) + 1)]
        elif kind == 1:
            at = rng.randrange(len(data) + 1)
            data = data[:at] + rng.choice(ATOMS) + data[at:]
        elif kind == 2:
            at = rng.randrange(len(data) + 1)
            data = data[:at] + data[at + rng.randint(1, 40):]
        elif kind == 3:
            values = list(re.finditer(rb'": ?("(?:[^"\\]|\\.)*"|\d+|null|true|\{[^{}]*\}|\[[^\[\]]*\])', data))
            if values:
                found = rng.choice(values)
                data = data[:found.start(1)] + rng.choice(ATOMS[1:14]) + data[found.end(1):]
        else:
            events = data.split(b"\n\n")
            if kind == 4:
                events.insert(rng.randrange(len(events)), rng.choice(events))
            else:
                rng.shuffle(events)
            data = b"\n\n".join(events)
    return data


def test_damaged_streams_never_crash(case):
    for seed in range(900):
        rng = random.Random(seed)
        api = rng.choice(list(STREAMS))
        data = mutate(rng, STREAMS[api])
        try:
            _, whole = decode(case, api, data)
            same(decode(case, api, data, rng.randint(1, 9))[1], whole, "in pieces")
        except Exception as error:
            raise AssertionError(f"seed {seed} {api}: {data!r}") from error


def test_partial_arguments_match_stream_json(case):
    if not os.path.exists(PROVIDER):
        raise Skip("build/provider is not built")
    done = case.run(PROVIDER, "partial", input="".join(source + "\n" for source, _ in PARTIAL))
    assert done.code == 0, done
    for (source, expected), line in zip(PARTIAL, done.out.decode().split("\n")):
        same(json.loads(line), json.loads(expected), source)
    atoms = ["{", "}", "[", "]", '"', ":", ",", "\\", "\\u", "d800", "1", "e", "-", ".", "true", "nul", "NaN",
             "Infinity", " ", "\t", "\u00e9", "a", '"k":']
    rng = random.Random(1)
    lines = ["".join(rng.choice(atoms) for _ in range(rng.randint(0, 60))) for _ in range(5000)]
    lines += ["[" * 200000, '{"a":' * 100000]
    done = case.run(PROVIDER, "partial", input="".join(line + "\n" for line in lines))
    assert done.code == 0, done.code
    same(done.out.count(b"\n"), len(lines), "one value per line")


# ---- a real server ----

class Server:
    """llama-server with the random model; `bias` steers it to call tools."""

    def __init__(self, case, *options):
        binary, gguf, template = (os.environ.get(name) for name in
                                  ("TYPO_LLAMA_SERVER", "TYPO_GGUF_PY", "TYPO_LLAMA_TEMPLATE"))
        if not binary or not gguf or not template:
            raise Skip("set TYPO_LLAMA_SERVER, TYPO_GGUF_PY and TYPO_LLAMA_TEMPLATE")
        weights = case.path("tiny.gguf")
        subprocess.run([sys.executable, f"{ASM}/tests/provider_model.py", weights, gguf], check=True)
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        self.url = f"http://127.0.0.1:{port}"
        self.process = case.start(binary, "-m", weights, "--host", "127.0.0.1", "--port", str(port), "--jinja",
                                  "-c", "65536", "-t", "2", "--parallel", "1", "--chat-template-file", template, "--temp", "0",
                                  "--no-cache-prompt", *options, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL)
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        for _ in range(300):
            try:
                opener.open(f"{self.url}/health", timeout=1)
                return
            except OSError:
                time.sleep(0.1)
        raise AssertionError("llama-server did not start")


TOOLS = ("--logit-bias", "263+100", "--logit-bias", "1+4", "--logit-bias", "92+3")


def replies(case, api, url, history=(), api_key="test-key", thinking=None, **extra):
    """The last message of the Rust executable and of the module for one scenario."""
    base = url + ("" if api == "anthropic-messages" else "/v1")
    diff.recorder(case)
    original = diff.recorder

    def once(inner):
        path = original(inner)
        script = diff.RECORDER.replace("n=0\n", 'n=0\n[ -e "$CAPTURE_DIR/0.argv" ] && [ "${CAPTURE_DIR##*/}" = cap-rust ]'
                                       ' && { echo "curl: (7) one request only" >&2; exit 7; }\n')
        with open(path, "w") as file:
            file.write(script)
        return path

    spec = model(api, baseUrl=base, maxTokens=120, **extra)
    outputs = []
    real_run = case.run

    def run(*argv, **options):
        done = real_run(*argv, **options)
        if argv[0] == PROVIDER:
            assert done.code == 0, (done.code, done.out[-2000:], done.err[-2000:])
        outputs.append(done.out.decode(errors="replace"))
        return done

    diff.recorder, case.run = once, run
    try:
        rust, asm = diff.both(case, spec, history, api_key=api_key, thinking=thinking)
    finally:
        diff.recorder, case.run = original, real_run
    same(diff.differences(rust, asm), "", "the request")
    events = [json.loads(line) for line in outputs[0].split("\n") if line.startswith("{")]
    first = next(event["message"] for event in events
                 if event.get("type") == "message_end" and event["message"]["role"] == "assistant")
    last = json.loads(outputs[-1].split("\n")[-2])
    return comparable(first), comparable(last)


def comparable(message):
    """Without what differs between any two runs."""
    for key in ("timestamp", "durationMs", "finishedAt", "startedAt", "thinkingLevel", "responseId",
                "timeToFirstTokenMs"):
        message.pop(key, None)
    if "errorMessage" in message:
        message["errorMessage"] = re.sub(r"after \d+ ms", "after N ms", message["errorMessage"])
    for part in message["content"]:
        if part["type"] == "toolCall":
            part["id"] = "call" if part["id"] else ""
        if part.get("textSignature"):
            part["textSignature"] = re.sub(r'"id":"[^"]*"', '"id":""', part["textSignature"])
        if part.get("thinkingSignature", "").startswith("{"):
            part["thinkingSignature"] = re.sub(r'"(id|encrypted_content)":"[^"]*"', "", part["thinkingSignature"])
    return message


def shown(message):
    return json.dumps(message, sort_keys=True)


APIS = ("openai-completions", "openai-responses", "anthropic-messages")


def test_server_text_replies_match_rust(case):
    server = Server(case)
    for api in APIS:
        case.work = f"{case.root}/{api}"
        os.makedirs(case.work)
        rust, asm = replies(case, api, server.url)
        same(shown(asm), shown(rust), api)
        assert asm["content"] and asm["stopReason"] != "error", asm


def test_server_tool_calls_match_rust(case):
    server = Server(case, *TOOLS)
    for api in APIS:
        case.work = f"{case.root}/{api}"
        os.makedirs(case.work)
        rust, asm = replies(case, api, server.url)
        same(shown(asm), shown(rust), api)
        assert any(part["type"] == "toolCall" for part in asm["content"]), asm


def test_server_refusals_match_rust(case):
    server = Server(case, "--api-key", "right-key")
    for api in APIS:
        for name, url, key in (("key", server.url, "wrong-key"), ("path", server.url + "/nowhere", "right-key"),
                               ("closed", diff.CLOSED, "right-key")):
            case.work = f"{case.root}/{api}-{name}"
            os.makedirs(case.work)
            rust, asm = replies(case, api, url, api_key=key)
            same(shown(asm), shown(rust), f"{api} {name}")
            assert asm["stopReason"] == "error" and key not in asm["errorMessage"], asm


def test_concurrent_refusals_do_not_crash(case):
    """A transfer that ends while its pipe is drained once used released memory."""
    if not os.path.exists(PROVIDER):
        raise Skip("build/provider is not built")
    request = json.dumps({"model": {"id": "m", "api": "openai-completions", "provider": "t",
                                    "baseUrl": diff.CLOSED}, "messages": [user("hi")], "auth": {"key": "k"}})
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        codes = list(pool.map(lambda _: case.run(PROVIDER, "request", input=request).code, range(400)))
    same(sorted(set(codes)), [0], "exit codes")


def test_server_cancel_stops_curl(case):
    server = Server(case, "-n", "2000", "--ignore-eos")
    for after in (0, 1, 5):
        request = {"model": {"id": "m", "api": "openai-completions", "provider": "t",
                             "baseUrl": server.url + "/v1", "maxTokens": 2000},
                   "messages": [user("hi")], "auth": {"key": "k"}, "cancelAfter": after}
        process = case.start(PROVIDER, "request")
        out, _ = process.communicate(json.dumps(request).encode(), timeout=30)
        lines = [json.loads(line) for line in out.decode().split("\n")[:-1]]
        same(process.returncode, 0, f"cancel after {after}")
        same((lines[-2]["type"], lines[-2]["reason"], lines[-1]["stopReason"]), ("error", "aborted", "aborted"),
             f"cancel after {after}")
        # its process group is empty: curl was stopped and collected
        try:
            os.killpg(process.pid, 0)
            raise AssertionError("curl outlived the request")
        except ProcessLookupError:
            pass

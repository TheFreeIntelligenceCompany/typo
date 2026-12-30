"""Differential request tests: the same history sent by the Rust executable and by the
assembly provider module, compared byte for byte. No server is involved: a PATH entry
named `curl` records what it is given and runs the real curl against a closed port."""
import json
import os
import shutil
import subprocess

from support import ASM, RUST, Skip

PROVIDER = f"{ASM}/build/provider"
CLOSED = "http://127.0.0.1:9"

RECORDER = """#!/bin/sh
n=0
while [ -e "$CAPTURE_DIR/$n.argv" ]; do n=$((n+1)); done
printf '%s\\n' "$@" > "$CAPTURE_DIR/$n.argv"
tee "$CAPTURE_DIR/$n.stdin" | "$REAL_CURL" "$@"
"""


def recorder(case):
    os.makedirs(case.path("bin"), exist_ok=True)
    path = case.write("bin/curl", RECORDER)
    os.chmod(path, 0o755)
    return path


def request_of(capture, n=0):
    """(argv, header lines, body text) of the n-th recorded request."""
    with open(f"{capture}/{n}.argv") as file:
        argv = file.read().split("\n")[:-1]
    with open(f"{capture}/{n}.stdin", "rb") as file:
        config = file.read().decode()
    headers, body = [], None
    for line in config.split("\n"):
        key, _, value = line.partition(" = ")
        value = unquote(value)
        if key == "header":
            headers.append(value)
        elif key == "data-binary":
            if value.startswith("@"):
                body = None
            else:
                body = value
    return argv, headers, body


def unquote(text):
    out, i = [], 1
    escapes = {"n": "\n", "r": "\r", "t": "\t", "v": "\v"}
    while i < len(text) - 1:
        if text[i] == "\\":
            i += 1
            out.append(escapes.get(text[i], text[i]))
        else:
            out.append(text[i])
        i += 1
    return "".join(out)


def session_file(case, messages, session_id):
    stamp = "2026-01-01T00:00:00.000Z"
    lines = [{"type": "session", "version": 3, "id": session_id, "timestamp": stamp, "cwd": case.work}]
    parent = None
    for i, message in enumerate(messages):
        entry = {"type": "message", "id": f"{i:08x}", "parentId": parent, "timestamp": stamp, "message": message}
        parent = entry["id"]
        lines.append(entry)
    return case.write("session.jsonl", "".join(json.dumps(line) + "\n" for line in lines))


def both(case, model, history=(), thinking=None, api_key="test-key", provider="t",
         provider_extra=None, extra_args=(), prompt="go on"):
    """Run both programs on one scenario; return their recorded requests."""
    if not os.path.exists(RUST):
        raise Skip("the Rust reference executable is not built")
    if not os.path.exists(PROVIDER):
        raise Skip("build/provider is not built")
    recorder(case)
    session_id = "0198c0de-1234-7abc-8def-000000000001"
    base = model.get("baseUrl", CLOSED)
    entry = {k: v for k, v in model.items() if k not in ("baseUrl", "api", "provider")}
    config = {"baseUrl": base, "api": model["api"], "apiKey": api_key, "models": [entry],
              **(provider_extra or {})}
    os.makedirs(f"{case.home}/.typo/agent", exist_ok=True)
    with open(f"{case.home}/.typo/agent/models.json", "w") as file:
        json.dump({"providers": {provider: config}}, file)
    with open(f"{case.home}/.typo/agent/settings.json", "w") as file:
        json.dump({"retry": {"enabled": False}}, file)
    captures = {}
    for name in ("rust", "asm"):
        captures[name] = case.path(f"cap-{name}")
        os.makedirs(captures[name], exist_ok=True)

    def env(name):
        return {"PATH": case.path("bin") + ":" + case.env["PATH"], "CAPTURE_DIR": captures[name],
                "REAL_CURL": shutil.which("curl")}

    args = [RUST, "-p", "--mode", "json", "--model", f"{provider}/{model['id']}",
            "--session", session_file(case, list(history), session_id), *extra_args]
    if thinking:
        args += ["--thinking", thinking]
    case.run(*args, prompt, env=env("rust"), timeout=180)
    rust = request_of(captures["rust"])
    body = json.loads(rust[2])

    # what the agent would hand over: the same system prompt, tools and history
    wire = body.get("messages") or body.get("input") or []
    system = ""
    if model["api"] == "anthropic-messages":
        system = "".join(block["text"] for block in body.get("system", []))
    elif wire and wire[0].get("role") in ("system", "developer"):
        system = wire[0]["content"]
        if isinstance(system, list):
            system = "".join(part["text"] for part in system)
    tools = []
    for tool in body.get("tools", []):
        function = dict(tool.get("function") or tool)
        function.pop("type", None)
        if function.pop("strict", None):
            function["constrainedSampling"] = {"type": "json_schema", "strict": True}
        if "input_schema" in function:
            function["parameters"] = function.pop("input_schema")
            function.pop("eager_input_streaming", None)
            function.pop("cache_control", None)
        tools.append(function)
    node = {"name": model.get("name", model["id"]), "reasoning": False, "input": ["text"],
            "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0},
            "contextWindow": 128000, "maxTokens": 16384, **model, "provider": provider,
            "baseUrl": base}
    request = {"model": node, "system": system, "tools": tools, "sessionId": session_id,
               "messages": list(history) + [{"role": "user", "content": [{"type": "text", "text": prompt}]}],
               "auth": {"key": api_key}, "thinking": thinking or "medium"}
    done = case.run(PROVIDER, "request", input=json.dumps(request), env=env("asm"), timeout=180)
    assert os.path.exists(f"{captures['asm']}/0.stdin"), done
    return rust, request_of(captures["asm"])


def differences(rust, asm):
    """A readable account of where two requests differ; empty when they are the same."""
    found = []
    if rust[0] != asm[0]:
        found.append(f"argv\n  rust {rust[0]}\n  asm  {asm[0]}")
    if rust[1] != asm[1]:
        found.append(f"headers\n  rust {rust[1]}\n  asm  {asm[1]}")
    a, b = rust[2], asm[2]
    if a != b:
        at = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
        found.append(f"body differs at {at} of {len(a)}/{len(b)}\n"
                     f"  rust ...{a[max(0, at - 150):at + 150]!r}\n  asm  ...{b[max(0, at - 150):at + 150]!r}")
    return "\n".join(found)

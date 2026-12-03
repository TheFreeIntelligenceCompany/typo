#!/usr/bin/env python3
"""Differential edge cases: run official Pi and pi-port on identical inputs.

    parity.py PI RUST [name-filter ...]

Nothing is an expectation: a case fails only when the two binaries differ. Each
case gets a fresh project and agent directory and a local mock provider. Compared
are the exit status, every tool result, what the model is sent back, the final
text, error output and the files left behind. Paths, ids and timing are
normalised. Cases live in parity_cases_*.py next to this file.
"""
import base64
import glob
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "fixtures"))
sys.dont_write_bytecode = True
import mock_llm  # noqa: E402

PORT = mock_llm.start()
URL = f"http://127.0.0.1:{PORT}"


class Case:
    def __init__(self, name, prompt=None, calls=None, raw=None, sse=None, files=None, args=(),
                 settings=None, setup=None, stdin="", mode="json", env=None, agent_files=None,
                 timeout=60, compare_stderr=True, model=None, session=None, api="openai-completions",
                 params=False, provider=None):
        if calls is not None:
            prompt = "CALL " + json.dumps(calls)
        if raw is not None:
            prompt = "RAW " + json.dumps(raw)
        if sse is not None:
            prompt = "SSE " + json.dumps(sse)
        self.__dict__.update(name=name, prompt=prompt, files=files or {}, args=list(args),
                             settings=settings or {}, setup=setup, stdin=stdin, mode=mode,
                             env=env or {}, agent_files=agent_files or {}, timeout=timeout,
                             compare_stderr=compare_stderr, model=model or {}, session=session, api=api,
                             params=params, provider=provider or {})


def write(base, files):
    for name, content in files.items():
        path = base / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(content, bytes):
            path.write_bytes(content)
        else:
            path.write_text(content, newline="")


def snapshot(base):
    found = {}
    for path in sorted(base.rglob("*")):
        name = str(path.relative_to(base))
        if path.is_symlink():
            found[name] = "-> " + os.readlink(path)
        elif path.is_file():
            try:
                data = path.read_bytes()
            except OSError:
                found[name] = "<unreadable>"
                continue
            text = data[:400].decode("utf-8", "backslashreplace")
            found[name] = [len(data), oct(path.stat().st_mode & 0o777), text]
    return found


def normalise(value, root):
    if isinstance(value, dict):
        return {k: normalise(v, root) for k, v in value.items()}
    if isinstance(value, list):
        return [normalise(v, root) for v in value]
    if isinstance(value, str):
        for prefix in (str(root.resolve()), str(root)):
            value = value.replace(prefix, "<ROOT>")
        value = re.sub(r"/(?:private/)?(?:var/folders/[^ \n\]\"']*|tmp)/pi-(?:bash|port)[-\w]*\.(?:log|txt)",
                       "<FULL-OUTPUT>", value)
        value = re.sub(r"(?:Took|took|after) [\d.]+ ?s(?:econds)?\b", "<DURATION>", value)
        # Each build points at the docs beside its own executable.
        value = re.sub(r"(?:/private/tmp/pi-v100-darwin-reference/pi|/Users/[^ \n]*?/target/dogfood/[^/ \n]+)(?=/(?:docs|examples|README))",
                       "<INSTALL>", value)
        value = value.replace("pi-port", "pi")
    return value


def run(binary, case, directory):
    root = Path(directory)
    project, agent, home = root / "project", root / "agent", root / "home"
    for path in (project, agent, home):
        path.mkdir(parents=True)
    write(project, case.files)
    model = dict({"id": "echo", "contextWindow": 200000, "maxTokens": 4096}, **case.model)
    base = URL if case.api == "anthropic-messages" else URL + "/v1"
    provider = dict({"baseUrl": base, "api": case.api, "apiKey": "mock-key", "models": [model]}, **case.provider)
    (agent / "models.json").write_text(json.dumps({"providers": {"mock": provider}}))
    settings = dict({"defaultProvider": "mock", "defaultModel": model["id"],
                     "retry": {"enabled": False}}, **case.settings)
    (agent / "settings.json").write_text(json.dumps(settings))
    write(agent, case.agent_files)
    if case.setup:
        case.setup(project)
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin:" + os.path.dirname(shutil.which("node")),
           "HOME": str(home), "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1",
           "LANG": "en_US.UTF-8", "TMPDIR": os.environ.get("TMPDIR", "/tmp"), **case.env}
    mock_llm.LOG.clear()
    mock_llm.HITS.clear()
    command = [binary, "--offline", "--approve", *case.args]
    saved = None
    if case.session is None:
        command.insert(1, "--no-session")
    else:
        # A stored session: raw lines, with {cwd} replaced by this project.
        saved = root / "session.jsonl"
        lines = [line if isinstance(line, str) else json.dumps(line) for line in case.session]
        saved.write_text("".join(line.replace("{cwd}", str(project)) + "\n" for line in lines))
        command += ["--session", str(saved)]
    if case.mode in ("json", "rpc"):
        command += ["--mode", case.mode]
    if case.prompt is not None:
        command += ["-p", case.prompt]
    try:
        done = subprocess.run(command, cwd=project, env=env, input=case.stdin.encode(),
                              capture_output=True, timeout=case.timeout)
        status, out, err = done.returncode, done.stdout, done.stderr
    except subprocess.TimeoutExpired as expired:
        status, out, err = "timeout", expired.stdout or b"", expired.stderr or b""
    out, err = out.decode("utf-8", "backslashreplace"), err.decode("utf-8", "backslashreplace")
    record = {"exit": status}
    if case.mode == "json":
        results, text = [], []
        for line in out.split("\n"):
            if not line.startswith("{"):
                continue
            event = json.loads(line)
            if event.get("type") == "tool_execution_end":
                result = event.get("result") or {}
                if not isinstance(result, dict):
                    result = {"content": result}
                content = result.get("content", [])
                if isinstance(content, list):
                    content = [(c.get("text") if c.get("type") == "text" else c.get("type"))
                               if isinstance(c, dict) else c for c in content]
                results.append({"tool": event.get("toolName"), "error": event.get("isError"),
                                "content": content})
            if event.get("type") == "message_end" and event["message"].get("role") == "assistant":
                message = event["message"]
                blocks = message.get("content", [])
                if isinstance(blocks, list):
                    blocks = [(c.get("text") or c.get("arguments")) if isinstance(c, dict) else c
                              for c in blocks if not isinstance(c, dict) or c.get("type") != "thinking"]
                text.append({"stop": message.get("stopReason"), "error": message.get("errorMessage"),
                             "content": blocks})
        record["tools"] = sorted(results, key=lambda r: json.dumps(r, sort_keys=True))
        record["assistant"] = text[-1] if text else None
    elif case.mode == "rpc":
        # Replies are matched by position of arrival; event order is part of the contract.
        replies = []
        for line in out.split("\n"):
            if line.startswith("{"):
                value = json.loads(line)
                if value.get("type") == "response":
                    if isinstance(value.get("data"), dict):
                        for key in ("sessionId", "sessionFile", "path"):
                            value["data"].pop(key, None)
                    replies.append(value)
        record["replies"] = sorted(replies, key=lambda r: (str(r.get("id")), json.dumps(r, sort_keys=True)))
    else:
        record["stdout"] = out
    sent = []
    bodies = [e["body"] for e in mock_llm.LOG if "body" in e]
    if bodies:
        for message in bodies[-1].get("messages") or bodies[-1].get("input") or []:
            # The system prompt names each product; everything else must agree.
            if message.get("role") not in ("system", "developer"):
                sent.append(message)
    record["sent_to_model"] = sent
    record["requests"] = len(bodies)
    if case.compare_stderr:
        record["stderr"] = err.strip()
    record["files"] = snapshot(project)
    if case.params:
        entries = [e for e in mock_llm.LOG if "body" in e]
        if entries:
            first = entries[0]
            body = first["body"]
            skip = ("messages", "input", "system", "tools", "instructions")
            params = {k: v for k, v in body.items() if k not in skip}
            params["path"] = first["path"]
            # Where cache markers sit matters even though the prompt text differs.
            system = body.get("system") or body.get("instructions")
            if isinstance(system, list):
                params["system_blocks"] = [{k: v for k, v in block.items() if k != "text"} for block in system]
            params["tools"] = [{k: v for k, v in tool.items() if k not in ("description", "parameters", "input_schema")}
                               if "function" not in tool else
                               {k: v for k, v in tool.items() if k != "function"} | {"function": {
                                   k: v for k, v in tool["function"].items() if k not in ("description", "parameters")}}
                               for tool in body.get("tools", [])]
            params["schemas"] = {(tool.get("function") or tool).get("name"):
                                 (tool.get("function") or tool).get("parameters") or tool.get("input_schema")
                                 for tool in body.get("tools", [])}
            ignore = ("host", "content-length", "user-agent", "connection", "accept-encoding", "accept-language",
                      "sec-fetch-mode")
            params["headers"] = {k: v for k, v in first["headers"].items()
                                 if k not in ignore and not k.startswith("x-stainless")}
            text = json.dumps(params, sort_keys=True)
            text = re.sub(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", "<UUID>", text)
            record["params"] = json.loads(text)
    if saved is not None and saved.exists():
        entries = []
        for line in saved.read_text(errors="backslashreplace").split("\n"):
            try:
                value = json.loads(line)
                entries.append([value.get("type"), (value.get("message") or {}).get("role")]
                               if isinstance(value, dict) else ["non-object"])
            except ValueError:
                entries.append(["unparsed", line[:40]] if line else ["blank"])
        record["session"] = entries
    return normalise(record, root)


def load_cases():
    cases = []
    for path in sorted(glob.glob(str(HERE / "parity_cases_*.py"))):
        spec = importlib.util.spec_from_file_location(Path(path).stem, path)
        module = importlib.util.module_from_spec(spec)
        module.Case = Case
        spec.loader.exec_module(module)
        cases.extend(module.CASES)
    names = [c.name for c in cases]
    assert len(names) == len(set(names)), "duplicate case names"
    return cases


def brief(value, limit=700):
    text = json.dumps(value, ensure_ascii=False)
    text = text.encode("utf-8", "backslashreplace").decode()
    return text if len(text) <= limit else text[:limit] + f"... ({len(text)} chars)"


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    binaries = [str(Path(p).resolve(strict=True)) for p in sys.argv[1:3]]
    filters = sys.argv[3:]
    cases = [c for c in load_cases() if not filters or any(f in c.name for f in filters)]
    different = []
    base = Path(tempfile.mkdtemp(prefix="parity-"))
    try:
        for case in cases:
            records = []
            for index, binary in enumerate(binaries):
                # Same relative layout for both, so path lengths match.
                directory = base / f"{index}" / case.name
                records.append(run(binary, case, directory))
                for path in directory.rglob("*"):
                    if not path.is_symlink():
                        try:
                            path.chmod(path.stat().st_mode | 0o700)
                        except OSError:
                            pass
            left, right = records
            if left == right:
                print("same  ", case.name, flush=True)
                continue
            different.append(case.name)
            print("DIFFER", case.name, flush=True)
            for key in sorted(set(left) | set(right)):
                if left.get(key) != right.get(key):
                    print(f"    {key}\n      pi   {brief(left.get(key))}\n      rust {brief(right.get(key))}")
    finally:
        shutil.rmtree(base, ignore_errors=True)
    print(f"{len(cases) - len(different)} same, {len(different)} different of {len(cases)}")
    return int(bool(different))


if __name__ == "__main__":
    sys.exit(main())

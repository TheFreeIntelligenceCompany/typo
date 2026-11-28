#!/usr/bin/env python3
"""Compare extension-created grep/find tool behavior against Pi 1.0.0.

Usage: python3 tests/reference/extension-managed-search.py PI_BINARY RUST_BINARY

The fixture registers Pi's own grep/find definitions under new names, so the
comparison covers the extension tool path in print and RPC mode:

  cold       no cached rg/fd, offline -> both tools fail with the reference
             "could not be downloaded" message and nothing is installed
  cached     fake rg/fd in the agent `bin/` cache, still offline -> both the
             native and the extension tools run from the cache
  async      same as `cached` with the tools registered after an await

Every phase passes `--offline` so no test reaches the network. The online
download path is covered end-to-end by `tests/tools_manager.rs`, whose fake
curl serves the release assets to the Rust updater.
"""
import http.server
import json
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

FIXTURE = Path(__file__).resolve().parent.parent / "fixtures" / "extension_managed_search.mjs"

RG_STUB = r"""#!/bin/sh
printf '%s\n' '{"type":"match","data":{"path":{"text":"sample.txt"},"line_number":1,"lines":{"text":"needle\n"}}}'
"""

FD_STUB = """#!/bin/sh
printf '%s\\n' 'sample.txt'
"""

CALLS = [
    ("jsgrep", {"pattern": "needle", "path": "sample.txt"}),
    ("jsfind", {"pattern": "*.txt"}),
    ("grep", {"pattern": "needle", "path": "sample.txt"}),
]
ERRORS = {
    "jsgrep": "ripgrep (rg) is not available and could not be downloaded",
    "grep": "ripgrep (rg) is not available and could not be downloaded",
    "jsfind": "fd is not available and could not be downloaded",
}
RESULTS = {"jsgrep": "sample.txt:1: needle", "grep": "sample.txt:1: needle",
           "jsfind": "sample.txt"}


class Provider(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        if Provider.answered:
            delta, finish = {"content": "done"}, "stop"
        else:
            Provider.answered = True
            delta = {"tool_calls": [
                {"index": i, "id": tool, "type": "function",
                 "function": {"name": tool, "arguments": json.dumps(args)}}
                for i, (tool, args) in enumerate(CALLS)
            ]}
            finish = "tool_calls"
        chunk = json.dumps({"choices": [{"delta": delta, "finish_reason": finish}]})
        body = f"data: {chunk}\n\ndata: [DONE]\n\n".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def write_stub(path, text):
    path.write_text(text)
    path.chmod(0o755)


def prepare(root, cached):
    agent, project, path = (root / name for name in ("agent", "project", "path"))
    for directory in (agent, project, path):
        directory.mkdir()
    for tool in (() if os.name == "nt" else ("tar", "gzip", "sh", "bash", "node", "curl")):
        if source := shutil.which(tool):
            (path / tool).symlink_to(source)
    (project / "sample.txt").write_text("needle\n")
    provider = {"api": "openai-completions", "baseUrl": f"http://127.0.0.1:{Provider.port}/v1",
                "apiKey": "fixture", "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}]}
    (agent / "models.json").write_text(json.dumps({"providers": {"local": provider}}))
    if cached:
        bin_dir = agent / "bin"
        bin_dir.mkdir()
        write_stub(bin_dir / ("rg.exe" if os.name == "nt" else "rg"), RG_STUB)
        write_stub(bin_dir / ("fd.exe" if os.name == "nt" else "fd"), FD_STUB)
    env = {"HOME": str(root), "PATH": str(path), "PI_CODING_AGENT_DIR": str(agent),
           "PI_SKIP_VERSION_CHECK": "1", "NO_PROXY": "127.0.0.1"}
    if os.name == "nt":
        for key in ("SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP"):
            if key in os.environ:
                env[key] = os.environ[key]
        env["PATH"] = str(Path(env["SystemRoot"]) / "System32")
        env["USERPROFILE"] = str(root)
    return agent, project, env


def collect(frames):
    results = {}
    for frame in frames:
        if frame.get("type") == "message_end" and frame.get("message", {}).get("role") == "toolResult":
            message = frame["message"]
            content = message.get("content") or [{}]
            results[message["toolName"]] = (message["isError"], content[0].get("text", ""))
    return results


def run_print(binary, root):
    agent, project, env = prepare(root, cached=bool(Provider.cached))
    env["MANAGED_SEARCH_ASYNC"] = "1" if Provider.asynchronous else "0"
    run = subprocess.run([binary, "--offline", "--mode", "json", "--no-session",
                          "--provider", "local", "--model", "test", "--tools", "grep,jsgrep,jsfind",
                          "-e", str(FIXTURE), "hello"],
                         cwd=project, env=env, stdin=subprocess.DEVNULL,
                         capture_output=True, text=True, timeout=120)
    if run.returncode != 0:
        raise RuntimeError(f"print process failed: {run.stderr[:2000]}")
    return collect([json.loads(line) for line in run.stdout.splitlines() if line.strip()]), agent


def run_rpc(binary, root):
    agent, project, env = prepare(root, cached=bool(Provider.cached))
    env["MANAGED_SEARCH_ASYNC"] = "1" if Provider.asynchronous else "0"
    process = subprocess.Popen([binary, "--offline", "--mode", "rpc", "--no-session",
                                "--provider", "local", "--model", "test", "--tools", "grep,jsgrep,jsfind",
                                "-e", str(FIXTURE)],
                               cwd=project, env=env, stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    output = queue.Queue()
    threading.Thread(target=lambda: [output.put(json.loads(line)) for line in process.stdout],
                     daemon=True).start()
    frames = []
    try:
        process.stdin.write(json.dumps({"type": "prompt", "message": "go", "id": "prompt"}) + "\n")
        process.stdin.flush()
        while True:
            frame = output.get(timeout=60)
            frames.append(frame)
            if frame.get("type") == "agent_end":
                break
    finally:
        process.stdin.close()
        process.wait(timeout=30)
        stderr = process.stderr.read()
    if process.returncode != 0:
        raise RuntimeError(f"RPC process failed: {stderr[:2000]}")
    return collect(frames), agent


def verify(binary, port, root, mode, cached, asynchronous):
    Provider.port = port
    Provider.cached = cached
    Provider.asynchronous = asynchronous
    Provider.answered = False
    run = run_print if mode == "print" else run_rpc
    results, agent = run(binary, root)
    expected = ({name: (False, text) for name, text in RESULTS.items()} if cached
                else {name: (True, text) for name, text in ERRORS.items()})
    assert results == expected, (mode, cached, asynchronous, results)
    installed = [agent / "bin" / (name + (".exe" if os.name == "nt" else ""))
                 for name in ("rg", "fd")]
    if cached:
        assert all(path.is_file() for path in installed), installed
    else:
        assert not any(path.exists() for path in installed), installed
    print(f"{Path(binary).name} {mode} cached={cached} async={asynchronous} passed", flush=True)


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for argument in sys.argv[1:]:
                binary = str(Path(argument).resolve())
                for mode in ("print", "rpc"):
                    for cached in (False, True):
                        for asynchronous in ((False, True) if cached else (False,)):
                            with tempfile.TemporaryDirectory() as tmp:
                                verify(binary, server.server_port, Path(tmp), mode, cached, asynchronous)
        finally:
            server.shutdown()

#!/usr/bin/env python3
"""Exercise the official release downloads and cache in an isolated agent home.

Run with paths to the official Pi and Rust executables. Only the first online
search uses GitHub. All model responses come from a loopback HTTP fixture.
"""
import http.server
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading


# GitHub allows 60 anonymous API calls an hour per address, and hosted runners share addresses.
# The token goes only to the API. A failed call is logged, since Typo's tools do not say why.
CURL = """#!/bin/sh
api=
for arg; do case "$arg" in https://api.github.com/*) api=1; url=$arg;; http*) url=$arg;; esac; done
if [ -n "$api" ] && [ -n "$GITHUB_TOKEN" ]; then set -- "$@" --header "Authorization: Bearer $GITHUB_TOKEN"; fi
%s "$@"
status=$?
[ $status = 0 ] || echo "curl exit $status: $url" >> "$HOME/curl.log"
exit $status
"""

CALLS = [("grep", {"pattern": "needle", "path": "sample.txt"}),
         ("find", {"pattern": "*.txt"})]


class Provider(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if any(m["role"] == "tool" for m in request["messages"]):
            delta, finish = {"content": "done"}, "stop"
        else:
            delta = {"tool_calls": [
                {"index": i, "id": tool, "type": "function",
                 "function": {"name": tool, "arguments": json.dumps(args)}}
                for i, (tool, args) in enumerate(CALLS)
            ]}
            finish = "tool_calls"
        chunk = json.dumps({"choices": [{"delta": delta, "finish_reason": finish}]})
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        self.wfile.write(f"data: {chunk}\n\ndata: [DONE]\n\n".encode())

    def log_message(self, *_):
        pass


def verify(binary, port, root):
    agent, project, path = (root / name for name in ("agent", "project", "path"))
    for directory in (agent, project, path):
        directory.mkdir()
    for tool in (() if os.name == "nt" else ("curl", "tar", "gzip", "sh", "bash", "git", "node")):
        if source := shutil.which(tool):
            if tool == "curl":
                (path / tool).write_text(CURL % shlex.quote(source))
                (path / tool).chmod(0o755)
            else:
                (path / tool).symlink_to(source)
    (project / "sample.txt").write_text("needle\n")
    provider = {"api": "openai-completions", "baseUrl": f"http://127.0.0.1:{port}/v1",
                "apiKey": "fixture", "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}]}
    (agent / "models.json").write_text(json.dumps({"providers": {"local": provider}}))
    env = {"HOME": str(root), "PATH": str(path), "PI_CODING_AGENT_DIR": str(agent),
           "PI_SKIP_VERSION_CHECK": "1", "NO_PROXY": "127.0.0.1",
           "GITHUB_TOKEN": os.environ.get("GITHUB_TOKEN", "")}
    if os.name == "nt":
        for key in ("SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP"):
            if key in os.environ:
                env[key] = os.environ[key]
        env["PATH"] = str(Path(env["SystemRoot"]) / "System32")
        env["USERPROFILE"] = str(root)
    expected_errors = {"grep": "ripgrep (rg) is not available and could not be downloaded",
                       "find": "fd is not available and could not be downloaded"}
    for phase in ("offline-empty", "download", "offline-cached"):
        flags = [] if phase == "download" else ["--offline"]
        run = subprocess.run([binary, *flags, "--mode", "json", "--no-session",
                              "--provider", "local", "--model", "test", "--tools", "grep,find", "hello"],
                             cwd=project, env=env, stdin=subprocess.DEVNULL,
                             capture_output=True, text=True, timeout=150, check=True)
        results = {}
        for line in run.stdout.splitlines():
            event = json.loads(line)
            msg = event.get("message", {})
            if event["type"] == "message_end" and msg.get("role") == "toolResult":
                results[msg["toolName"]] = (msg["isError"], msg["content"][0]["text"])
        expected = ({k: (True, v) for k, v in expected_errors.items()} if phase == "offline-empty"
                    else {"grep": (False, "sample.txt:1: needle"), "find": (False, "sample.txt")})
        log = root / "curl.log"
        assert results == expected, (binary, phase, results, run.stderr, log.read_text() if log.exists() else "")
        installed = [agent / "bin" / (tool + (".exe" if os.name == "nt" else "")) for tool in ("rg", "fd")]
        assert all(os.access(p, os.X_OK) == (phase != "offline-empty") for p in installed)
        if phase == "download":
            versions = [subprocess.check_output([p, "--version"], text=True).splitlines()[0] for p in installed]
            print(f"{binary} installed {', '.join(versions)}", flush=True)
        print(f"{binary} {phase} passed", flush=True)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("Usage: managed-search.py BINARY [BINARY ...]")
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for argument in sys.argv[1:]:
                with tempfile.TemporaryDirectory() as tmp:
                    verify(str(Path(argument).resolve()), server.server_port, Path(tmp))
        finally:
            server.shutdown()

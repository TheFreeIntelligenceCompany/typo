#!/usr/bin/env python3
"""Compare default tool concurrency in Pi 1.0 and the Rust CLI.

Usage: python3 tests/reference/parallel-tool-comparison.py PI_BINARY RUST_BINARY
Add optional scenario names (for example, trio or trio-nested) to compare only
those cases. Both binary paths must be absolute. The loopback provider drives
the requested calls; trio scenarios mix builtins, MCP, and extension tools to
compare dispatch and progress ordering. Concurrent completion order is
normalized for scenarios where Pi itself varies it between runs.
"""

import http.server
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import time


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}


def run(binary, scenario):
    with tempfile.TemporaryDirectory() as temporary:
        root = pathlib.Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        requests = []
        multi_peer = scenario.startswith("mcp-peers")
        mixed_mcp = scenario.startswith("mcp-cross-")
        http_mcp = scenario.startswith("mcp-http")
        cross_transport = scenario == "mcp-http-cross-transport"
        parallel_script = scenario.startswith("codemode-parallel")
        parallel_script_mcp = scenario.startswith("codemode-parallel-mcp")
        intrascript = scenario.startswith("codemode-intrascript")
        intrascript_mcp = scenario == "codemode-intrascript-mcp"
        intrascript_sequential = scenario == "codemode-intrascript-sequential"
        script_cancel = scenario == "codemode-parallel-mcp-cancel"
        resource_script = scenario.startswith("codemode-resource-")
        http_resource = scenario == "mcp-http-resource-parallel"
        direct_resource = scenario == "mcp-resource-parallel" or http_resource
        resource_pages = scenario == "codemode-resource-pages"
        http_timeout = scenario == "mcp-http-timeout"
        http_resume = scenario.startswith("mcp-http-resume")
        http_resume_single = scenario == "mcp-http-resume-no-id-single"
        resume_session = None if scenario == "mcp-http-resume-404-anonymous" else "resume-fixture"
        resume_id = None if "-no-id" in scenario else "" if scenario.endswith("-empty") else "incomplete"
        resume_status = {
            "mcp-http-resume-403": 403, "mcp-http-resume-404": 404,
            "mcp-http-resume-404-anonymous": 404, "mcp-http-resume-405": 405,
            "mcp-http-resume-501": 501, "mcp-http-resume-503": 503,
        }.get(scenario)
        trio = scenario.startswith("trio")
        trio_script = scenario == "trio-script"
        expect_recovery = scenario == "mcp-timeout" or http_timeout or scenario == "trio-deadline"
        fast_finished = threading.Event()
        cancellation_seen = threading.Event()
        slow_request_id = None
        slow_posts = 0
        resumed_from = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if self.path == "/mcp" and http_mcp:
                    self.do_mcp(request)
                    return
                requests.append(request)
                if len(requests) == 1:
                    calls = [
                        {
                            "index": index,
                            "id": call_id,
                            "type": "function",
                            "function": {
                                "name": ("ls" if scenario == "mixed" and index == 1 else "read" if scenario == "read" and index == 1 else "bash") if scenario in ("builtin", "mixed", "read") else ("bash" if scenario.startswith("cross") and index == 0 else "probe"),
                                "arguments": json.dumps(({"path": "." if scenario == "mixed" else "sample.txt"} if scenario in ("mixed", "read") and index == 1 else {"command": command}) if scenario in ("builtin", "mixed", "read") or (scenario.startswith("cross") and index == 0) else {"delay": delay}),
                            },
                        }
                        for index, (call_id, command, delay) in enumerate(
                            [("slow", "sleep 0.7; printf slow", 700), ("fast", "printf fast", 0)]
                        )
                    ]
                    if scenario == "mutations":
                        calls = [
                            {"index": 0, "id": "slow", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "target.txt", "content": "first"})}},
                            {"index": 1, "id": "fast", "type": "function", "function": {"name": "edit", "arguments": json.dumps({"path": "target.txt", "edits": [{"oldText": "first", "newText": "second"}]})}},
                        ]
                    if scenario == "write-parallel":
                        calls = [
                            {"index": 0, "id": "slow", "type": "function", "function": {"name": "bash", "arguments": json.dumps({"command": "sleep 0.7; printf slow"})}},
                            {"index": 1, "id": "fast", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "target.txt", "content": "written"})}},
                        ]
                    if scenario == "mutations-symlink":
                        calls = [
                            {"index": 0, "id": "one", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "target.txt", "content": "first"})}},
                            {"index": 1, "id": "two", "type": "function", "function": {"name": "edit", "arguments": json.dumps({"path": "alias.txt", "edits": [{"oldText": "first", "newText": "second"}]})}},
                            {"index": 2, "id": "three", "type": "function", "function": {"name": "edit", "arguments": json.dumps({"path": "./target.txt", "edits": [{"oldText": "second", "newText": "third"}]})}},
                        ]
                    if scenario == "mutations-symlinked-dir":
                        calls = [
                            {"index": 0, "id": "one", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "real/target.txt", "content": "first"})}},
                            {"index": 1, "id": "two", "type": "function", "function": {"name": "edit", "arguments": json.dumps({"path": "linked/target.txt", "edits": [{"oldText": "first", "newText": "second"}]})}},
                        ]
                    if scenario == "mutations-nested":
                        source = ('await Promise.all([tools.write({path:"target.txt",content:"first"}), '
                                  'tools.edit({path:"alias.txt",edits:[{oldText:"first",newText:"second"}]})]); text("done");')
                        calls = [{"index": 0, "id": "script", "type": "function", "function": {
                            "name": "codemode", "arguments": json.dumps({"code": source}),
                        }}]
                    if scenario == "mutations-cross":
                        source = 'await tools.edit({path:"alias.txt",edits:[{oldText:"first",newText:"second"}]}); text("edited");'
                        calls = [
                            {"index": 0, "id": "one", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "target.txt", "content": "first"})}},
                            {"index": 1, "id": "script", "type": "function", "function": {"name": "codemode", "arguments": json.dumps({"code": source})}},
                        ]
                    if scenario == "mutations-errors":
                        calls = [
                            {"index": 0, "id": "write-dir", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "folder", "content": "x"})}},
                            {"index": 1, "id": "edit-missing", "type": "function", "function": {"name": "edit", "arguments": json.dumps({"path": "missing.txt", "edits": [{"oldText": "first", "newText": "second"}]})}},
                            {"index": 2, "id": "shell", "type": "function", "function": {"name": "bash", "arguments": json.dumps({"command": "printf fast"})}},
                        ]
                    if trio:
                        wait = ("i=0; while [ \"$i\" -lt 40 ]; do "
                                "if [ -f fast-called ]; then sleep 0.15; printf slow; exit; fi; "
                                "sleep 0.05; i=$((i+1)); done; printf sibling-missing")
                        if trio_script:
                            source = f'text((await tools.bash({json.dumps({"command": wait})})).output);'
                            calls = [
                                {"index": 0, "id": "script", "type": "function", "function": {"name": "codemode", "arguments": json.dumps({"code": source})}},
                                {"index": 1, "id": "ext", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0})}},
                                {"index": 2, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                        elif scenario == "trio-sequential":
                            calls = [
                                {"index": 0, "id": "seq", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0})}},
                                {"index": 1, "id": "shell", "type": "function", "function": {"name": "bash", "arguments": json.dumps({"command": "touch fast-called; printf fast"})}},
                                {"index": 2, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                        elif scenario == "trio-deadline":
                            calls = [
                                {"index": 0, "id": "slow", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "slow"})}},
                                {"index": 1, "id": "shell", "type": "function", "function": {"name": "bash", "arguments": json.dumps({"command": "printf fast"})}},
                                {"index": 2, "id": "ext", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0})}},
                                {"index": 3, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                        elif scenario == "trio-reverse":
                            # MCP is prepared first, but its request cannot start until the
                            # extension entry has run its synchronous prefix.
                            calls = [
                                {"index": 0, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                                {"index": 1, "id": "ext", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0})}},
                            ]
                        elif scenario == "trio-async-yield":
                            # The entry yields before its first progress update; the MCP
                            # sibling must proceed while the extension is suspended.
                            calls = [
                                {"index": 0, "id": "ext", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0, "yieldFirst": 120})}},
                                {"index": 1, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                        elif scenario == "trio-nested":
                            # A nested host call starts after every entry, and the parent
                            # extension keeps running while it waits for the result.
                            calls = [
                                {"index": 0, "id": "ext", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0, "nested": True})}},
                                {"index": 1, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                        elif scenario == "trio-async-nested":
                            # The entry yields before starting a nested host call, so the
                            # MCP sibling runs while the parent is suspended.
                            calls = [
                                {"index": 0, "id": "ext", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0, "yieldFirst": 50, "nested": True})}},
                                {"index": 1, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                        elif scenario == "trio-two-extensions":
                            # Two extension entries share the host; their synchronous
                            # prefixes still run in call order.
                            calls = [
                                {"index": 0, "id": "one", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0})}},
                                {"index": 1, "id": "two", "type": "function", "function": {"name": "probe", "arguments": json.dumps({"delay": 0})}},
                                {"index": 2, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                        else:
                            probe_id, probe_args = ("ext", {"delay": 0})
                            if scenario == "trio-invalid":
                                probe_id, probe_args = "invalid", {"delay": "bad"}
                            elif scenario == "trio-failure":
                                probe_id = "boom"
                            calls = [
                                {"index": 0, "id": "slow", "type": "function", "function": {"name": "bash", "arguments": json.dumps({"command": wait})}},
                                {"index": 1, "id": probe_id, "type": "function", "function": {"name": "probe", "arguments": json.dumps(probe_args)}},
                                {"index": 2, "id": "mcp", "type": "function", "function": {"name": "mcp__docs__probe", "arguments": json.dumps({"label": "fast"})}},
                            ]
                    if scenario == "mutations-dotdot":
                        calls = [
                            {"index": 0, "id": "one", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "sub/../target.txt", "content": "first"})}},
                            {"index": 1, "id": "two", "type": "function", "function": {"name": "edit", "arguments": json.dumps({"path": "target.txt", "edits": [{"oldText": "first", "newText": "second"}]})}},
                            {"index": 2, "id": "three", "type": "function", "function": {"name": "edit", "arguments": json.dumps({"path": str(root / "target.txt"), "edits": [{"oldText": "second", "newText": "third"}]})}},
                        ]
                    if scenario == "cross-unknown":
                        calls = [
                            {"index": index, "id": call_id, "type": "function", "function": {
                                "name": name, "arguments": json.dumps(args),
                            }}
                            for index, (call_id, name, args) in enumerate((
                                ("slow", "bash", {"command": "sleep 0.5; printf slow"}),
                                ("unknown", "missing_probe", {}),
                                ("fast", "bash", {"command": "printf fast"}),
                            ))
                        ]
                    if scenario == "codemode-nested" or parallel_script or intrascript or resource_script:
                        if scenario == "codemode-nested":
                            source = ('text(await tools.read({path:"sample.txt"})); '
                                      'text(await tools.bash({command:"printf one; sleep 0.3; printf two"})); '
                                      'await tools.read({path:"missing.txt"});')
                        elif resource_script:
                            if resource_pages:
                                source = ('const result = await tools.list_mcp_resources({}); '
                                          'text(result.resources.map(r => r.name).join(","));')
                            else:
                                source = ('const result = await tools.read_mcp_resource({server:"docs",uri:"fixture://first"}); '
                                          'text(result.contents[0].text);')
                        elif parallel_script_mcp:
                            source = 'text(await tools.mcp__docs__probe({label:"slow"})); text("overlapped");'
                            if script_cancel:
                                source = '// @options: {"timeout_ms":800}\n' + source
                        elif intrascript_mcp:
                            source = ('const results = await Promise.all([tools.mcp__docs__probe({label:"slow"}), '
                                      'tools.mcp__docs__probe({label:"fast"})]); text(results.map(r => r.content[0].text).join(","));')
                        else:
                            command = ('i=0; while [ "$i" -lt 40 ]; do '
                                       'if [ -f sibling-called ]; then sleep 0.15; printf overlapped; exit; fi; '
                                       'sleep 0.05; i=$((i+1)); done; printf sibling-missing')
                            if intrascript:
                                source = (f'const slow = tools.bash({json.dumps({"command": command})}); '
                                          'await tools.bash({command:"printf ready"}); '
                                          'const output = await Promise.all([slow, '
                                          'tools.bash({command:"touch sibling-called; printf released"})]); '
                                          'text(output[0].output);')
                            else:
                                source = f'text((await tools.bash({json.dumps({"command": command})})).output);'
                        calls = [{"index": 0, "id": "script", "type": "function", "function": {
                            "name": "codemode", "arguments": json.dumps({"code": source}),
                        }}]
                        if parallel_script or resource_script:
                            sibling_name = "bash"
                            sibling_args = {"command": "touch sibling-called; printf sibling"}
                            if scenario == "codemode-parallel-scripts":
                                sibling_name = "codemode"
                                sibling_args = {"code": 'text(await tools.bash({command:"touch sibling-called; printf sibling"}));'}
                            elif parallel_script_mcp or resource_script:
                                sibling_name = "mcp__docs__probe"
                                sibling_args = {"label": "fast"}
                            calls.append({"index": 1, "id": "sibling", "type": "function", "function": {
                                "name": sibling_name, "arguments": json.dumps(sibling_args),
                            }})
                        elif intrascript_sequential:
                            calls.append({"index": 1, "id": "sibling", "type": "function", "function": {
                                "name": "sequential_probe", "arguments": "{}",
                            }})
                    if scenario.startswith("mcp"):
                        tool_inputs = [("slow", {"label": "slow"}), ("fast", {"label": "fast"})]
                        if scenario == "mcp-invalid":
                            tool_inputs.insert(1, ("invalid", {}))
                        elif scenario == "mcp-hooks" or scenario.startswith("mcp-result-hooks"):
                            tool_inputs.insert(1, ("blocked", {"label": "blocked"}))
                        elif scenario == "mcp-disconnect-single" or http_resume_single:
                            tool_inputs = tool_inputs[:1]
                        calls = [
                            {"index": index, "id": call_id, "type": "function", "function": {
                                "name": f"mcp__{call_id if multi_peer else 'docs'}__probe",
                                "arguments": json.dumps(args)}}
                            for index, (call_id, args) in enumerate(tool_inputs)
                        ]
                        if direct_resource:
                            calls[0]["function"] = {"name": "read_mcp_resource", "arguments": json.dumps({
                                "server": "docs", "uri": "fixture://first",
                            })}
                        if cross_transport:
                            calls[1]["function"]["name"] = "mcp__stdio__probe"
                        if scenario == "mcp-search-parallel":
                            calls[0]["function"] = {"name": "bash", "arguments": json.dumps({
                                "command": "sleep 0.5; printf slow",
                            })}
                            calls[1]["function"] = {"name": "tool_search", "arguments": json.dumps({
                                "query": "probe", "limit": 1,
                            })}
                        if mixed_mcp:
                            if scenario == "mcp-cross-builtin":
                                name = "bash"
                                arguments = {"command": (
                                    "i=0; while [ \"$i\" -lt 40 ]; do "
                                    "if [ -f fast-called ]; then sleep 0.15; printf slow; exit; fi; "
                                    "sleep 0.05; i=$((i+1)); done; printf sibling-missing"
                                )}
                            else:
                                name, arguments = "probe", {}
                            calls[0]["function"] = {"name": name, "arguments": json.dumps(arguments)}
                    if scenario in ("bash-updates", "bash-throttle", "bash-truncation", "bash-byte-truncation"):
                        command = {"bash-updates":"printf one; sleep 0.3; printf two", "bash-throttle":"printf a; sleep 0.02; printf b; sleep 0.02; printf c; sleep 0.2; printf d", "bash-truncation":"i=0; while [ $i -lt 2100 ]; do printf 'line%04d\\n' $i; i=$((i+1)); done; sleep 0.3; printf end", "bash-byte-truncation":"printf '%060000d' 0; sleep 0.3; printf end"}[scenario]
                        calls = [
                            {"index": 0, "id": "slow", "type": "function", "function": {"name": "bash", "arguments": json.dumps({"command": command})}},
                            {"index": 1, "id": "fast", "type": "function", "function": {"name": "bash", "arguments": json.dumps({"command": "printf fast"})}},
                        ]
                    chunk = {"choices": [{"index": 0, "delta": {"tool_calls": calls}, "finish_reason": "tool_calls"}]}
                elif expect_recovery and len(requests) == 2:
                    call = {"index": 0, "id": "recovery", "type": "function", "function": {
                        "name": "mcp__docs__probe", "arguments": json.dumps({"label": "recovery"})}}
                    chunk = {"choices": [{"index": 0, "delta": {"tool_calls": [call]}, "finish_reason": "tool_calls"}]}
                else:
                    chunk = {"choices": [{"index": 0, "delta": {"content": "done"}, "finish_reason": "stop"}]}
                body = ("data: " + json.dumps(chunk) + "\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                cursor = self.headers.get("Last-Event-ID")
                if http_resume and cursor is not None:
                    resumed_from.append((cursor, self.headers.get("Mcp-Session-Id")))
                    assert fast_finished.wait(timeout=3)
                    time.sleep(0.1)
                    if resume_status is not None:
                        body = b"fixture resume failure"
                        self.send_response(resume_status)
                        self.send_header("Content-Type", "text/plain")
                        self.send_header("Content-Length", str(len(body)))
                        self.end_headers()
                        self.wfile.write(body)
                        return
                    response = {"jsonrpc": "2.0", "id": slow_request_id,
                                "result": {"content": [{"type": "text", "text": "slow resumed"}]}}
                    self.reply_mcp_http("text/event-stream", f"data: {json.dumps(response)}\n\n".encode())
                    return
                self.send_error(405)

            def do_mcp(self, request):
                nonlocal slow_posts, slow_request_id
                method = request["method"]
                if "id" not in request:
                    if method == "notifications/cancelled" and request["params"] == {
                        "requestId": slow_request_id, "reason": "Request timed out",
                    }:
                        cancellation_seen.set()
                    self.send_response(202)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                label = None
                if method == "initialize":
                    capabilities = {"tools": {}}
                    if http_resource:
                        capabilities["resources"] = {}
                    result = {"protocolVersion": "2025-11-25", "capabilities": capabilities,
                              "serverInfo": {"name": "fixture", "version": "1"}}
                elif method == "tools/list":
                    result = {"tools": [{"name": "probe", "description": "Coordinate HTTP calls",
                                         "inputSchema": {"type": "object", "required": ["label"],
                                                         "properties": {"label": {"type": "string"}}}}]}
                elif method == "resources/list" and http_resource:
                    result = {"resources": [{"uri": "fixture://first", "name": "first"}]}
                elif method == "resources/templates/list" and http_resource:
                    result = {"resourceTemplates": []}
                elif method == "resources/read" and http_resource:
                    params = request["params"]
                    assert "progressToken" not in params.get("_meta", {})
                    if fast_finished.wait(timeout=2):
                        time.sleep(0.15)
                        text = "overlapped"
                    else:
                        text = "sibling-missing"
                    result = {"contents": [{"uri": params["uri"], "text": text}]}
                elif method == "tools/call":
                    label = request["params"]["arguments"]["label"]
                    if label == "fast" and scenario == "mcp-http-error":
                        body = b"fixture rejected request"
                        self.send_response(502)
                        self.send_header("Content-Length", str(len(body)))
                        self.end_headers()
                        self.wfile.write(body)
                        fast_finished.set()
                        return
                    text = label
                    if label == "slow":
                        if http_resume:
                            slow_posts += 1
                            slow_request_id = request["id"]
                            progress = {"jsonrpc": "2.0", "method": "notifications/progress", "params": {
                                "progressToken": request["params"]["_meta"]["progressToken"],
                                "progress": 1, "message": "before disconnect",
                            }}
                            if resume_id is None:
                                if not http_resume_single:
                                    assert fast_finished.wait(timeout=3)
                                    time.sleep(0.1)
                                body = f"data: {json.dumps(progress)}\n\n"
                            else:
                                body = f"id: slow-progress\nretry: 5\ndata: {json.dumps(progress)}\n\n"
                                body += f'id: {resume_id}\ndata: {{"jsonrpc":'
                            self.reply_mcp_http("text/event-stream", body.encode())
                            return
                        if http_timeout:
                            slow_request_id = request["id"]
                            cancellation_seen.wait(timeout=2)
                            return
                        if cross_transport:
                            deadline = time.monotonic() + 2
                            marker = root / "fast-called"
                            while not marker.exists() and time.monotonic() < deadline:
                                time.sleep(0.01)
                            if marker.exists():
                                fast_finished.set()
                        if fast_finished.wait(timeout=0 if cross_transport else 2):
                            time.sleep(0.15)
                        else:
                            text = "sibling-missing"
                    if label == "recovery" and not cancellation_seen.wait(timeout=0.25):
                        text = "missing-cancellation"
                    result = {"content": [{"type": "text", "text": text}]}
                else:
                    self.send_error(400)
                    return
                message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                content_type = "application/json"
                if scenario == "mcp-http-sse" and label is not None:
                    content_type = "text/event-stream"
                    progress = {"jsonrpc": "2.0", "method": "notifications/progress", "params": {
                        "progressToken": request["params"]["_meta"]["progressToken"],
                        "progress": 1, "message": label,
                    }}
                    body = "".join(f"data: {json.dumps(frame)}\n\n" for frame in (progress, message)).encode()
                else:
                    body = json.dumps(message).encode()
                session = resume_session if http_resume and method == "initialize" else None
                self.reply_mcp_http(content_type, body, session)
                if label == "fast":
                    fast_finished.set()

            def reply_mcp_http(self, content_type, body, session=None):
                self.send_response(200)
                self.send_header("Content-Type", content_type)
                if session:
                    self.send_header("Mcp-Session-Id", session)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_DELETE(self):
                assert http_resume and self.headers.get("Mcp-Session-Id") == resume_session
                self.send_response(204)
                self.end_headers()

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            model = {"providers": {"local": {
                "api": "openai-completions",
                "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
            }}}
            (agent / "models.json").write_text(json.dumps(model))
            if scenario.startswith("mcp") or parallel_script_mcp or intrascript_mcp or resource_script or trio:
                peer = pathlib.Path(__file__).resolve().parents[1] / "fixtures" / "mcp_out_of_order.py"
                servers = {"docs": {
                    "command": sys.executable, "args": [str(peer)], "exposure": "direct",
                    **({"timeout": 0.5} if scenario in ("mcp-timeout", "mcp-result-hooks-slow") else {}),
                    "env": {
                        "mcp-disconnect": {"MCP_BATCH_DISCONNECT": "after-result"},
                        "mcp-noise": {"MCP_BATCH_NOISE": "1"},
                        "mcp-timeout": {"MCP_BATCH_TIMEOUT": "1"},
                        "mcp-result-hooks": {"MCP_BATCH_STAGGER": "1"},
                        "mcp-disconnect-single": {"MCP_BATCH_DISCONNECT": "before-results"},
                    }.get(scenario, {})
                }}
                if multi_peer:
                    servers = {name: {"command": sys.executable, "args": [str(peer)], "exposure": "direct",
                                      "env": {"MCP_BATCH_PEER": name}} for name in ("slow", "fast")}
                    if scenario == "mcp-peers-disconnect":
                        servers["fast"]["env"]["MCP_BATCH_PEER_DISCONNECT"] = "1"
                elif trio and scenario == "trio-deadline":
                    servers["docs"]["timeout"] = 0.5
                    servers["docs"]["env"]["MCP_BATCH_TIMEOUT"] = "1"
                elif trio:
                    servers["docs"]["env"]["MCP_BATCH_PEER"] = "fast"
                elif mixed_mcp:
                    servers["docs"]["env"]["MCP_BATCH_PEER"] = "fast"
                elif http_mcp:
                    servers["docs"] = {"url": f"http://127.0.0.1:{server.server_port}/mcp",
                                       "exposure": "direct"}
                    if http_timeout:
                        servers["docs"]["timeout"] = 0.5
                    if cross_transport:
                        servers["stdio"] = {"command": sys.executable, "args": [str(peer)], "exposure": "direct",
                                            "env": {"MCP_BATCH_PEER": "fast"}}
                elif script_cancel:
                    servers["docs"]["env"]["MCP_NESTED_CANCEL"] = "1"
                    servers["docs"]["timeout"] = 3
                elif intrascript_mcp:
                    servers["docs"]["timeout"] = 3
                elif resource_script or direct_resource:
                    servers["docs"]["timeout"] = 2
                    servers["docs"]["env"]["MCP_RESOURCE_BATCH"] = "pages" if resource_pages else "read"
                elif scenario == "mcp-search-parallel":
                    servers["docs"]["exposure"] = "deferred"
                (agent / "mcp.json").write_text(json.dumps({"mcpServers": servers}))
            (root / "sample.txt").write_text("sample contents\n")
            (root / "target.txt").write_text("original")
            if scenario in ("mutations-symlink", "mutations-nested", "mutations-cross"):
                (root / "alias.txt").symlink_to("target.txt")
            if scenario == "mutations-symlinked-dir":
                (root / "real").mkdir()
                (root / "real" / "target.txt").write_text("original")
                (root / "linked").symlink_to("real", target_is_directory=True)
            if scenario == "mutations-errors":
                (root / "folder").mkdir()
            if scenario == "mutations-dotdot":
                (root / "sub").mkdir()
            extension_args = []
            if scenario in ("mixed", "read", "mutations", "write-parallel"):
                extension_args = ["--tools", {"mixed": "bash,ls", "read": "bash,read", "mutations": "write,edit", "write-parallel": "bash,write"}[scenario]]
            elif scenario in ("mutations-symlink", "mutations-symlinked-dir", "mutations-dotdot"):
                extension_args = ["--tools", "write,edit"]
            elif scenario in ("mutations-nested", "mutations-cross"):
                extension_args = ["--tools", "codemode,write,edit"]
            elif scenario == "mutations-errors":
                extension_args = ["--tools", "write,edit,bash"]
            elif resource_script or direct_resource:
                resource = "list_mcp_resources" if resource_pages else "read_mcp_resource"
                names = [resource, "mcp__docs__probe"]
                if resource_script:
                    names.insert(0, "codemode")
                extension_args = ["--tools", ",".join(names)]
            elif scenario == "codemode-nested" or parallel_script or intrascript:
                extension_args = ["--tools", "codemode,mcp__docs__probe" if parallel_script_mcp or intrascript_mcp else "codemode,read,bash"]
                if intrascript_sequential:
                    extension = root / "sequential.mjs"
                    extension.write_text('''export default pi => pi.registerTool({
                        name: "sequential_probe", label: "Probe", description: "Sequential fixture",
                        parameters: {type: "object"}, executionMode: "sequential",
                        async execute() { return {content: [{type: "text", text: "sibling"}], details: {}}; }
                    });''')
                    extension_args = ["--extension", str(extension), "--tools", "codemode,bash,sequential_probe"]
            elif scenario in ("mcp-cross-extension", "mcp-cross-sequential"):
                sequential = str(scenario == "mcp-cross-sequential").lower()
                extension = root / "mixed.mjs"
                extension.write_text(r'''import {appendFileSync, existsSync} from "node:fs";
export default pi => {
  const sequential = SEQUENTIAL;
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
  let slowStarted;
  const slowHook = new Promise(resolve => { slowStarted = resolve; });
  pi.registerTool({
    name: "probe", label: "Probe", description: "Wait for the MCP sibling",
    parameters: {type: "object"},
    executionMode: sequential ? "sequential" : undefined,
    async execute() {
      if (!sequential) {
        for (let i = 0; i < 40 && !existsSync("fast-called"); i++) await wait(50);
        await wait(150);
      }
      const text = existsSync("fast-called") === !sequential ? "slow" : "unexpected sibling state";
      return {content: [{type: "text", text}], details: {}};
    },
  });
  pi.on("tool_result", async event => {
    appendFileSync("lifecycle", event.toolCallId + "\n");
    if (event.toolCallId === "fast") await slowHook;
    else {
      slowStarted();
      await wait(100);
    }
    return {content: [{type: "text", text: "hooked:" + event.content[0].text}]};
  });
};'''.replace("SEQUENTIAL", sequential))
                extension_args = ["--extension", str(extension)]
            elif scenario == "mcp-hooks" or scenario.startswith("mcp-result-hooks"):
                extension = root / "mcp-hooks.mjs"
                extension.write_text(r'''import {appendFileSync} from "node:fs";
export default pi => {
  const log = (stage, id) => appendFileSync("lifecycle", stage + ":" + id + "\n");
  pi.on("tool_execution_start", event => log("start", event.toolCallId));
  pi.on("tool_call", event => {
    log("prepare", event.toolCallId);
    if (event.toolCallId === "blocked") return {block: true, reason: "blocked by fixture"};
    if (event.toolCallId === "fast") event.input.label = "rewritten";
  });
  pi.on("tool_execution_end", event => log("end", event.toolCallId));
  RESULT_HOOK
};
'''.replace("RESULT_HOOK", r'''let releaseFast;
  const slowStarted = new Promise(resolve => { releaseFast = resolve; });
  pi.on("tool_result", async event => {
    if (SLOW_HOOK && event.toolCallId === "fast") await new Promise(resolve => setTimeout(resolve, 750));
    log("result", event.toolCallId);
    if (OVERLAP_HOOKS) {
      if (event.toolCallId === "fast") await slowStarted;
      else {
        releaseFast();
        await new Promise(resolve => setTimeout(resolve, 100));
      }
    }
    return {content: [{type: "text", text: "result-hook:" + event.content[0].text}]};
  });'''.replace("SLOW_HOOK", str(scenario == "mcp-result-hooks-slow").lower())
                    .replace("OVERLAP_HOOKS", str(scenario == "mcp-result-hooks-immediate").lower())
                    if scenario.startswith("mcp-result-hooks") else ""))
                extension_args = ["--extension", str(extension)]
            elif trio:
                extension = root / "trio.mjs"
                sequential = 'executionMode: "sequential",' if scenario == "trio-sequential" else ""
                extension.write_text('''import {existsSync} from "node:fs";
export default pi => pi.registerTool({
  name: "probe", label: "Probe", description: "Trio fixture",
  parameters: {type: "object", properties: {delay: {type: "number"}, yieldFirst: {type: "number"}, nested: {type: "boolean"}}, required: ["delay"]},
  %s
  async execute(id, args, signal, update, ctx) {
    if (args.yieldFirst) await new Promise(resolve => setTimeout(resolve, args.yieldFirst));
    if (args.nested) {
      const pending = ctx.executeTool("bash", {"command": "sleep 0.1; printf nested"});
      update({content: [{type: "text", text: id}]});
      const nested = await pending;
      if (nested?.isError !== false || nested.toolCall?.name !== "bash" ||
          nested.result?.content?.[0]?.text !== "nested") {
        throw new Error("Unexpected nested bash outcome: " + JSON.stringify(nested));
      }
      return {content: [{type: "text", text: id}], details: {}};
    }
    update({content: [{type: "text", text: id}]});
    if (id === "seq") return {content: [{type: "text", text: existsSync("fast-called") ? "marker-leaked" : "seq-first"}], details: {}};
    await new Promise(resolve => setTimeout(resolve, args.delay));
    if (id === "boom") throw new Error("ext blew up");
    return {content: [{type: "text", text: id}], details: {}};
  }
});''' % sequential)
                extension_args = ["--extension", str(extension)]
                if trio_script:
                    extension_args += ["--tools", "codemode,bash,probe,mcp__docs__probe"]
            elif scenario != "builtin" and not scenario.startswith(("mcp", "bash-")):
                extension = root / "probe.mjs"
                mode = 'executionMode: "sequential",' if scenario in ("sequential", "cross-sequential") else ""
                if scenario == "model-only":
                    mode = 'exposure: "model-only",'
                hooks = '''pi.on("tool_call", event => { if (event.toolCallId === "fast") event.input.delay = 20; });
pi.on("tool_result", event => { if (event.toolName === "probe") return {content:[{type:"text",text:"hooked:"+event.content[0].text}]}; });''' if scenario in ("hook", "cross-hook") else ""
                if scenario == "lifecycle":
                    hooks = '''pi.on("tool_execution_start", event => appendFileSync("lifecycle", "start:"+event.toolCallId+"\\n"));
pi.on("tool_execution_end", event => appendFileSync("lifecycle", "end:"+event.toolCallId+"\\n"));'''
                if scenario == "cross-unknown":
                    hooks = '''pi.on("tool_call", event => appendFileSync("lifecycle", "prepare:"+event.toolCallId+"\\n"));
pi.on("tool_result", event => appendFileSync("lifecycle", "result:"+event.toolCallId+"\\n"));'''
                extension.write_text('''import {appendFileSync} from "node:fs";
export default pi => { %s pi.registerTool({
  name: "probe", label: "Probe", description: "Wait before returning",
  parameters: {type: "object", properties: {delay: {type: "number"}}, required: ["delay"]},
  %s
  async execute(id, args) {
    await new Promise(resolve => setTimeout(resolve, args.delay));
    return {content: [{type: "text", text: id}], details: {}};
  }
}); };''' % (hooks, mode))
                extension_args = ["--extension", str(extension)]
            env = dict(_inherited(), HOME=temporary, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            process = subprocess.run(
                [binary, "--mode", "json", "--no-session", "--provider", "local", "--model", "test", *extension_args, "hello"],
                cwd=root, env=env, capture_output=True, text=True, timeout=20, check=True,
            )
            events = [json.loads(line) for line in process.stdout.splitlines()]
            if resource_script or direct_resource:
                execution = [(e["type"], e["toolCallId"]) for e in events
                             if e["type"] in ("tool_execution_start", "tool_execution_end")]
                marker = "first,second" if resource_pages else "overlapped"
                results = [(m["toolCallId"], m["isError"],
                            any(marker in block.get("text", "") for block in m["content"]))
                           for e in events if e["type"] == "message_end"
                           and (m := e["message"]).get("role") == "toolResult"]
                expected = [("script", False, True), ("sibling", False, False)] if resource_script else [
                    ("slow", False, True), ("fast", False, False)]
                assert results == expected, results
                return execution, results
            if intrascript:
                execution = [(e["toolCallId"], e["isError"]) for e in events
                             if e["type"] == "tool_execution_end" and e.get("parentToolCallId")]
                expected = "slow,fast" if intrascript_mcp else "overlapped"
                results = [(m["toolCallId"], m["isError"],
                            any(expected in block.get("text", "") for block in m["content"]))
                           for e in events if e["type"] == "message_end"
                           and (m := e["message"]).get("role") == "toolResult"]
                if intrascript_sequential:
                    outer = [(e["type"], e["toolCallId"]) for e in events
                             if e["type"] in ("tool_execution_start", "tool_execution_end")
                             and not e.get("parentToolCallId")]
                    assert outer == [("tool_execution_start", "script"), ("tool_execution_end", "script"),
                                     ("tool_execution_start", "sibling"), ("tool_execution_end", "sibling")], outer
                    expected_results = [("script", False, True), ("sibling", False, False)]
                else:
                    expected_results = [("script", False, True)]
                assert results == expected_results, results
                return execution, results
            if scenario == "codemode-nested":
                timeline = []
                for event in events:
                    kind = event["type"]
                    partial = event.get("partialResult", {})
                    if event.get("parentToolCallId"):
                        timeline.append(
                            (kind, event["toolName"], event["toolCallId"], event["parentToolCallId"],
                             event.get("args"), event.get("isError"),
                             [item.get("text") for item in partial.get("content", [])]))
                    elif kind == "tool_execution_update" and event["toolCallId"] == "script":
                        calls = partial["details"]["calls"]
                        timeline.append(("script-progress", [(c["id"], c["name"], c["status"]) for c in calls]))
                transcript = [event["message"]["toolCallId"] for event in events
                              if event["type"] == "message_end" and event["message"].get("role") == "toolResult"]
                return timeline, transcript
            if trio_script:
                execution = [(e["type"], e["toolCallId"]) for e in events
                             if e["type"] in ("tool_execution_start", "tool_execution_end")
                             and not e.get("parentToolCallId")]
                results = [(m["toolCallId"], m["isError"],
                            any("slow" in block.get("text", "") for block in m["content"]))
                           for e in events if e["type"] == "message_end"
                           and (m := e["message"]).get("role") == "toolResult"]
                child_ends = [i for i, e in enumerate(events) if e["type"] == "tool_execution_end" and e.get("parentToolCallId") == "script"]
                parent_ends = [i for i, e in enumerate(events) if e["type"] == "tool_execution_end" and e.get("toolCallId") == "script" and not e.get("parentToolCallId")]
                nested_before_parent = bool(child_ends and parent_ends and max(child_ends) < min(parent_ends))
                return execution, results, nested_before_parent
            if parallel_script:
                execution = [(e["type"], e["toolCallId"]) for e in events
                             if e["type"] in ("tool_execution_start", "tool_execution_end")
                             and not e.get("parentToolCallId")]
                results = [
                    (m["toolCallId"], m["isError"],
                     any("overlapped" in block.get("text", "") for block in m["content"]))
                    for e in events if e["type"] == "message_end"
                    and (m := e["message"]).get("role") == "toolResult"
                ]
                if script_cancel:
                    contents = [block.get("text", "") for e in events if e["type"] == "message_end"
                                and e["message"].get("toolCallId") == "sibling"
                                for block in e["message"]["content"]]
                    return results, "fast survived nested cancellation" in contents
                return execution, results
            if scenario in ("mutations-nested", "mutations-cross"):
                nested = [(e["toolName"], e["isError"]) for e in events
                          if e["type"] == "tool_execution_end" and e.get("parentToolCallId")]
                results = [(e["message"]["toolCallId"], e["message"]["isError"])
                           for e in events if e["type"] == "message_end"
                           and e["message"].get("role") == "toolResult"]
                return nested, results, (root / "target.txt").read_text()
            if scenario == "mutations-errors":
                execution = sorted((event["type"], event["toolCallId"]) for event in events
                                     if event["type"] in ("tool_execution_start", "tool_execution_end"))
                physical = str(root.resolve())
                results = [(e["message"]["toolCallId"], e["message"]["isError"],
                            e["message"]["content"][0]["text"].replace(physical, "<root>").replace(str(root), "<root>"))
                           for e in events if e["type"] == "message_end"
                           and e["message"].get("role") == "toolResult"]
                return execution, results
            if scenario in ("trio-nested", "trio-async-nested"):
                # Nested call ids are allocated independently by each host, so pair
                # them with their tool name and parent instead of comparing the id.
                execution = [(event["type"], event["toolCallId"] if not event.get("parentToolCallId")
                              else event["toolName"], event.get("parentToolCallId"))
                             for event in events
                             if event["type"] in ("tool_execution_start", "tool_execution_end")]
            else:
                execution = [(event["type"], event["toolCallId"]) for event in events
                             if event["type"] in ("tool_execution_start", "tool_execution_end")]
            results = [event["message"]["toolCallId"] for event in events
                       if event["type"] == "message_end" and event["message"].get("role") == "toolResult"]
            if scenario in ("trio-nested", "trio-async-nested"):
                parent = next(event["message"] for event in events if event["type"] == "message_end"
                              and event["message"].get("role") == "toolResult" and event["message"].get("toolCallId") == "ext")
                assert not parent["isError"] and parent["content"][0]["text"] == "ext", parent
            if scenario == "mcp-search-parallel":
                tool_names = [[entry["function"]["name"] for entry in request["tools"]]
                              for request in requests]
                discovered = ["mcp__docs__probe" in names for names in tool_names]
                assert discovered == [False, True], tool_names
                return execution, results, discovered
            updates = [(event["toolCallId"], (event.get("partialResult", {}).get("content") or [{}])[0].get("text"))
                       for event in events if event["type"] == "tool_execution_update" and (not scenario.startswith("bash-") or event["toolCallId"] == "slow")] if scenario.startswith("mcp") or trio or scenario in ("bash-updates", "bash-throttle") else []
            if scenario in ("bash-truncation", "bash-byte-truncation"):
                updates = []
                for event in events:
                    partial = event.get("partialResult", {})
                    details = partial.get("details") or {}
                    truncation = details.get("truncation") or {}
                    if event.get("type") == "tool_execution_update" and event.get("toolCallId") == "slow" and truncation.get("truncated"):
                        text = partial["content"][0]["text"]
                        updates.append((truncation.get("truncatedBy"), truncation.get("totalLines"), truncation.get("totalBytes"), truncation.get("outputLines"), truncation.get("outputBytes"), truncation.get("lastLinePartial"), text[:20], text[-20:], bool(details.get("fullOutputPath"))))
            if scenario.startswith(("mcp-disconnect", "mcp-result-hooks", "mcp-peers", "mcp-cross-", "mcp-http")) or scenario in ("mcp-noise", "mcp-timeout", "mcp-hooks", "cross-unknown", "model-only") or trio:
                results = [(event["message"]["toolCallId"], event["message"]["isError"],
                            event["message"]["content"][0]["text"])
                           for event in events
                           if event["type"] == "message_end" and event["message"].get("role") == "toolResult"]
            expected_requests = 3 if expect_recovery else 2
            if len(requests) != expected_requests:
                raise RuntimeError(f"expected {expected_requests} provider requests, got {len(requests)}")
            if cross_transport:
                assert results == [("slow", False, "slow"), ("fast", False, "fast")], results
                assert updates == [("fast", "fast")], updates
            if http_resume:
                if resume_status == 404 and resume_session:
                    error = "MCP session expired"
                elif resume_status in (403, 404, 501, 503):
                    error = f"MCP HTTP request failed with status {resume_status}: fixture resume failure"
                elif resume_id is None or resume_status == 405:
                    error = "stream ended without a response"
                else:
                    error = None
                expected = [("slow", error is not None,
                             f"MCP response stream failed: {error}" if error else "slow resumed")]
                if not http_resume_single:
                    expected.append(("fast", False, "fast"))
                assert results == expected, results
                assert updates == [("slow", "before disconnect")], updates
                resumes = 0 if resume_id is None else 5 if resume_status in (405, 501, 503) else 1
                assert resumed_from == [(resume_id, resume_session)] * resumes, resumed_from
                assert slow_posts == 1, slow_posts
                return execution, results, updates, resumed_from
            if scenario == "mcp-result-hooks-slow":
                # This scenario checks reply deadlines and transcript order.
                # Hook interleaving has its own mcp-result-hooks-immediate scenario.
                assert [(call_id, error) for call_id, error, _ in results] == [
                    ("slow", False), ("blocked", True), ("fast", False)
                ], results
                return results
            log = root / "lifecycle"
            mutation_file = {"mutations-symlinked-dir": root / "real" / "target.txt"}.get(scenario, root / "target.txt")
            return execution, results, updates, log.read_text().splitlines() if log.exists() else [], mutation_file.read_text() if scenario in ("mutations", "write-parallel", "mutations-symlink", "mutations-symlinked-dir", "mutations-dotdot") else None
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    reference_path, candidate_path = (str(pathlib.Path(path).resolve()) for path in sys.argv[1:3])
    differences = []
    # Concurrent siblings finish in whatever order their IO settles. Pi itself
    # produces different end orders on repeated runs of the same scenario (six
    # trio-deadline runs produced three distinct sequences, and trio-failure
    # alternated between boom/mcp), so exact completion order is not reference
    # behavior. Keep the preparation/start order and the transcript exact, and
    # treat each contiguous run of completions as unordered. The probe's
    # synchronous entry update and everything before it stays ordered; only the
    # async updates that race a sibling are compared as a set.
    racing_completion = {
        "trio", "trio-failure", "trio-deadline", "trio-script",
        "trio-reverse", "trio-two-extensions",
    }
    sync_probe = {
        "trio": "ext", "trio-failure": "boom", "trio-deadline": "ext",
        "trio-reverse": "ext", "trio-two-extensions": "two",
    }

    def normalize_execution(execution):
        ordered = []
        run = []
        for event in execution:
            if event[0] == "tool_execution_end":
                run.append(event)
                continue
            if run:
                ordered.extend(sorted(run, key=repr))
                run = []
            ordered.append(event)
        if run:
            ordered.extend(sorted(run, key=repr))
        return ordered

    def normalize(scenario, result):
        if scenario not in racing_completion or not isinstance(result, tuple) or not result:
            return result
        if not isinstance(result[0], list):
            return result
        result = list(result)
        result[0] = normalize_execution(result[0])
        probe = sync_probe.get(scenario)
        if probe is not None and len(result) > 2 and isinstance(result[2], list):
            updates = result[2]
            boundary = next((i for i, (call_id, _) in enumerate(updates) if call_id == probe), None)
            if boundary is not None:
                result[2] = updates[:boundary + 1] + sorted(updates[boundary + 1:], key=lambda update: update[0])
        return tuple(result)

    scenarios = sys.argv[3:] or (
        "builtin", "mixed", "read", "mutations", "write-parallel",
        "mutations-symlink", "mutations-symlinked-dir", "mutations-nested",
        "mutations-cross", "mutations-errors", "mutations-dotdot", "extension",
        "trio", "trio-sequential", "trio-invalid", "trio-failure", "trio-deadline", "trio-script",
        "trio-reverse", "trio-async-yield", "trio-nested", "trio-async-nested",
        "trio-two-extensions",
        "sequential", "cross", "cross-sequential", "hook", "cross-hook", "lifecycle",
        "mcp", "mcp-disconnect", "mcp-disconnect-single", "mcp-timeout", "mcp-hooks",
        "mcp-result-hooks", "mcp-result-hooks-immediate", "mcp-peers",
        "mcp-peers-disconnect", "mcp-cross-builtin", "mcp-cross-extension",
        "mcp-cross-sequential",
        "mcp-http", "mcp-http-sse", "mcp-http-timeout", "mcp-http-error",
        "mcp-http-resume", "mcp-http-resume-empty", "mcp-http-resume-no-id",
        "mcp-http-resume-no-id-single",
        "mcp-http-resume-405", "mcp-http-resume-503", "mcp-http-resume-403",
        "mcp-http-resume-404", "mcp-http-resume-404-anonymous", "mcp-http-resume-501",
        "codemode-nested",
        "codemode-parallel", "codemode-parallel-scripts", "codemode-parallel-mcp",
        "codemode-parallel-mcp-cancel",
        "codemode-intrascript", "codemode-intrascript-mcp", "codemode-intrascript-sequential",
        "codemode-resource-read", "codemode-resource-pages", "mcp-resource-parallel",
        "mcp-http-resource-parallel",
        "mcp-http-cross-transport",
        "cross-unknown", "model-only", "mcp-search-parallel",
    )
    for scenario in scenarios:
        reference = run(reference_path, scenario)
        candidate = run(candidate_path, scenario)
        print(scenario, "Pi:", reference)
        print(scenario, "Rust:", candidate)
        if normalize(scenario, reference) != normalize(scenario, candidate):
            differences.append(scenario)
    if differences:
        sys.exit("Tool execution behavior differs")

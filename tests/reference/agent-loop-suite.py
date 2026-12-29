#!/usr/bin/env python3
"""Compare observable agent-loop behavior through the two CLIs using a loopback provider."""
import argparse
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import time
import http.server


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

UPSTREAM_EVENTS = {
    "agent_start",
    "agent_end",
    "turn_start",
    "turn_end",
    "message_start",
    "message_update",
    "message_end",
    "tool_execution_start",
    "tool_execution_update",
    "tool_execution_end",
}

class Provider:
    """One loopback OpenAI-compatible SSE endpoint with a scripted response list."""

    def __init__(self, responses):
        self.responses = responses
        self.requests = []
        self.lock = threading.Lock()
        self.release = {}
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                length = int(self.headers.get("Content-Length", 0))
                body = json.loads(self.rfile.read(length) or b"{}")
                with outer.lock:
                    outer.requests.append(body)
                    index = len(outer.requests) - 1
                spec = outer.responses[min(index, len(outer.responses) - 1)]
                gate = outer.release.get(index)
                if gate is not None:
                    gate.wait(10)
                payload = sse(spec)
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)

            def log_message(self, *args):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    @property
    def base_url(self):
        return f"http://127.0.0.1:{self.server.server_port}/v1"

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def sse(spec):
    chunks = []
    if "error" in spec:
        chunks.append({"error": {"message": spec["error"]}})
    else:
        delta = {}
        if spec.get("text") is not None:
            delta["content"] = spec["text"]
        calls = spec.get("calls") or []
        if calls:
            delta["tool_calls"] = [
                {
                    "id": call["id"],
                    "type": "function",
                    "index": index,
                    "function": {
                        "name": call["name"],
                        "arguments": json.dumps(call["arguments"]),
                    },
                }
                for index, call in enumerate(calls)
            ]
        chunks.append(
            {
                "choices": [
                    {
                        "delta": delta,
                        "finish_reason": spec.get("reason", "stop"),
                    }
                ]
            }
        )
    body = "".join(f"data: {json.dumps(chunk)}\n\n" for chunk in chunks)
    return (body + "data: [DONE]\n\n").encode()


def content_text(content):
    if isinstance(content, str):
        return content
    if not isinstance(content, list):
        return None
    parts = []
    for item in content:
        if isinstance(item, dict) and item.get("type") == "text":
            parts.append(item.get("text", ""))
        elif isinstance(item, dict) and item.get("type") == "toolCall":
            parts.append({"toolCall": item.get("id"), "name": item.get("name"), "arguments": item.get("arguments")})
    return parts


def norm_usage(usage):
    if not isinstance(usage, dict):
        return None
    return {key: usage[key] for key in ("input", "output", "cacheRead", "cacheWrite", "totalTokens", "cost") if key in usage}


def norm_result(result):
    if not isinstance(result, dict):
        return None
    out = {}
    if "content" in result:
        out["content"] = content_text(result["content"])
    for key in ("details", "terminate", "structuredContent", "usage"):
        if key in result:
            out[key] = norm_usage(result[key]) if key == "usage" else result[key]
    return out


def summarize(events, requests, responses):
    observation = {"events": [], "messages": [], "tools": [], "requests": []}
    for event in events:
        kind = event.get("type")
        if kind not in UPSTREAM_EVENTS:
            continue
        if kind in ("message_start", "message_end"):
            message = event.get("message") or {}
            row = {"event": kind, "role": message.get("role")}
            if kind == "message_end":
                row["content"] = "<system>" if message.get("role") == "system" else content_text(message.get("content"))
                if message.get("role") == "assistant":
                    row["stopReason"] = message.get("stopReason")
                if message.get("role") == "toolResult":
                    row["toolCallId"] = message.get("toolCallId")
                    row["toolName"] = message.get("toolName")
                    row["isError"] = message.get("isError")
                    row["details"] = message.get("details")
                    row["usage"] = norm_usage(message.get("usage"))
            observation["events"].append(row)
            if kind == "message_end":
                observation["messages"].append(row)
        elif kind in ("tool_execution_start", "tool_execution_end"):
            row = {
                "event": kind,
                "tool": event.get("toolName"),
                "id": event.get("toolCallId"),
            }
            if kind == "tool_execution_start":
                row["args"] = event.get("args")
            else:
                row["isError"] = event.get("isError")
                row["result"] = norm_result(event.get("result"))
            observation["events"].append(row)
            observation["tools"].append(row)
        elif kind == "turn_end":
            message = event.get("message") or {}
            results = event.get("toolResults") or []
            observation["events"].append(
                {
                    "event": kind,
                    "role": message.get("role"),
                    "toolResults": [item.get("toolCallId") for item in results if isinstance(item, dict)],
                }
            )
        else:
            observation["events"].append({"event": kind})
    for request in requests:
        messages = []
        for message in request.get("messages") or []:
            row = {"role": message.get("role")}
            if "content" in message:
                row["content"] = "<system>" if message.get("role") == "system" else content_text(message.get("content"))
            if "tool_call_id" in message:
                row["toolCallId"] = message.get("tool_call_id")
            if message.get("tool_calls"):
                row["toolCalls"] = [
                    {
                        "id": call.get("id"),
                        "name": (call.get("function") or {}).get("name"),
                        "arguments": (call.get("function") or {}).get("arguments"),
                    }
                    for call in message["tool_calls"]
                ]
            messages.append(row)
        observation["requests"].append(
            {
                "messages": messages,
                "finish_reason": (responses[min(len(observation["requests"]), len(responses) - 1)] or {}).get("reason"),
            }
        )
    return observation


class Run:
    """One CLI execution against a loopback provider and isolated config."""

    def __init__(self, binary, root, responses, extension=None, prompt="run", extra=(), rpc=False,
                 env_extra=None):
        self.binary = str(binary)
        self.root = pathlib.Path(root)
        self.agent = self.root / "agent"
        self.agent.mkdir(parents=True)
        self.provider = Provider(responses)
        self.responses = responses
        models = {
            "providers": {
                "local": {
                    "api": "openai-completions",
                    "baseUrl": self.provider.base_url,
                    "apiKey": "fixture",
                    "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
                }
            }
        }
        (self.agent / "models.json").write_text(json.dumps(models))
        self.extension = self.root / "fixture.mjs"
        if extension is not None:
            self.extension.write_text(extension)
        self.prompt = prompt
        self.extra = list(extra)
        self.env_extra = dict(env_extra or {})
        self.rpc = rpc
        self.events = []
        self.stderr = ""

    def command(self, mode="json"):
        command = [
            self.binary,
            "--mode",
            mode,
            "--no-session",
            "--provider",
            "local",
            "--model",
            "test",
        ]
        if self.extension.exists():
            command += ["-e", str(self.extension)]
        command += self.extra
        if not self.rpc:
            command.append(self.prompt)
        return command

    def env(self):
        env = dict(_inherited())
        env.update(
            {
                "HOME": str(self.root),
                "PI_CODING_AGENT_DIR": str(self.agent),
                "PI_OFFLINE": "1",
                "PI_SKIP_VERSION_CHECK": "1",
                **self.env_extra,
            }
        )
        return env

    def execute(self, timeout=60):
        started = time.monotonic()
        try:
            result = subprocess.run(
                self.command(),
                cwd=self.root,
                env=self.env(),
                capture_output=True,
                stdin=subprocess.DEVNULL,
                text=True,
                timeout=timeout,
            )
            self.stderr = result.stderr
            for line in result.stdout.splitlines():
                line = line.strip()
                if not line.startswith("{"):
                    continue
                try:
                    self.events.append(json.loads(line))
                except json.JSONDecodeError:
                    continue
            self.exit = result.returncode
        finally:
            self.seconds = round(time.monotonic() - started, 3)
            self.provider.close()
        return self

    def observation(self):
        return summarize(self.events, self.provider.requests, self.responses)

class Rpc:
    """Minimal JSON-RPC client used for the queued-message case."""

    def __init__(self, run):
        self.run = run
        self.frames = []
        self.condition = threading.Condition()
        self.process = subprocess.Popen(
            run.command("rpc"),
            cwd=run.root,
            env=run.env(),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()
        self.stderr = ""
        self.seconds = 0

    def _read(self):
        for line in self.process.stdout:
            line = line.strip()
            if not line.startswith("{"):
                continue
            try:
                frame = json.loads(line)
            except json.JSONDecodeError:
                continue
            with self.condition:
                self.frames.append(frame)
                self.condition.notify_all()

    def send(self, frame):
        self.process.stdin.write(json.dumps(frame) + "\n")
        self.process.stdin.flush()

    def until(self, predicate, timeout=30):
        deadline = time.monotonic() + timeout
        with self.condition:
            while True:
                for frame in self.frames:
                    if predicate(frame):
                        return frame
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError(f"no matching frame; got {[f.get('type') for f in self.frames]}")
                self.condition.wait(remaining)

    def close(self):
        try:
            self.process.stdin.close()
        except OSError:
            pass
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
        self.stderr = self.process.stderr.read()
        self.run.provider.close()
        return self

    def observation(self):
        """Order-stable projection: queue_update/tool-start interleaving is not asserted."""
        rows = []
        for frame in self.frames:
            kind = frame.get("type")
            if kind == "message_end":
                message = frame.get("message") or {}
                role = message.get("role")
                rows.append(
                    [
                        kind,
                        role,
                        message.get("toolCallId"),
                        "<system>" if role == "system" else content_text(message.get("content")),
                    ]
                )
            elif kind in ("agent_start", "agent_end", "turn_start", "turn_end"):
                rows.append([kind])
        return rows


def failure(failures, condition, message):
    if not condition:
        failures.append(message)


def tool_sequence(observation):
    return [(row["event"], row["id"]) for row in observation["tools"]]


def message_roles(observation):
    return [row["role"] for row in observation["messages"]]


def scenario_basic(binary, workspace):
    run = Run(binary, workspace, [{"text": "done", "reason": "stop"}]).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    roles = message_roles(observation)
    failure(failures, roles == ["system", "user", "assistant"], f"roles {roles}")
    kinds = [row["event"] for row in observation["events"]]
    for kind in ("agent_start", "turn_start", "message_end", "turn_end", "agent_end"):
        failure(failures, kind in kinds, f"missing {kind}")
    failure(failures, observation["messages"][-1]["content"] == ["done"], "assistant text")
    return {"observation": observation, "failures": failures}


def scenario_tool_turn(binary, workspace):
    usage = {"input": 1, "output": 2, "cacheRead": 3, "cacheWrite": 4, "totalTokens": 10,
             "cost": {"input": 0.1, "output": 0.2, "cacheRead": 0.3, "cacheWrite": 0.4, "total": 1}}
    patched = {"input": 5, "output": 6, "cacheRead": 7, "cacheWrite": 8, "totalTokens": 26,
               "cost": {"input": 0.5, "output": 0.6, "cacheRead": 0.7, "cacheWrite": 0.8, "total": 2.6}}
    extension = f"""
const usage = {json.dumps(usage)};
export default (pi) => {{
  pi.registerTool({{
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {{type: "object", properties: {{value: {{type: "string"}}}}}},
    async execute(toolCallId, params) {{
      return {{content: [{{type: "text", text: "echoed: " + params.value}}], details: {{value: params.value}}, usage}};
    }},
  }});
  pi.on("tool_result", (event) => {{
    if (event.toolName === "echo") return {{usage: {json.dumps(patched)}}};
  }});
}};
"""
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "echo", "arguments": {"value": "hello"}}], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
    roles = message_roles(observation)
    failure(failures, roles == ["system", "user", "assistant", "toolResult", "assistant"], f"roles {roles}")
    results = [row for row in observation["messages"] if row["role"] == "toolResult"]
    failure(failures, len(results) == 1, "one tool result")
    if results:
        failure(failures, results[0]["content"] == ["echoed: hello"], f"tool content {results[0]['content']}")
        failure(failures, results[0]["usage"] == patched, f"patched usage {results[0]['usage']}")
        failure(failures, results[0]["isError"] is False, "tool result isError false")
    first = observation["requests"][0]["messages"] if observation["requests"] else []
    failure(failures, [row["role"] for row in first] == ["system", "user"], f"first request {first}")
    failure(failures, sum(row["role"] == "system" for row in first) == 1, "single system message")
    second = observation["requests"][1]["messages"] if len(observation["requests"]) > 1 else []
    failure(failures, [row["role"] for row in second] == ["system", "user", "assistant", "tool"], f"second request roles {[row['role'] for row in second]}")
    if second:
        failure(failures, second[-1].get("toolCallId") == "tool-1", f"tool_call_id {second[-1]}")
    ends = [row for row in observation["tools"] if row["event"] == "tool_execution_end"]
    failure(failures, ends and ends[0]["isError"] is False, f"tool end {ends}")
    return {"observation": observation, "failures": failures}


def scenario_length(binary, workspace):
    extension = """
import {existsSync, writeFileSync} from "node:fs";
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      writeFileSync("executed", params.value);
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {}};
    },
  });
};
"""
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "echo", "arguments": {"value": "hel"}}], "reason": "length"},
        {"text": "done", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    failure(failures, not (workspace / "executed").exists(), "tool executed despite truncated arguments")
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)} (loop must continue)")
    ends = [row for row in observation["tools"] if row["event"] == "tool_execution_end"]
    failure(failures, len(ends) == 1, f"tool ends {ends}")
    if ends:
        failure(failures, ends[0]["isError"] is True, "tool end isError")
        text = " ".join(ends[0]["result"]["content"] or [])
        failure(failures, "output token limit" in text, f"tool end text {text!r}")
    failure(failures, message_roles(observation)[-1] == "assistant", "continues to assistant")
    return {"observation": observation, "failures": failures}


def scenario_mutated_args(binary, workspace):
    extension = """
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {value: params.value}};
    },
  });
  pi.on("tool_call", (event) => {
    if (event.toolName === "echo") event.input.value = 123;
  });
};
"""
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "echo", "arguments": {"value": "hello"}}], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    results = [row for row in observation["messages"] if row["role"] == "toolResult"]
    failure(failures, len(results) == 1, f"tool results {results}")
    if results:
        failure(failures, results[0]["content"] == ["echoed: 123"], f"mutated args reached tool: {results[0]['content']}")
        failure(failures, results[0]["isError"] is False, "no revalidation error")
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
    return {"observation": observation, "failures": failures}


def scenario_prepare_args(binary, workspace):
    (workspace / "note.txt").write_text("old\n")
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "edit", "arguments": {"path": "note.txt", "oldText": "old", "newText": "new"}}], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ]).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    failure(failures, (workspace / "note.txt").read_text() == "new\n", f"file {(workspace / 'note.txt').read_text()!r}")
    results = [row for row in observation["messages"] if row["role"] == "toolResult"]
    if results:
        failure(failures, results[0]["isError"] is False, f"edit failed {results[0]['content']}")
    else:
        failures.append("missing tool result")
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
    return {"observation": observation, "failures": failures}


def two_tool_extension(first, second, first_sheet="", second_sheet=""):
    return f"""
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
export default (pi) => {{
  pi.registerTool({{
    name: "slow", label: "Slow", description: "Slow tool",
    parameters: {{type: "object", properties: {{value: {{type: "string"}}}}}},
    {first_sheet}
    async execute(toolCallId, params) {{
      {first}
      return {{content: [{{type: "text", text: "slow: " + params.value}}], details: {{value: params.value}}}};
    }},
  }});
  pi.registerTool({{
    name: "fast", label: "Fast", description: "Fast tool",
    parameters: {{type: "object", properties: {{value: {{type: "string"}}}}}},
    {second_sheet}
    async execute(toolCallId, params) {{
      {second}
      return {{content: [{{type: "text", text: "fast: " + params.value}}], details: {{value: params.value}}}};
    }},
  }});
}};
"""


def scenario_parallel_order(binary, workspace):
    extension = two_tool_extension("await sleep(250);", "")
    run = Run(binary, workspace, [
        {"calls": [
            {"id": "tool-1", "name": "slow", "arguments": {"value": "first"}},
            {"id": "tool-2", "name": "fast", "arguments": {"value": "second"}},
        ], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    sequence = tool_sequence(observation)
    ends = [tool_id for kind, tool_id in sequence if kind == "tool_execution_end"]
    failure(failures, ends == ["tool-2", "tool-1"], f"completion order {ends}")
    results = [row["toolCallId"] for row in observation["messages"] if row["role"] == "toolResult"]
    failure(failures, results == ["tool-1", "tool-2"], f"persisted order {results}")
    second = observation["requests"][1]["messages"] if len(observation["requests"]) > 1 else []
    tool_order = [row.get("toolCallId") for row in second if row["role"] == "tool"]
    failure(failures, tool_order == ["tool-1", "tool-2"], f"request tool order {tool_order}")
    return {"observation": observation, "failures": failures, "timing": run.seconds}


def scenario_queue_steering(binary, workspace):
    extension = """
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
export default (pi) => {
  pi.registerTool({
    name: "probe", label: "Probe", description: "Probe tool",
    parameters: {type: "object", properties: {p: {type: "number"}}},
    async execute(toolCallId, params) {
      await sleep(400);
      return {content: [{type: "text", text: "probe " + params.p}], details: {}};
    },
  });
};
"""
    run = Run(binary, workspace, [
        {"calls": [
            {"id": "tool-1", "name": "probe", "arguments": {"p": 1}},
            {"id": "tool-2", "name": "probe", "arguments": {"p": 2}},
        ], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=extension, rpc=True)
    client = Rpc(run)
    failures = []
    started = time.monotonic()
    try:
        client.send({"id": "1", "type": "prompt", "message": "go"})
        client.until(lambda frame: frame.get("type") == "tool_execution_start")
        client.send({"id": "2", "type": "steer", "message": "correction"})
        ack = client.until(lambda frame: frame.get("id") == "2")
        client.until(lambda frame: frame.get("type") == "agent_end")
        time.sleep(0.4)
        failure(failures, (ack.get("data") or {}).get("disposition") == "queued",
                f"steer disposition {ack.get('data')}")
        failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
        rows = client.observation()
        results = [index for index, row in enumerate(rows) if row[0] == "message_end" and row[1] == "toolResult"]
        steer_rows = [
            index
            for index, row in enumerate(rows)
            if row[0] == "message_end" and row[1] == "user" and row[3] == ["correction"]
        ]
        failure(failures, len(results) == 2, f"tool result messages {rows}")
        failure(failures, bool(steer_rows), f"no injected steering message in {rows}")
        if results and steer_rows:
            failure(failures, steer_rows[0] > max(results), f"steering before tool results {rows}")
        if len(run.provider.requests) > 1:
            messages = run.provider.requests[1]["messages"]
            roles2 = [message.get("role") for message in messages]
            failure(failures, roles2.count("tool") == 2, f"second request tools {roles2}")
            tool_index = max((i for i, role in enumerate(roles2) if role == "tool"), default=-1)
            steer_index = next((i for i, message in enumerate(messages)
                                if message.get("role") == "user"
                                and content_text(message.get("content")) == ["correction"]), None)
            failure(failures, steer_index is not None, f"steering missing from second request {roles2}")
            failure(failures, steer_index is not None and steer_index > tool_index,
                    f"steering at {steer_index} not after tools {tool_index}")
    finally:
        client.close()
        seconds = round(time.monotonic() - started, 3)
    return {"observation": client.observation(), "failures": failures, "timing": seconds}


def mode_scenario(binary, workspace, calls, extension, expected_start, expected_end, label):
    run = Run(binary, workspace, [{"calls": calls, "reason": "tool_calls"}, {"text": "done", "reason": "stop"}],
              extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    sequence = tool_sequence(observation)
    failures.extend(compare_sequence(sequence, expected_start, expected_end, label))
    results = [row["toolCallId"] for row in observation["messages"] if row["role"] == "toolResult"]
    failure(failures, results == expected_start, f"persisted order {results}")
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
    return {"observation": observation, "failures": failures, "timing": run.seconds}


def compare_sequence(sequence, expected_start, expected_end, label):
    failures = []
    starts = [tool_id for kind, tool_id in sequence if kind == "tool_execution_start"]
    ends = [tool_id for kind, tool_id in sequence if kind == "tool_execution_end"]
    failure(failures, starts == expected_start, f"{label} starts {starts}")
    if expected_end:
        failure(failures, ends == expected_end, f"{label} ends {ends}")
    interleaved = any(
        sequence.index(("tool_execution_start", later)) < sequence.index(("tool_execution_end", earlier))
        for earlier, later in zip(expected_start, expected_start[1:])
    )
    if label == "parallel":
        failure(failures, interleaved, f"{label} did not interleave {sequence}")
    else:
        failure(failures, not interleaved, f"{label} interleaved {sequence}")
    return failures


def scenario_sequential_single(binary, workspace):
    extension = """
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
export default (pi) => {
  pi.registerTool({
    name: "slow", label: "Slow", description: "Slow tool", executionMode: "sequential",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      await sleep(200);
      return {content: [{type: "text", text: "slow: " + params.value}], details: {value: params.value}};
    },
  });
};
"""
    return mode_scenario(binary, workspace, [
        {"id": "tool-1", "name": "slow", "arguments": {"value": "first"}},
        {"id": "tool-2", "name": "slow", "arguments": {"value": "second"}},
    ], extension, ["tool-1", "tool-2"], ["tool-1", "tool-2"], "sequential")


def scenario_sequential_mixed(binary, workspace):
    extension = two_tool_extension("await sleep(200);", "", first_sheet='executionMode: "sequential",')
    return mode_scenario(binary, workspace, [
        {"id": "tool-1", "name": "slow", "arguments": {"value": "a"}},
        {"id": "tool-2", "name": "fast", "arguments": {"value": "b"}},
    ], extension, ["tool-1", "tool-2"], ["tool-1", "tool-2"], "sequential")


def scenario_parallel_mode(binary, workspace):
    extension = """
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool", executionMode: "parallel",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      if (params.value === "first") await sleep(200);
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {value: params.value}};
    },
  });
};
"""
    run = Run(binary, workspace, [
        {"calls": [
            {"id": "tool-1", "name": "echo", "arguments": {"value": "first"}},
            {"id": "tool-2", "name": "echo", "arguments": {"value": "second"}},
        ], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    sequence = tool_sequence(observation)
    failures.extend(compare_sequence(sequence, ["tool-1", "tool-2"], ["tool-2", "tool-1"], "parallel"))
    results = [row["toolCallId"] for row in observation["messages"] if row["role"] == "toolResult"]
    failure(failures, results == ["tool-1", "tool-2"], f"persisted order {results}")
    return {"observation": observation, "failures": failures, "timing": run.seconds}


TURN_END_EXTENSION = """
import {appendFileSync} from "node:fs";
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {value: params.value}};
    },
  });
  pi.on("turn_end", (event) => {
    appendFileSync("turn-end.jsonl", JSON.stringify({
      message: event.message && event.message.role,
      toolResults: (event.toolResults || []).map((result) => result.toolCallId),
      outcome: event.outcome,
    }) + "\\n");
  });
};
"""


def scenario_turn_end_hook(binary, workspace):
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "echo", "arguments": {"value": "hello"}}], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=TURN_END_EXTENSION).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    kinds = [(row["event"], row.get("role")) for row in observation["events"]]
    pair = next(
        (index for index in range(len(kinds) - 1)
         if kinds[index] == ("message_end", "toolResult") and kinds[index + 1] == ("turn_end", "assistant")),
        None,
    )
    failure(failures, pair is not None, f"tool result then turn_end: {kinds}")
    path = workspace / "turn-end.jsonl"
    failure(failures, path.exists(), "turn_end hook did not run")
    hooks = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
    failure(failures, hooks and hooks[0].get("message") == "assistant", f"hook message {hooks}")
    failure(failures, hooks and hooks[0].get("toolResults") == ["tool-1"], f"hook toolResults {hooks}")
    failure(failures, hooks and hooks[0].get("outcome") == "completed", f"hook outcome {hooks}")
    return {"observation": observation, "failures": failures, "extra": hooks}


def terminate_extension(count, block=None):
    tools = []
    names = ["echo"] if count == 1 else ["echo", "echo2"]
    for index, name in enumerate(names):
        tools.append(f"""
  pi.registerTool({{
    name: {json.dumps(name)}, label: {json.dumps(name.title())}, description: "Echo tool",
    parameters: {{type: "object", properties: {{value: {{type: "string"}}}}}},
    async execute(toolCallId, params) {{
      return {{content: [{{type: "text", text: "echoed: " + params.value}}], details: {{value: params.value}}, terminate: true}};
    }},
  }});
""")
    hook = ""
    if block:
        hook = f"""
  pi.on("tool_call", (event) => {{
    if (event.toolName === "echo") return {{block: true, reason: "Blocked by policy", terminate: true}};
  }});
"""
    return "export default (pi) => {\n" + "\n".join(tools) + hook + "};\n"


def scenario_action_end_events(binary, workspace):
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "echo", "arguments": {"value": "hello"}}], "reason": "tool_calls"},
        {"text": "should not run", "reason": "stop"},
    ], extension=terminate_extension(1)).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    expected = [
        "agent_start", "turn_start", "message_start", "message_end",
        "message_start", "message_end", "message_start", "message_end",
        "tool_execution_start", "tool_execution_end",
        "message_start", "message_end", "turn_end", "agent_end",
    ]
    kinds = [row["event"] for row in observation["events"] if row["event"] != "message_update"]
    failure(failures, kinds == expected, f"event list {kinds}")
    roles = message_roles(observation)
    failure(failures, roles == ["system", "user", "assistant", "toolResult"], f"roles {roles}")
    failure(failures, len(run.provider.requests) == 1, f"requests {len(run.provider.requests)}")
    return {"observation": observation, "failures": failures}


def scenario_terminate_all(binary, workspace):
    run = Run(binary, workspace, [
        {"calls": [
            {"id": "tool-1", "name": "echo", "arguments": {"value": "one"}},
            {"id": "tool-2", "name": "echo2", "arguments": {"value": "two"}},
        ], "reason": "tool_calls"},
        {"text": "should not run", "reason": "stop"},
    ], extension=terminate_extension(2)).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    failure(failures, len(run.provider.requests) == 1, f"requests {len(run.provider.requests)}")
    results = sorted(row["toolCallId"] for row in observation["messages"] if row["role"] == "toolResult")
    failure(failures, results == ["tool-1", "tool-2"], f"tool results {results}")
    turns = [row for row in observation["events"] if row["event"] == "turn_end"]
    failure(failures, len(turns) == 1, f"turn_end count {len(turns)}")
    ends = sorted(tool_id for kind, tool_id in tool_sequence(observation) if kind == "tool_execution_end")
    # Parallel tools finish in arrival order; upstream asserts the stop, not that order.
    return {
        "observation": {
            "requests": len(run.provider.requests),
            "roles": message_roles(observation),
            "results": results,
            "turnEnds": len(turns),
            "ends": ends,
        },
        "failures": failures,
    }


def scenario_blocked_terminate(binary, workspace):
    extension = terminate_extension(1, block=True)
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "echo", "arguments": {"value": "hello"}}], "reason": "tool_calls"},
        {"text": "should not run", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    failure(failures, len(run.provider.requests) == 1, f"requests {len(run.provider.requests)}")
    results = [row for row in observation["messages"] if row["role"] == "toolResult"]
    failure(failures, len(results) == 1, f"tool results {results}")
    if results:
        failure(failures, results[0]["isError"] is True, "blocked result isError")
        failure(failures, results[0]["content"] == ["Blocked by policy"], f"blocked content {results[0]['content']}")
    return {"observation": observation, "failures": failures}


def scenario_mixed_terminate(binary, workspace):
    extension = """
import {appendFileSync} from "node:fs";
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      appendFileSync("executed", params.value + "\\n");
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {value: params.value}};
    },
  });
  pi.on("tool_call", (event) => {
    if (event.toolName === "echo" && event.input.value === "first")
      return {block: true, reason: "Blocked first", terminate: true};
  });
};
"""
    run = Run(binary, workspace, [
        {"calls": [
            {"id": "tool-1", "name": "echo", "arguments": {"value": "first"}},
            {"id": "tool-2", "name": "echo", "arguments": {"value": "second"}},
        ], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    executed = (workspace / "executed").read_text().split() if (workspace / "executed").exists() else []
    failure(failures, executed == ["second"], f"executed {executed}")
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
    return {"observation": observation, "failures": failures}


def scenario_parallel_terminate(binary, workspace):
    extension = """
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool", executionMode: "parallel",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {value: params.value},
              terminate: params.value === "first"};
    },
  });
};
"""
    run = Run(binary, workspace, [
        {"calls": [
            {"id": "tool-1", "name": "echo", "arguments": {"value": "first"}},
            {"id": "tool-2", "name": "echo", "arguments": {"value": "second"}},
        ], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
    roles = message_roles(observation)
    failure(failures, roles == ["system", "user", "assistant", "toolResult", "toolResult", "assistant"], f"roles {roles}")
    results = sorted(row["toolCallId"] for row in observation["messages"] if row["role"] == "toolResult")
    ends = sorted(tool_id for kind, tool_id in tool_sequence(observation) if kind == "tool_execution_end")
    return {
        "observation": {
            "requests": len(run.provider.requests),
            "roles": roles,
            "results": results,
            "ends": ends,
        },
        "failures": failures,
    }


def scenario_after_terminate(binary, workspace):
    extension = """
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {value: params.value}};
    },
  });
  pi.on("tool_result", (event) => ({terminate: true}));
};
"""
    run = Run(binary, workspace, [
        {"calls": [{"id": "tool-1", "name": "echo", "arguments": {"value": "hello"}}], "reason": "tool_calls"},
        {"text": "should not run", "reason": "stop"},
    ], extension=extension).execute()
    observation = run.observation()
    failures = []
    failure(failures, run.exit == 0, f"exit {run.exit}: {run.stderr[-400:]}")
    # The extension tool_result hook cannot set terminate (Pi's afterToolCall wrapper
    # does not forward it), so both runtimes continue with a second request. The
    # upstream case exercises the public agent-core hook directly.
    failure(failures, len(run.provider.requests) == 2, f"requests {len(run.provider.requests)}")
    roles = message_roles(observation)
    failure(failures, roles[-1] == "assistant", f"roles {roles}")
    return {"observation": observation, "failures": failures}


VALIDATION_EXTENSION = """
import {appendFileSync} from "node:fs";
const note = (text) => appendFileSync("hooks", text + "\\n");
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    outputSchema: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params, signal, onUpdate) {
      onUpdate({content: [{type: "text", text: "partial"}], details: {}});
      return {content: [{type: "text", text: "echoed: " + params.value}], details: {},
              structuredContent: {value: params.value}};
    },
  });
  pi.registerTool({
    name: "failing", label: "Failing", description: "Returns an error result",
    parameters: {type: "object", properties: {}},
    async execute() {
      return {content: [{type: "text", text: "bad"}], details: {partial: true}, isError: true};
    },
  });
  pi.on("tool_call", (event) => {
    note("before " + event.toolCallId);
    if (event.toolName === "echo" && event.input.value === "blocked")
      return {block: true, reason: "nope"};
  });
  pi.on("tool_result", (event) => {
    note("after " + event.toolCallId);
  });
};
"""


VALIDATION_CALLS = {
    "a": {"id": "a", "name": "echo", "arguments": {"value": "a"}},
    "b": {"id": "b", "name": "echo", "arguments": {"value": {"nested": True}}},
    "c": {"id": "c", "name": "echo", "arguments": {"value": "blocked"}},
    "d": {"id": "d", "name": "missing", "arguments": {}},
    "e": {"id": "e", "name": "failing", "arguments": {}},
}


def validation_subrun(binary, workspace, key):
    call = VALIDATION_CALLS[key]
    run = Run(binary, workspace, [
        {"calls": [call], "reason": "tool_calls"},
        {"text": "done", "reason": "stop"},
    ], extension=VALIDATION_EXTENSION).execute()
    observation = run.observation()
    hooks = (workspace / "hooks").read_text().split() if (workspace / "hooks").exists() else []
    ends = [row for row in observation["tools"] if row["event"] == "tool_execution_end"]
    results = [row for row in observation["messages"] if row["role"] == "toolResult"]
    return run, observation, hooks, ends, results


def scenario_tool_validation(binary, workspace):
    failures = []
    extra = {}
    for key in VALIDATION_CALLS:
        root = workspace / key
        root.mkdir(parents=True)
        run, observation, hooks, ends, results = validation_subrun(binary, root, key)
        failure(failures, run.exit == 0, f"{key}: exit {run.exit}: {run.stderr[-300:]}")
        end = ends[0] if ends else {}
        result = results[0] if results else {}
        content = " ".join(end.get("result", {}).get("content") or [])
        if key == "a":
            failure(failures, end.get("isError") is False, f"a: end {end}")
            failure(failures, end.get("result", {}).get("structuredContent") == {"value": "a"}, f"a: structured {end}")
            failure(failures, hooks == ["before", "a", "after", "a"], f"a: hooks {hooks}")
        elif key == "b":
            failure(failures, end.get("isError") is True, f"b: end {end}")
            failure(failures, 'Validation failed for tool "echo"' in content, f"b: content {content!r}")
            failure(failures, hooks == [], f"b: hooks reached {hooks}")
        elif key == "c":
            failure(failures, end.get("isError") is True, f"c: end {end}")
            failure(failures, content == "nope", f"c: content {content!r}")
            failure(failures, hooks == ["before", "c"], f"c: hooks {hooks}")
        elif key == "d":
            failure(failures, end.get("isError") is True, f"d: end {end}")
            failure(failures, content == "Tool missing not found", f"d: content {content!r}")
            failure(failures, hooks == [], f"d: hooks {hooks}")
        elif key == "e":
            failure(failures, end.get("isError") is True, f"e: end {end}")
            failure(failures, end.get("result", {}).get("details") == {"partial": True}, f"e: details {end}")
            failure(failures, hooks == ["before", "e", "after", "e"], f"e: hooks {hooks}")
        extra[key] = {"hooks": hooks, "end": end}
    return {"observation": extra, "failures": failures}


STRUCTURED_EXTENSION = """
export default (pi) => {
  pi.registerTool({
    name: "echo", label: "Echo", description: "Echo tool",
    parameters: {type: "object", properties: {value: {type: "string"}}},
    async execute(toolCallId, params) {
      return {content: [{type: "text", text: "original"}], details: {note: "kept"},
              structuredContent: {value: "original"}};
    },
  });
  pi.on("tool_result", (event) => {
    const patch = process.env.PROBE_PATCH ? JSON.parse(process.env.PROBE_PATCH) : null;
    return patch || undefined;
  });
};
"""

STRUCTURED_VARIANTS = {
    "content": {"content": [{"type": "text", "text": "redacted"}]},
    "structured": {"structuredContent": {"value": "replaced"}},
    "both": {"content": [{"type": "text", "text": "redacted"}], "structuredContent": {"value": "both"}},
    "details": {"details": {"note": "kept"}},
}


def scenario_structured_content(binary, workspace):
    failures = []
    extra = {}
    for key, patch in STRUCTURED_VARIANTS.items():
        root = workspace / key
        root.mkdir(parents=True)
        run = Run(binary, root, [
            {"calls": [{"id": "x", "name": "echo", "arguments": {"value": "original"}}], "reason": "tool_calls"},
            {"text": "done", "reason": "stop"},
        ], extension=STRUCTURED_EXTENSION, env_extra={"PROBE_PATCH": json.dumps(patch)}).execute()
        observation = run.observation()
        ends = [row for row in observation["tools"] if row["event"] == "tool_execution_end"]
        end = ends[0] if ends else {}
        result = end.get("result") or {}
        content = result.get("content")
        structured = result.get("structuredContent")
        failures.extend(structured_expectation(key, content, structured, result.get("details")))
        extra[key] = {"content": content, "structuredContent": structured, "details": result.get("details")}
    return {"observation": extra, "failures": failures}


def structured_expectation(key, content, structured, details):
    failures = []
    if key == "content":
        failure(failures, content == ["redacted"], f"content patch {content}")
        failure(failures, structured is None, f"structuredContent must be dropped when only content replaced: {structured}")
        failure(failures, details == {"note": "kept"}, f"details kept {details}")
    elif key == "structured":
        failure(failures, content == ["original"], f"content kept {content}")
        failure(failures, structured == {"value": "replaced"}, f"structured replaced {structured}")
    elif key == "both":
        failure(failures, content == ["redacted"], f"content {content}")
        failure(failures, structured == {"value": "both"}, f"structured {structured}")
    else:
        failure(failures, content == ["original"], f"content {content}")
        failure(failures, structured == {"value": "original"}, f"structured {structured}")
    return failures


SCENARIOS = {
    "basic": scenario_basic,
    "tool_turn": scenario_tool_turn,
    "length": scenario_length,
    "mutated_args": scenario_mutated_args,
    "prepare_args": scenario_prepare_args,
    "parallel_order": scenario_parallel_order,
    "queue_steering": scenario_queue_steering,
    "sequential_single": scenario_sequential_single,
    "sequential_mixed": scenario_sequential_mixed,
    "parallel_mode": scenario_parallel_mode,
    "turn_end_hook": scenario_turn_end_hook,
    "action_end_events": scenario_action_end_events,
    "terminate_all": scenario_terminate_all,
    "blocked_terminate": scenario_blocked_terminate,
    "mixed_terminate": scenario_mixed_terminate,
    "parallel_terminate": scenario_parallel_terminate,
    "after_terminate": scenario_after_terminate,
    "tool_validation": scenario_tool_validation,
    "structured_content": scenario_structured_content,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--official", required=True, type=pathlib.Path)
    parser.add_argument("--rust", type=pathlib.Path, default=pathlib.Path("target/debug/pi-port"))
    parser.add_argument("--only", action="append", choices=sorted(SCENARIOS))
    parser.add_argument("--json", help="write the machine-readable run result here")
    args = parser.parse_args()
    official = args.official.resolve(strict=True)
    rust = args.rust.resolve(strict=True)
    started = time.monotonic()
    summary = {"scenarios": {}, "total_seconds": 0}
    with tempfile.TemporaryDirectory(prefix="pi-agent-loop-") as temporary:
        workspace = pathlib.Path(temporary)
        selected = args.only or list(SCENARIOS)
        mismatch = False
        for scenario in selected:
            outcomes = {}
            for label, binary in (("official", official), ("rust", rust)):
                root = workspace / scenario / label
                root.mkdir(parents=True)
                began = time.monotonic()
                outcome = SCENARIOS[scenario](binary, root)
                outcomes[label] = {
                    "observation": outcome["observation"],
                    "failures": outcome["failures"],
                    "seconds": round(time.monotonic() - began, 3),
                }
            agrees = outcomes["official"]["observation"] == outcomes["rust"]["observation"]
            ok = not outcomes["official"]["failures"] and not outcomes["rust"]["failures"] and agrees
            mismatch |= not ok
            summary["scenarios"][scenario] = {
                "agrees": agrees,
                "ok": ok,
                "official": outcomes["official"],
                "rust": outcomes["rust"],
            }
            print(f"{scenario:22} {'ok' if ok else 'FAIL'} official={outcomes['official']['seconds']}s "
                  f"rust={outcomes['rust']['seconds']}s agrees={agrees}")
            for label in ("official", "rust"):
                for message in outcomes[label]["failures"]:
                    print(f"  {label}: {message}")
            if not agrees:
                print("  observation mismatch")
                print("  official:", json.dumps(outcomes["official"]["observation"])[:1200])
                print("  rust:    ", json.dumps(outcomes["rust"]["observation"])[:1200])
        summary["total_seconds"] = round(time.monotonic() - started, 3)
        print(f"total {summary['total_seconds']}s")
        if args.json:
            pathlib.Path(args.json).write_text(json.dumps(summary, indent=2) + "\n")
    return int(mismatch)


if __name__ == "__main__":
    sys.exit(main())

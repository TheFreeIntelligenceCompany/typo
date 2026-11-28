#!/usr/bin/env python3
"""Branch summary assertions run against official Pi and the Rust CLI.

Both binaries open the same on-disk session, talk to the same loopback
provider and are driven through /tree (tmux) or RPC. Each upstream assertion is
checked against the captured request and the saved session.

    branch-summaries.py PI RUST {summarization,extensions,related,compaction,rpc} [--json OUT]

Needs tmux. Exits non-zero when any Rust or Pi assertion fails; `related`
holds observations outside the five upstream cases.
"""
import argparse
import json
import os
import queue
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TOOL_ERROR = "Branch summarization attempted to call a tool"
LENGTH_ERROR = "Branch summarization failed: generation hit the token cap and the summary is incomplete"
EXTENSION_USAGE = {
    "input": 10, "output": 20, "cacheRead": 30, "cacheWrite": 40, "totalTokens": 100,
    "cost": {"input": 0.1, "output": 0.2, "cacheRead": 0.3, "cacheWrite": 0.4, "total": 1},
}
EXTENSION_TEXT = "Summary provided by extension"


class Provider:
    """Loopback provider that records every request."""

    def __init__(self):
        self.requests, self.reply = [], "text"
        self.summary_gate = None
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                owner.requests.append({"path": self.path, "body": body})
                status = {"error": 400, "flaky": 503 if len(owner.requests) == 1 else 200}.get(owner.reply, 200)
                if status != 200:
                    message = "FIXTURE-REJECTED" if status == 400 else "service unavailable"
                    data = json.dumps({"type": "error", "error": {"type": "api_error", "message": message}}).encode()
                    self.send_response(status)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(data)))
                    self.end_headers()
                    self.wfile.write(data)
                    return
                route = self.path.split("?")[0]
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Connection", "close")
                self.end_headers()
                if gate := owner.summary_gate:
                    started, release = gate
                    started.set()
                    if not release.wait(60):
                        return
                events = anthropic if route.endswith("/messages") else completions
                for name, data in events(owner.reply, body):
                    prefix = f"event: {name}\n" if name else ""
                    text = data if isinstance(data, str) else json.dumps(data)
                    try:
                        self.wfile.write(f"{prefix}data: {text}\n\n".encode())
                        self.wfile.flush()
                    except (BrokenPipeError, ConnectionResetError):
                        return

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"


def completions(reply, body):
    def chunk(delta, finish=None, usage=None):
        value = {"id": "c", "object": "chat.completion.chunk", "model": body["model"],
                 "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
        if usage:
            value["usage"] = usage
        return None, value

    usage = {"prompt_tokens": 7, "completion_tokens": 3, "total_tokens": 10}
    if reply == "tool":
        yield chunk({"tool_calls": [{"index": 0, "id": "call1", "type": "function", "function": {
            "name": "bash", "arguments": json.dumps({"command": "touch TOOL-RAN"})}}]})
        yield chunk({}, "tool_calls", usage)
    elif reply == "length":
        yield chunk({"content": "PARTIAL-SUMMARY"})
        yield chunk({}, "length", usage)
    elif reply == "empty":
        yield chunk({}, "stop", usage)
    else:
        yield chunk({"content": "FIXTURE-SUMMARY"})
        yield chunk({}, "stop", usage)
    yield None, "[DONE]"


def anthropic(reply, body):
    def event(kind, **fields):
        return kind, dict(type=kind, **fields)

    yield event("message_start", message={
        "id": "m", "type": "message", "role": "assistant", "model": body["model"], "content": [],
        "usage": {"input_tokens": 7, "output_tokens": 0}})
    if reply == "tool":
        yield event("content_block_start", index=0, content_block={
            "type": "tool_use", "id": "call1", "name": "bash", "input": {}})
        yield event("content_block_delta", index=0, delta={
            "type": "input_json_delta", "partial_json": json.dumps({"command": "touch TOOL-RAN"})})
        stop = "tool_use"
    else:
        yield event("content_block_start", index=0, content_block={"type": "text", "text": ""})
        text = "PARTIAL-SUMMARY" if reply == "length" else "FIXTURE-SUMMARY"
        yield event("content_block_delta", index=0, delta={"type": "text_delta", "text": text})
        stop = "max_tokens" if reply == "length" else "end_turn"
    yield event("content_block_stop", index=0)
    yield event("message_delta", delta={"stop_reason": stop}, usage={"output_tokens": 3})
    yield event("message_stop")


def message(id_, parent, role, text):
    stamp = 1700000000000
    value = {"role": role, "timestamp": stamp,
             "content": [{"type": "text", "text": text}]}
    if role == "assistant":
        value.update(api="anthropic-messages", provider="anthropic", model="test", stopReason="stop",
                     usage={"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2,
                            "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}})
    return {"type": "message", "id": id_, "parentId": parent,
            "timestamp": "2026-01-01T00:00:00.000Z", "message": value}


class Box:
    """One binary with a fresh project, agent directory and session."""

    def __init__(self, root, binary, provider, api="openai-completions", max_tokens=8192, extension=None):
        self.binary, self.provider = str(binary), provider
        self.project, self.agent = root / "project", root / "agent"
        self.project.mkdir(parents=True)
        self.agent.mkdir()
        provider.requests.clear()
        base = provider.url if api == "anthropic-messages" else provider.url + "/v1"
        (self.agent / "models.json").write_text(json.dumps({"providers": {"fixture": {
            "baseUrl": base, "api": api, "apiKey": "fixture", "models": [{
                "id": "summary-model", "contextWindow": 200000, "maxTokens": max_tokens,
                "reasoning": False}]}}}))
        (self.agent / "settings.json").write_text(json.dumps(
            {"defaultProvider": "fixture", "defaultModel": "summary-model"}))
        # The four-message tree of the upstream extension case.
        self.session = root / "session.jsonl"
        records = [{"type": "session", "version": 3, "id": "branch-session",
                    "timestamp": "2026-01-01T00:00:00.000Z", "cwd": str(self.project)},
                   message("u1", None, "user", "first branch"),
                   message("a1", "u1", "assistant", "first reply"),
                   message("u2", "a1", "user", "abandoned branch work"),
                   message("a2", "u2", "assistant", "abandoned reply")]
        self.session.write_text("".join(json.dumps(r) + "\n" for r in records))
        self.extensions = []
        if extension:
            path = root / "extension.ts"
            path.write_text(extension)
            self.extensions = ["-e", str(path)]
        self.env = {"PATH": os.environ["PATH"], "HOME": str(root), "TERM": "xterm-256color",
                    "PI_CODING_AGENT_DIR": str(self.agent), "PI_OFFLINE": "1", "LANG": "en_US.UTF-8"}
        self.command = [self.binary, "--session", str(self.session), *self.extensions]

    def entries(self):
        return [json.loads(line) for line in self.session.read_text().splitlines()]

    def summaries(self):
        return [e for e in self.entries() if e.get("type") == "branch_summary"]

    def tree_navigate(self, expect, then=None):
        """/tree, select the root user message, choose Summarize, wait for `expect`."""
        command = "env -i " + " ".join(shlex.quote(f"{k}={v}") for k, v in self.env.items())
        command += " " + shlex.join(self.command) + "; sleep 60"

        def screen():
            text = subprocess.run([*tmux, "capture-pane", "-p", "-J", "-t", "p"],
                                  capture_output=True, text=True).stdout
            return "\n".join(line.rstrip() for line in text.splitlines() if line.strip())

        def wait(marker, timeout=30):
            end = time.monotonic() + timeout
            while time.monotonic() < end:
                text = screen()
                if marker in text:
                    return text
                time.sleep(0.1)
            raise AssertionError(f"no {marker!r} on screen:\n{screen()}")

        def keys(*args):
            subprocess.run([*tmux, "send-keys", "-t", "p", *args], check=True)

        # Keep the Unix socket path short on macOS and remove it after tmux exits.
        with tempfile.TemporaryDirectory(prefix="pi-branch-", dir="/tmp") as directory:
            tmux = ["tmux", "-S", str(Path(directory) / "socket"), "-f", "/dev/null"]
            subprocess.run([*tmux, "new-session", "-d", "-s", "p", "-x", "200", "-y", "45",
                            "-c", str(self.project), command], check=True)
            try:
                wait("abandoned reply")
                time.sleep(0.5)
                keys("-l", "/tree")
                time.sleep(0.3)
                keys("Enter")
                wait("Session Tree")
                time.sleep(0.3)
                keys("-l", "first branch")
                time.sleep(0.5)
                keys("Enter")
                wait("Summarize with custom prompt")
                self.before = self.session.read_bytes()
                keys("Down")
                time.sleep(0.2)
                keys("Enter")
                text = wait(expect)
                if then:
                    wait(then)
                time.sleep(1.0)  # let any follow-up write or request happen
                return text
            finally:
                subprocess.run([*tmux, "kill-server"], capture_output=True)

    def rpc(self, commands):
        """Send commands one at a time and return {id: response}."""
        proc = subprocess.Popen([*self.command, "--mode", "rpc"], cwd=self.project, env=self.env,
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True)
        timer = threading.Timer(40, proc.kill)
        timer.start()
        responses, events = {}, []
        try:
            for index, command in enumerate(commands):
                command = dict(command, id=f"r{index}")
                proc.stdin.write(json.dumps(command) + "\n")
                proc.stdin.flush()
                while True:
                    line = proc.stdout.readline()
                    if not line:
                        raise AssertionError("RPC ended early: " + proc.stderr.read()[-2000:])
                    value = json.loads(line)
                    if value.get("type") == "response" and value.get("id") == command["id"]:
                        responses[index] = value
                        break
                    events.append(value)
                time.sleep(0.5)  # extension commands finish after their response
        finally:
            timer.cancel()
            proc.stdin.close()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        return responses, events


def check(condition, text):
    if not condition:
        raise AssertionError(text)


# --- upstream branch-summarization.test.ts ----------------------------------

def request_cap(root, binary, provider, api, max_tokens, expected):
    box = Box(root, binary, provider, api, max_tokens)
    provider.reply = "text"
    box.tree_navigate("Navigated to")
    check(len(provider.requests) == 1, f"{len(provider.requests)} requests")
    body = provider.requests[0]["body"]
    limits = {k: body[k] for k in ("max_tokens", "max_completion_tokens", "max_output_tokens") if k in body}
    check("<conversation>" in json.dumps(body), "not a summary request")
    check(list(limits.values()) == [expected], f"output limit {limits}, expected exactly {expected}")
    check("tool_choice" not in body, f"tool_choice={body.get('tool_choice')}")
    found = box.summaries()
    check(len(found) == 1 and "FIXTURE-SUMMARY" in found[0]["summary"], f"summary not saved: {found}")
    return {"limit": limits, "tool_choice": "absent", "request_keys": sorted(body)}


def rejected(root, binary, provider, api, reply, error):
    box = Box(root, binary, provider, api)
    provider.reply = reply
    screen = box.tree_navigate("Branch summarization")
    check(error in screen, f"full error text missing:\n{screen}")
    check(box.session.read_bytes() == box.before,
          "session changed: " + box.session.read_bytes()[len(box.before):].decode())
    check(not box.summaries(), "a summary was saved")
    check("PARTIAL-SUMMARY" not in box.session.read_text(), "partial text saved")
    check(not (box.project / "TOOL-RAN").exists(), "the tool ran")
    check(len(provider.requests) == 1, f"{len(provider.requests)} requests")
    line = next(l.strip() for l in screen.splitlines() if "Branch summarization" in l)
    return {"screen": line, "session": "unchanged", "requests": 1}


SUMMARIZATION = {
    47: ("does not override tool choice for branch summaries",
         lambda r, b, p, a: request_cap(r, b, p, a, 8192, 4096)),
    68: ("clamps the branch summary output cap to the model limit",
         lambda r, b, p, a: request_cap(r, b, p, a, 1024, 1024)),
    88: ("rejects tool calls from branch summaries",
         lambda r, b, p, a: rejected(r, b, p, a, "tool", TOOL_ERROR)),
    112: ("rejects length-limited branch summaries",
          lambda r, b, p, a: rejected(r, b, p, a, "length", LENGTH_ERROR)),
}


# --- upstream branch-summary-extensions.test.ts -----------------------------

def extension_source(extra=""):
    return """export default function (pi) {
  pi.on("session_before_tree", () => (%s));
  pi.registerCommand("jump", { handler: async (args, ctx) => {
    const [target, mode] = args.split(" ");
    try {
      const result = await ctx.navigateTree(target, { summarize: mode !== "plain" });
      ctx.ui.notify("JUMP " + JSON.stringify(result), "info");
    } catch (error) {
      ctx.ui.notify("JUMP-ERROR " + error.message, "error");
    }
  } });
%s}
""" % (json.dumps({"summary": {"summary": EXTENSION_TEXT, "usage": EXTENSION_USAGE}}), extra)


def check_extension_summary(box, stats):
    found = box.summaries()
    check(len(found) == 1, f"saved summaries: {found}; appended: {box.entries()[5:]}")
    entry = found[0]
    # Opening a session may append settings entries after a2, so the abandoned
    # leaf is whatever entry was current when navigation started.
    entries = box.entries()
    leaf = entries[entries.index(entry) - 1]
    parents = {e.get("id"): e.get("parentId") for e in entries}
    chain = leaf.get("id")
    while chain not in (None, "a2"):
        chain = parents.get(chain)
    check(chain == "a2", f"entry before the summary is not on the abandoned branch: {leaf}")
    expected = {"parentId": None, "fromId": leaf["id"], "fromHook": True,
                "summary": EXTENSION_TEXT, "usage": EXTENSION_USAGE}
    for key, value in expected.items():
        check(key in entry and entry[key] == value,
              f"{key}: {entry.get(key, '<absent>')!r}, expected {value!r}; entry {entry}")
    check(stats["tokens"] == {"input": 12, "output": 22, "cacheRead": 30, "cacheWrite": 40, "total": 104},
          f"tokens {stats['tokens']}")
    check(stats["cost"] == 1, f"cost {stats['cost']}")
    return {"entry": {k: entry[k] for k in expected}, "tokens": stats["tokens"], "cost": stats["cost"]}


def extension_through_tree(root, binary, provider, api):
    box = Box(root, binary, provider, api, extension=extension_source())
    box.tree_navigate("Navigated to")
    check(not provider.requests, "the model was called although the extension supplied a summary")
    responses, _ = box.rpc([{"type": "get_session_stats"}])
    return check_extension_summary(box, responses[0]["data"])


def extension_through_command(root, binary, provider, api):
    box = Box(root, binary, provider, api, extension=extension_source())
    responses, events = box.rpc([{"type": "prompt", "message": "/jump u1"},
                                 {"type": "get_session_stats"}])
    notes = [e.get("message") for e in events if e.get("method") == "notify"]
    check(not any("JUMP-ERROR" in str(n) for n in notes), f"navigateTree failed: {notes}")
    check(not provider.requests, "the model was called")
    live = check_extension_summary(box, responses[1]["data"])
    reopened, _ = box.rpc([{"type": "get_session_stats"}])
    check_extension_summary(box, reopened[0]["data"])
    return dict(live, reopened="same totals")


EXTENSIONS = {
    15: ("persists extension-provided summary usage in session totals",
         {"/tree": extension_through_tree, "ctx.navigateTree over RPC": extension_through_command}),
}


# --- related behaviour outside the five cases -------------------------------

def command_default_summarizer(root, binary, provider, api):
    """ctx.navigateTree(..., {summarize: true}) with no extension summary."""
    source = extension_source().replace(
        'pi.on("session_before_tree", () => (', 'void (() => (')
    box = Box(root, binary, provider, api, extension=source)
    provider.reply = "text"
    _, events = box.rpc([{"type": "prompt", "message": "/jump u1"}])
    notes = [e.get("message") for e in events if e.get("method") == "notify"]
    found = box.summaries()
    check(len(provider.requests) == 1 and len(found) == 1 and "FIXTURE-SUMMARY" in found[0]["summary"],
          f"requests={len(provider.requests)} notes={notes} summaries={found}")
    check(found[0].get("fromId") and found[0].get("fromHook") is False, f"entry {found[0]}")
    return {"notes": notes}


def command_without_summary(root, binary, provider, api):
    """An extension summary is ignored when the caller did not ask to summarize."""
    box = Box(root, binary, provider, api, extension=extension_source())
    _, events = box.rpc([{"type": "prompt", "message": "/jump u1 plain"}])
    notes = [e.get("message") for e in events if e.get("method") == "notify"]
    appended = box.entries()[5:]
    check(not [e for e in appended if EXTENSION_TEXT in json.dumps(e)], f"summary saved: {appended}")
    return {"notes": notes}


def tree_empty_reply(root, binary, provider, api):
    """A successful but empty reply is saved as the preamble-only summary."""
    box = Box(root, binary, provider, api)
    provider.reply = "empty"
    box.tree_navigate("Navigated to")
    found = box.summaries()
    check(len(found) == 1, f"summaries {found}")
    return {"summary": found[0]["summary"]}


def tree_provider_error(root, binary, provider, api):
    """A provider rejection reports the upstream prefix and leaves the session alone."""
    box = Box(root, binary, provider, api)
    provider.reply = "error"
    screen = box.tree_navigate("FIXTURE-REJECTED")
    check(box.session.read_bytes() == box.before, "session changed")
    lines = [l.strip() for l in screen.splitlines() if "FIXTURE-REJECTED" in l]
    check(any("Branch summarization failed:" in l for l in lines), f"error lines {lines}")
    return {"lines": lines}


def tree_transient_error(root, binary, provider, api):
    """One transient failure is retried under the default retry policy."""
    box = Box(root, binary, provider, api)
    provider.reply = "flaky"
    box.tree_navigate("Navigated to")
    check(len(provider.requests) == 2 and box.summaries(), f"{len(provider.requests)} requests")
    return {"requests": len(provider.requests)}


def command_retry_events(root, binary, provider, api):
    """RPC clients see the same summarization retry events."""
    source = extension_source().replace('pi.on("session_before_tree", () => (', 'void (() => (')
    box = Box(root, binary, provider, api, extension=source)
    provider.reply = "flaky"
    _, events = box.rpc([{"type": "prompt", "message": "/jump u1"}, {"type": "get_state"}])
    seen = [e for e in events if str(e.get("type")).startswith("summarization_retry")]
    check(len(provider.requests) == 2 and box.summaries(), f"{len(provider.requests)} requests, events {seen}")
    shape = [(e["type"], sorted(e)) for e in seen]
    check([s[0] for s in shape] == ["summarization_retry_scheduled", "summarization_retry_attempt_start",
                                    "summarization_retry_finished"], f"events {seen}")
    check(seen[1].get("source") == "branchSummary", f"events {seen}")
    return {"events": shape, "scheduled": {k: seen[0][k] for k in ("attempt", "maxAttempts", "delayMs")}}


def command_instruction_override(root, binary, provider, api):
    """Instructions returned by the hook replace the default summary prompt."""
    source = extension_source().replace(
        json.dumps({"summary": {"summary": EXTENSION_TEXT, "usage": EXTENSION_USAGE}}),
        json.dumps({"customInstructions": "HOOK-INSTRUCTIONS", "replaceInstructions": True, "label": "HOOK-LABEL"}))
    box = Box(root, binary, provider, api, extension=source)
    provider.reply = "text"
    box.rpc([{"type": "prompt", "message": "/jump u1"}])
    check(len(provider.requests) == 1, f"{len(provider.requests)} requests")
    prompt = json.dumps(provider.requests[0]["body"])
    check("HOOK-INSTRUCTIONS" in prompt, "hook instructions missing from the request")
    check("## Goal" not in prompt, "default prompt still present")
    labels = [e for e in box.entries() if e.get("type") == "label"]
    check(box.summaries() and labels and labels[0]["label"] == "HOOK-LABEL"
          and labels[0]["targetId"] == box.summaries()[0]["id"], f"labels {labels}")
    return {"label": "on the summary entry"}


def command_provider_error(root, binary, provider, api):
    """A rejected summary reaches the extension as an error and changes nothing."""
    source = extension_source().replace('pi.on("session_before_tree", () => (', 'void (() => (')
    box = Box(root, binary, provider, api, extension=source)
    provider.reply = "error"
    _, events = box.rpc([{"type": "prompt", "message": "/jump u1"}, {"type": "get_state"}])
    notes = [str(e.get("message")) for e in events if e.get("method") == "notify"]
    check(any(n.startswith("JUMP-ERROR Branch summarization failed: 400") for n in notes), f"notes {notes}")
    check(not box.summaries(), "a summary was saved")
    return {"notes": notes}


# --- compaction shares the summarizer ----------------------------------------

def compaction(reply, expect_error=None, requests=None, events=()):
    """RPC `compact` with one provider behaviour."""
    def run(root, binary, provider, api):
        box = Box(root, binary, provider, api)
        (box.agent / "settings.json").write_text(json.dumps({
            "defaultProvider": "fixture", "defaultModel": "summary-model",
            "compaction": {"keepRecentTokens": 1}}))
        provider.reply = reply
        responses, seen = box.rpc([{"type": "compact"}])
        response = responses[0]
        retries = [e for e in seen if str(e.get("type")).startswith("summarization_retry")]
        saved = [e for e in box.entries() if e.get("type") == "compaction"]
        if expect_error:
            check(not response["success"] and expect_error in response.get("error", ""), f"response {response}")
            check(not saved, f"saved {saved}")
        else:
            check(response["success"] and len(saved) == 1, f"response {response}")
        if requests:
            check(len(provider.requests) == requests, f"{len(provider.requests)} requests")
        check([e["type"] for e in retries] == list(events), f"retry events {retries}")
        for event in retries:
            if event["type"] == "summarization_retry_attempt_start":
                check(event.get("source") == "compaction" and event.get("reason") == "manual", f"{event}")
        return {"error": response.get("error"), "requests": len(provider.requests), "saved": len(saved)}
    return run


RETRY_EVENTS = ("summarization_retry_scheduled", "summarization_retry_attempt_start",
                "summarization_retry_finished")
COMPACTION = {
    "compaction retries a transient failure": compaction("flaky", requests=3, events=RETRY_EVENTS),
    "compaction labels a provider rejection": compaction("error", "Summarization failed: 400", requests=1),
    "compaction accepts an empty reply": compaction("empty", requests=2),
    "compaction rejects a length stop": compaction(
        "length", "Summarization failed: generation hit the token cap and the summary is incomplete", requests=1),
    "compaction rejects a tool call": compaction("tool", "Summarization attempted to call a tool", requests=1),
}


def tree_retry_countdown(root, binary, provider, api):
    """While a retry is waiting, /tree shows the attempt and the way to cancel."""
    box = Box(root, binary, provider, api)
    (box.agent / "settings.json").write_text(json.dumps({
        "defaultProvider": "fixture", "defaultModel": "summary-model",
        "retry": {"baseDelayMs": 4000}}))
    provider.reply = "flaky"
    screen = box.tree_navigate("Retrying (1/3) in", then="Navigated to")
    line = next(l for l in screen.splitlines() if "Retrying (1/3) in" in l)
    check("to cancel" in line, f"no cancel hint: {line!r}")
    check(len(provider.requests) == 2 and box.summaries(), f"{len(provider.requests)} requests")
    return {"shown": line.strip(" \u2500")[:80]}


def rpc_during_summary(root, binary, provider, api, abort):
    source = extension_source().replace('pi.on("session_before_tree", () => (', 'void (() => (')
    box = Box(root, binary, provider, api=api, extension=source)
    started, release = threading.Event(), threading.Event()
    provider.reply = "text"
    provider.summary_gate = (started, release)
    frames = queue.Queue()
    observed = []
    proc = subprocess.Popen([*box.command, "--mode", "rpc"], cwd=box.project, env=box.env,
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    def read():
        for line in proc.stdout:
            frames.put(json.loads(line))
        frames.put(None)
    threading.Thread(target=read, daemon=True).start()
    def send(id_, command, **fields):
        proc.stdin.write(json.dumps({"id": id_, "type": command, **fields}) + "\n")
        proc.stdin.flush()
    def response(id_):
        deadline = time.monotonic() + 35
        while not any(frame.get("type") == "response" and frame.get("id") == id_ for frame in observed):
            try:
                frame = frames.get(timeout=max(0, deadline - time.monotonic()))
            except queue.Empty:
                raise AssertionError(f"timed out waiting for {id_}: {observed}") from None
            if frame is None:
                raise AssertionError(f"RPC closed before {id_}: {observed}")
            observed.append(frame)
        result = next(frame for frame in observed if frame.get("type") == "response" and frame.get("id") == id_)
        check(result["success"], str(result))
        return result.get("data", {})
    try:
        send("ready", "get_state")
        response("ready")
        send("initial-messages", "get_messages")
        initial_messages = response("initial-messages")["messages"]
        check([item["role"] for item in initial_messages] == ["user", "assistant", "user", "assistant"],
              "unexpected initial conversation")
        before = box.session.read_bytes()
        previous_leaf = box.entries()[-1]["id"]
        send("jump", "prompt", message="/jump u1")
        check(started.wait(40), "provider received no summary request")
        send("during", "get_state")
        state = response("during")
        check(state["isCompacting"] and not state["isStreaming"], str(state))
        send("during-messages", "get_messages")
        check(response("during-messages")["messages"] == initial_messages,
              "reading messages during the held summary changed the conversation")
        if abort:
            send("cancel", "abort")
            response("cancel")
        else:
            release.set()
        response("jump")
        notes = [frame["message"] for frame in observed if frame.get("method") == "notify"]
        jump = next((json.loads(note[5:]) for note in notes if note.startswith("JUMP ")), None)
        check(jump is not None and jump["cancelled"] == abort, str(notes))
        summaries = box.summaries()
        if abort:
            check(jump == {"cancelled": True}, str(jump))
            check(box.session.read_bytes() == before, "abort changed the saved session")
        else:
            check(len(summaries) == 1 and summaries[0]["parentId"] is None
                  and summaries[0]["fromId"] == previous_leaf, str(summaries))
        send("after", "get_state")
        check(not response("after")["isCompacting"], "summary still active")
        send("messages", "get_messages")
        roles = [message["role"] for message in response("messages")["messages"]]
        check(roles == (["user", "assistant", "user", "assistant"] if abort else ["branchSummary"]), str(roles))
        if abort:
            release.set()
            send("retry", "prompt", message="/jump u1")
            response("retry")
            check(len(box.summaries()) == 1, "navigation after abort did not save its summary")
        return {"cancelled": jump["cancelled"], "saved": len(summaries), "roles": roles,
                "messagesWhileHeld": len(initial_messages)}
    finally:
        release.set()
        provider.summary_gate = None
        proc.kill()
        proc.wait()



RELATED = {
    "navigateTree uses the default summarizer": command_default_summarizer,
    "navigateTree without summarize saves no summary": command_without_summary,
    "empty reply is accepted": tree_empty_reply,
    "provider rejection keeps the upstream error prefix": tree_provider_error,
    "transient provider failure is retried": tree_transient_error,
    "retry countdown is shown in /tree": tree_retry_countdown,
    "navigateTree reports summarization retry events": command_retry_events,
    "hook instructions and label apply to navigateTree": command_instruction_override,
    "navigateTree surfaces a provider rejection": command_provider_error,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("pi", type=Path)
    parser.add_argument("rust", type=Path)
    parser.add_argument("group", choices=["summarization", "extensions", "related", "compaction", "rpc"])
    parser.add_argument("--json", type=Path, help="write observations here")
    args = parser.parse_args()
    binaries = {"pi": args.pi.resolve(strict=True), "rust": args.rust.resolve(strict=True)}
    provider = Provider()
    plan = []
    if args.group == "summarization":
        for line, (title, run) in SUMMARIZATION.items():
            for api in ("openai-completions", "anthropic-messages"):
                plan.append((line, title, api, run))
    elif args.group == "rpc":
        for abort in [False, True]:
            plan.append((0, "abort" if abort else "inspect", "openai-completions",
                         lambda *values, abort=abort: rpc_during_summary(*values, abort)))
    elif args.group == "extensions":
        for line, (title, surfaces) in EXTENSIONS.items():
            for surface, run in surfaces.items():
                plan.append((line, title, surface, run))
    else:
        for title, run in (COMPACTION if args.group == "compaction" else RELATED).items():
            plan.append((0, title, "openai-completions", run))
    results, failed = [], 0
    with tempfile.TemporaryDirectory() as tmp:
        for index, (line, title, variant, run) in enumerate(plan):
            for name, binary in binaries.items():
                api = variant if variant.endswith(("completions", "messages")) else "openai-completions"
                try:
                    observed = run(Path(tmp).resolve() / f"{index}-{name}", binary, provider, api)
                    status = "pass"
                except Exception as error:  # report every failure, then continue
                    observed, status = f"{type(error).__name__}: {error}", "FAIL"
                    failed += 1
                results.append({"line": line, "title": title, "variant": variant, "binary": name,
                                "status": status, "observed": observed})
                print(f"{status} {name:4} L{line} [{variant}] {title}", flush=True)
                if status == "FAIL":
                    print("    " + str(observed)[:1500].replace("\n", "\n    "), flush=True)
    if args.json:
        args.json.write_text(json.dumps(results, indent=2) + "\n")
    print(f"{len(results) - failed} passed, {failed} failed")
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())

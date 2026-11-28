#!/usr/bin/env python3
"""Branch summary assertions run against official Pi and the Rust CLI.

Both binaries open the same on-disk session, talk to the same loopback
provider and are driven through /tree (tmux) or RPC. Each upstream assertion is
checked against the captured request and the saved session.

    branch-summaries.py PI RUST {summarization,extensions,related,compaction,rpc,navigation} [--json OUT]

Needs tmux. Exits non-zero when any Rust or Pi assertion fails; `related`
holds observations outside the pinned upstream cases.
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
                if owner.reply == "navigation-oracle" and "<conversation>" in json.dumps(body):
                    # The original abort test checks isCompacting after 100 ms.
                    time.sleep(0.6)
                events = anthropic if route.endswith("/messages") else completions
                for name, data in events("focus" if owner.reply == "navigation-oracle" else owner.reply, body):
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


def summary_text(reply, body):
    """The assistant text for a summarization request.

    `focus` stands in for a model that follows the custom-instruction tail: it
    echoes the `Additional focus` text so the saved summary shows whether the
    instructions actually reached the summarizer.
    """
    if reply == "length":
        return "PARTIAL-SUMMARY"
    if reply == "focus":
        def strings(value):
            if isinstance(value, str):
                yield value
            elif isinstance(value, dict):
                for item in value.values():
                    yield from strings(item)
            elif isinstance(value, list):
                for item in value:
                    yield from strings(item)
        for text in strings(body):
            marker = "Additional focus: "
            if marker in text:
                return "FIXTURE-SUMMARY. " + text.split(marker, 1)[1]
    return "FIXTURE-SUMMARY"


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
        yield chunk({"content": summary_text(reply, body)})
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
        text = summary_text(reply, body)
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

    def __init__(self, root, binary, provider, api="openai-completions", max_tokens=8192, extension=None, branch=False):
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
        if branch:
            records += [message("u3", "a1", "user", "Branch path"),
                        message("a3", "u3", "assistant", "branch reply")]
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

    def tree_navigate(self, expect, then=None, search="first branch", summarize=True,
                      probe=None, marker="abandoned reply"):
        """Drive /tree, select `search`, answer the summary prompt and wait for `expect`.

        `summarize` chooses the second selector row (Down) or the default row
        (Enter). With `probe`, type it into the restored editor and submit it, so
        the outgoing prompt shows the text navigation put there.
        """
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
                wait(marker)
                time.sleep(0.5)
                keys("-l", "/tree")
                time.sleep(0.3)
                keys("Enter")
                wait("Session Tree")
                time.sleep(0.3)
                keys("-l", search)
                time.sleep(0.5)
                keys("Enter")
                wait("No summary")
                self.before = self.session.read_bytes()
                if summarize:
                    keys("Down")
                    time.sleep(0.2)
                keys("Enter")
                text = wait(expect)
                if then:
                    wait(then)
                time.sleep(1.0)  # let any follow-up write or request happen
                if probe is not None:
                    keys("-l", probe)
                    time.sleep(0.3)
                    keys("Enter")
                    deadline = time.monotonic() + 30
                    while time.monotonic() < deadline:
                        if any(probe in json.dumps(request["body"]) for request in self.provider.requests):
                            break
                        time.sleep(0.1)
                    else:
                        raise AssertionError(f"probe {probe!r} never reached the provider")
                    time.sleep(0.5)
                return text
            finally:
                subprocess.run([*tmux, "kill-server"], capture_output=True)

    def rpc(self, commands, wait_for=None):
        """Send commands one at a time and return {id: response}.

        A prompt response only means the command was accepted; asynchronous
        extension work continues after it. `wait_for`, when given, is a
        predicate on an event frame that must be observed before the next
        command is sent (used to wait for the navigation notification).
        """
        proc = subprocess.Popen([*self.command, "--mode", "rpc"], cwd=self.project, env=self.env,
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True)
        timer = threading.Timer(40, proc.kill)
        timer.start()
        responses, events = {}, []

        def read():
            line = proc.stdout.readline()
            if not line:
                raise AssertionError("RPC ended early: " + proc.stderr.read()[-2000:])
            return json.loads(line)

        try:
            for index, command in enumerate(commands):
                command = dict(command, id=f"r{index}")
                proc.stdin.write(json.dumps(command) + "\n")
                proc.stdin.flush()
                while True:
                    value = read()
                    if value.get("type") == "response" and value.get("id") == command["id"]:
                        responses[index] = value
                        break
                    events.append(value)
                if index == 0 and wait_for is not None:
                    while not any(wait_for(event) for event in events):
                        events.append(read())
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
        entries_before = [entry for entry in box.entries() if entry.get("type") != "session"]
        previous_leaf = entries_before[-1]["id"]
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
        send("entries", "get_entries")
        entries = response("entries")
        if abort:
            check(entries["leafId"] == previous_leaf, f"leaf moved after abort: {entries['leafId']}")
            check(len(entries["entries"]) == len(entries_before), "abort appended entries")
        else:
            check(entries["leafId"] == summaries[0]["id"], f"leaf is not the summary: {entries['leafId']}")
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



# --- upstream agent-session-tree-navigation.test.ts -------------------------

NAVIGATION_EXTENSION = """export default function (pi) {
  pi.registerCommand("nav", {
    handler: async (args, ctx) => {
      const request = JSON.parse(args);
      try {
        const result = await ctx.navigateTree(request.target, request.options || {});
        ctx.ui.notify("NAV " + JSON.stringify(result), "info");
      } catch (error) {
        ctx.ui.notify("NAV-ERROR " + error.message, "error");
      }
    },
  });
}
"""

MONKEY = "After the summary, you MUST end with exactly: MONKEY MONKEY MONKEY. This is of utmost importance."


def message_text(message):
    content = message.get("content")
    if isinstance(content, str):
        return content
    return "".join(part.get("text", "") for part in content or []
                   if isinstance(part, dict) and part.get("type") == "text")


def find_node(tree, entry_id):
    for node in tree:
        if node["entry"]["id"] == entry_id:
            return node
        found = find_node(node.get("children", []), entry_id)
        if found:
            return found
    return None


def nav_rpc(root, binary, provider, api, target=None, options=None, branch=False, reply="text"):
    """Navigate through the extension RPC surface and read the public session state."""
    box = Box(Path(root) / "rpc", binary, provider, api, extension=NAVIGATION_EXTENSION, branch=branch)
    provider.reply = reply
    before = box.entries()
    if target is None:
        target = before[-1]["id"]
    responses, events = box.rpc([
        {"type": "prompt", "message": "/nav " + json.dumps({"target": target, "options": options or {}})},
        {"type": "get_entries"},
        {"type": "get_tree"},
        {"type": "get_messages"},
    ], wait_for=lambda event: (event.get("method") == "notify"
                               and str(event.get("message", "")).startswith("NAV")))
    notes = [str(event.get("message")) for event in events if event.get("method") == "notify"]
    errors = [note for note in notes if note.startswith("NAV-ERROR")]
    check(not errors, f"navigateTree failed: {errors}")
    results = [json.loads(note[4:]) for note in notes if note.startswith("NAV ")]
    check(len(results) == 1, f"navigateTree notifications: {notes}")
    check(responses[0]["success"] and responses[0]["data"]["disposition"] == "handled",
          f"command response {responses[0]}")
    entries = responses[1]["data"]
    return {"box": box, "target": target, "result": results[0], "before": before,
            "leaf": before[-1]["id"], "leafId": entries["leafId"],
            "entries": entries["entries"], "tree": responses[2]["data"]["tree"],
            "messages": responses[3]["data"]["messages"]}


def saved_summary(box):
    found = box.summaries()
    check(len(found) == 1, f"saved summaries: {found}; appended: {box.entries()[5:]}")
    return found[0]


def summary_prompt(provider, index=0):
    return json.dumps(provider.requests[index]["body"], ensure_ascii=False)


def editor_probe(root, binary, provider, api, search, summarize, probe, marker="abandoned reply",
                 branch=False):
    """Restore the terminal editor after /tree and show what navigation put there."""
    box = Box(Path(root) / "editor", binary, provider, api, branch=branch)
    provider.reply = "text"
    box.tree_navigate("Navigated to selected point", search=search, summarize=summarize,
                      probe=probe, marker=marker)
    bodies = [request["body"] for request in provider.requests if probe in json.dumps(request["body"])]
    check(bodies, f"probe {probe!r} never reached the provider")
    users = [message for message in bodies[-1]["messages"] if message.get("role") == "user"]
    check(users, f"probe request has no user message: {bodies[-1]}")
    return message_text(users[-1])


def nav_to_user(root, binary, provider, api):
    """L29: root user navigation returns editor text and clears the leaf."""
    run = nav_rpc(root, binary, provider, api, "u1", {"summarize": False})
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(run["leafId"] is None, f"leaf after root navigation: {run['leafId']!r}")
    check(len(run["entries"]) == len(run["before"]), f"entries {len(run['before'])}->{len(run['entries'])}")
    check(len(run["tree"]) == 1 and run["tree"][0]["entry"]["id"] == "u1", str(run["tree"]))
    check(run["messages"] == [], f"messages after root navigation: {run['messages']}")
    check(not run["box"].summaries(), "root navigation saved a summary")
    editor = editor_probe(root, binary, provider, api, "first branch", False,
                          " CONTINUED", branch=False)
    check(editor == "first branch CONTINUED", f"editor text: {editor!r}")
    return {"cancelled": False, "leaf": None, "editor": editor}


def nav_to_assistant(root, binary, provider, api):
    """L56: an assistant target keeps its own leaf and adds no editor text."""
    run = nav_rpc(root, binary, provider, api, "a1", {"summarize": False})
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(run["leafId"] == "a1", f"leaf: {run['leafId']!r}")
    check(len(run["entries"]) == len(run["before"]), "navigation appended entries")
    check([message["role"] for message in run["messages"]] == ["user", "assistant"],
          f"messages: {run['messages']}")
    check(message_text(run["messages"][1]) == "first reply", str(run["messages"][1]))
    editor = editor_probe(root, binary, provider, api, "first reply", False,
                          "PROBE-empty", branch=False)
    check(editor == "PROBE-empty", f"editor text: {editor!r}")
    return {"leaf": "a1", "editor": ""}


def nav_summary_root(root, binary, provider, api):
    """L78: summarizing to the root user attaches the summary at the root."""
    run = nav_rpc(root, binary, provider, api, "u1", {"summarize": True})
    summary = saved_summary(run["box"])
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(summary["type"] == "branch_summary", str(summary))
    check(summary["parentId"] is None, f"summary parent: {summary['parentId']!r}")
    check(summary["summary"] and len(summary["summary"]) > 0, str(summary))
    check(run["leafId"] == summary["id"], f"leaf {run['leafId']!r} is not {summary['id']}")
    prompt = summary_prompt(provider)
    check("abandoned branch work" in prompt and "abandoned reply" in prompt, "abandoned text missing")
    check("first branch" not in prompt, "the prompt included the target branch")
    observed = {"parentId": None, "leaf": "summary", "summary": "non-empty"}
    if api == "openai-completions":
        editor = editor_probe(root, binary, provider, api, "first branch", True,
                              " CONTINUED", branch=False)
        check(editor == "first branch CONTINUED", f"editor text: {editor!r}")
        observed["editor"] = editor
    return observed


def nav_summary_nested_user(root, binary, provider, api):
    """L108: a nested user target hangs the summary from that user's parent."""
    run = nav_rpc(root, binary, provider, api, "u2", {"summarize": True})
    summary = saved_summary(run["box"])
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(summary["parentId"] == "a1", f"summary parent: {summary['parentId']!r}")
    check(run["leafId"] == summary["id"], f"leaf {run['leafId']!r} is not {summary['id']}")
    node = find_node(run["tree"], "a1")
    check(node is not None, "a1 is missing from the tree")
    children = {child["entry"]["id"]: child["entry"]["type"] for child in node["children"]}
    check(children == {"u2": "message", summary["id"]: "branch_summary"},
          f"a1 children: {children}")
    prompt = summary_prompt(provider)
    check("abandoned reply" in prompt, "abandoned text missing")
    check("abandoned branch work" not in prompt, "the prompt included the target user message")
    observed = {"parentId": "a1", "children": sorted(children.values()), "leaf": "summary"}
    if api == "openai-completions":
        editor = editor_probe(root, binary, provider, api, "abandoned branch work", True,
                              " CONTINUED", branch=False)
        check(editor == "abandoned branch work CONTINUED", f"editor text: {editor!r}")
        observed["editor"] = editor
    return observed


def nav_summary_assistant(root, binary, provider, api):
    """L147: an assistant target hangs the summary from the selected node."""
    run = nav_rpc(root, binary, provider, api, "a1", {"summarize": True})
    summary = saved_summary(run["box"])
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(summary["parentId"] == "a1", f"summary parent: {summary['parentId']!r}")
    check(run["leafId"] == summary["id"], f"leaf {run['leafId']!r} is not {summary['id']}")
    prompt = summary_prompt(provider)
    check("abandoned branch work" in prompt, "abandoned text missing")
    check("first branch" not in prompt, "the prompt included the target branch")
    observed = {"parentId": "a1", "leaf": "summary", "editor": ""}
    if api == "openai-completions":
        editor = editor_probe(root, binary, provider, api, "first reply", True,
                              "PROBE-assistant", branch=False)
        check(editor == "PROBE-assistant", f"editor text: {editor!r}")
    return observed


def nav_abort(root, binary, provider, api):
    """L175: aborting the summary leaves the leaf, entries and session untouched."""
    return rpc_during_summary(root, binary, provider, api, True)


def nav_without_summary(root, binary, provider, api):
    """L214: declining the summary changes neither entries nor the stored branch."""
    run = nav_rpc(root, binary, provider, api, "u2", {"summarize": False})
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(len(run["entries"]) == len(run["before"]), "navigation appended entries")
    check(not run["box"].summaries(), "navigation saved a summary")
    check(run["leafId"] == "a1", f"leaf after navigating to u2: {run['leafId']!r}")
    check(not provider.requests, "navigation without summarize called the model")
    editor = editor_probe(root, binary, provider, api, "abandoned branch work", False,
                          " CONTINUED", branch=False)
    check(editor == "abandoned branch work CONTINUED", f"editor text: {editor!r}")
    return {"leaf": "a1", "summaries": 0, "editor": editor}


def nav_noop(root, binary, provider, api):
    """L238: navigating to the current leaf is a successful no-op."""
    run = nav_rpc(root, binary, provider, api, None, {"summarize": False})
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(run["leafId"] == run["leaf"], f"leaf moved {run['leaf']!r}->{run['leafId']!r}")
    check(len(run["entries"]) == len(run["before"]), "no-op appended entries")
    check(not run["box"].summaries(), "no-op saved a summary")
    check(not provider.requests, "no-op called the model")
    return {"cancelled": False, "leaf": run["leafId"], "appended": 0}


def nav_custom_instructions(root, binary, provider, api):
    """L257: custom instructions are appended as the summary's additional focus."""
    run = nav_rpc(root, binary, provider, api, "u1",
                  {"summarize": True, "customInstructions": MONKEY}, reply="focus")
    summary = saved_summary(run["box"])
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    prompt = summary_prompt(provider)
    check("Additional focus: " + MONKEY in prompt, "custom instructions missing from the request")
    check("MONKEY MONKEY MONKEY" in summary["summary"], f"summary: {summary['summary']!r}")
    return {"focus": "in request", "summary": "contains MONKEY", "parentId": summary["parentId"]}


def nav_between_branches(root, binary, provider, api):
    """L292: the summary captures the branch that navigation leaves."""
    run = nav_rpc(root, binary, provider, api, "u2", {"summarize": True}, branch=True)
    summary = saved_summary(run["box"])
    check(run["result"] == {"cancelled": False}, str(run["result"]))
    check(summary["parentId"] == "a1", f"summary parent: {summary['parentId']!r}")
    check(run["leafId"] == summary["id"], f"leaf {run['leafId']!r} is not {summary['id']}")
    check(summary["summary"] and len(summary["summary"]) > 0, str(summary))
    prompt = summary_prompt(provider)
    check("Branch path" in prompt and "branch reply" in prompt, "left branch text missing")
    check("abandoned branch work" not in prompt, "the prompt included the target branch")
    observed = {"parentId": "a1", "leaf": "summary", "summary": "non-empty"}
    if api == "openai-completions":
        editor = editor_probe(root, binary, provider, api, "abandoned branch work", True,
                              " CONTINUED", marker="branch reply", branch=True)
        check(editor == "abandoned branch work CONTINUED", f"editor text: {editor!r}")
        observed["editor"] = editor
    return observed


NAVIGATION = {
    29: ("should navigate to user message and put text in editor", nav_to_user),
    56: ("should navigate to non-user message without editor text", nav_to_assistant),
    78: ("should create branch summary when navigating with summarize=true", nav_summary_root),
    108: ("should attach summary to correct parent when navigating to nested user message",
          nav_summary_nested_user),
    147: ("should attach summary to selected node when navigating to assistant message",
          nav_summary_assistant),
    175: ("should handle abort during summarization", nav_abort),
    214: ("should not create summary when navigating without summarize option", nav_without_summary),
    238: ("should handle navigation to same position (no-op)", nav_noop),
    257: ("should support custom summarization instructions", nav_custom_instructions),
    292: ("should navigate between branches correctly", nav_between_branches),
}
SUMMARY_CASES = {78, 108, 147, 257, 292}



def run_navigation_oracle(upstream, provider):
    package = upstream / "packages/coding-agent"
    suite = package / "test/agent-session-tree-navigation.test.ts"
    with tempfile.TemporaryDirectory(prefix="pi-nav-oracle-") as directory:
        root = Path(directory).resolve()
        preload = root / "loopback.mjs"
        preload.write_text("""
const send = globalThis.fetch;
globalThis.fetch = async (input, init) => {
    const req = new Request(input, init);
    const url = new URL(req.url);
    if (url.hostname !== "api.anthropic.com" || url.pathname !== "/v1/messages") {
        throw new Error("Unexpected request in navigation fixture: " + url.origin + url.pathname);
    }
    return send(new URL(url.pathname + url.search, process.env.PI_FIXTURE_URL), {
        method: req.method, headers: req.headers, body: await req.arrayBuffer(), signal: req.signal,
    });
};
""")
        report = root / "verdicts.json"
        env = {"HOME": str(root), "PATH": os.environ["PATH"], "PI_CODING_AGENT_DIR": str(root / "agent"),
               "ANTHROPIC_API_KEY": "fixture", "PI_FIXTURE_URL": provider.url,
               "PI_OFFLINE": "1", "NODE_OPTIONS": "--import=" + preload.as_uri()}
        provider.reply = "navigation-oracle"
        process = subprocess.run(
            ["node", str(upstream / "node_modules/vitest/vitest.mjs"), "run", str(suite.relative_to(package)),
             "--reporter=json", "--outputFile=" + str(report)], cwd=package, env=env,
            capture_output=True, text=True, timeout=180)
        if not report.is_file():
            raise RuntimeError(process.stdout + process.stderr)
        verdict = json.loads(report.read_text())
        rows = [row for group in verdict["testResults"] for row in group["assertionResults"]]
        check([row["title"] for row in rows] == [title for title, _ in NAVIGATION.values()],
              f"Unexpected pinned registrations: {process.stdout} {process.stderr}")
        # Both original tests select tree[0], a system message in a fresh
        # Pi 1.0.0 session. It has no editorText. Keep these two cases open.
        expected = {NAVIGATION[29][0]: "First message", NAVIGATION[78][0]: "What is 2+2?"}
        for row in rows:
            if row["title"] in expected:
                message = f"expected undefined to be '{expected[row['title']]}'"
                errors = row["failureMessages"]
                check(row["status"] == "failed" and len(errors) == 1 and message in errors[0],
                      f"Unexpected original assertion result: {row}")
            else:
                check(row["status"] == "passed", str(row))
        check(process.returncode == 1 and verdict["numFailedTests"] == len(expected)
              and len(verdict["testResults"]) == 1 and not verdict["testResults"][0].get("message"),
              f"Unexpected Vitest run failure: {process.stderr} {verdict}")
        check(provider.requests, "original suite made no provider requests")
        print(f"Original Vitest navigation suite: {len(rows) - len(expected)} passed, "
              f"{len(expected)} known root-selection failures, {len(provider.requests)} loopback requests",
              flush=True)
        provider.requests.clear()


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
    parser.add_argument("group", choices=["summarization", "extensions", "related", "compaction", "rpc", "navigation"])
    parser.add_argument("--json", type=Path, help="write observations here")
    parser.add_argument("--upstream", type=Path, help="also run the pinned navigation Vitest suite")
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
    elif args.group == "navigation":
        if args.upstream:
            run_navigation_oracle(args.upstream.resolve(strict=True), provider)
        for line, (title, run) in NAVIGATION.items():
            for api in (("openai-completions", "anthropic-messages") if line in SUMMARY_CASES
                        else ("openai-completions",)):
                plan.append((line, title, api, run))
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

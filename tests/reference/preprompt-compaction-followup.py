#!/usr/bin/env python3
"""Verify the compaction follow-up race. Pass the Pi binary and optionally the Rust binary.

Delayed JSON cases release the held hook when the first ``agent_settled``
boundary appears on stdout, so request order is derived from observable
process state rather than sleeps.

The companion agent-loop-followups.py driver covers two competing
follow-ups and input interception. This driver also checks the persisted
session when a single-shot JSON prompt disposes its listeners.
"""

import http.server
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading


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


SEED = "seed fixture history"
ORIGINAL = "original RPC prompt"
FOLLOWUP = "hook queued followup"
SUMMARY = "fixture checkpoint summary"
BOUNDARIES = {"agent_start", "agent_end", "agent_settled"}
EXTENSION = '''
import { appendFileSync, existsSync } from "node:fs";

export default function(pi) {
    let sawOriginal = false;
    pi.on("session_compact", () => {
        pi.sendUserMessage("hook queued followup", { deliverAs: "followUp" });
    });
    if (CHECK_DISPOSAL) {
        let shutdownContext;
        function sessionId(ctx) {
            try { return ctx.sessionManager.getSessionId(); }
            catch (error) { return error.message; }
        }
        pi.registerTool({
            name: "observe", label: "Observe", description: "Record execution",
            parameters: { type: "object", properties: { value: { type: "string" } } },
            execute: async () => {
                appendFileSync("tool-executed", "yes");
                return {content: [{type: "text", text: "ok"}]};
            }
        });
        for (const name of ["session_shutdown", "agent_start", "before_provider_request", "tool_call", "tool_result", "agent_end", "agent_settled"]) {
            pi.on(name, (event, ctx) => {
                if (name === "session_shutdown") {
                    shutdownContext = ctx;
                    if (RELEASE_ON_SHUTDOWN && sawOriginal) appendFileSync("release-hook", "");
                }
                let tools;
                try { tools = pi.getActiveTools(); } catch (error) { tools = error.message; }
                appendFileSync("disposal.jsonl", JSON.stringify({
                    name, session:sessionId(ctx), captured:shutdownContext && sessionId(shutdownContext),
                    tool:event.toolName, input:event.input, tools,
                }) + "\\n");
            });
        }
    }
    if (DELAYED !== "none") {
        pi.on("before_agent_start", async event => {
            appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\\n");
            if (event.prompt === "original RPC prompt") sawOriginal = true;
            if (event.prompt === DELAYED) {
                while (!existsSync("release-hook")) {
                    await new Promise(resolve => setTimeout(resolve, 10));
                }
            }
        });
    }
}
'''


def run_json_delayed(command, env, root, requests, recorded_hooks, delayed):
    """Run one delayed JSON case.

    The barrier is observable process state: the delayed hook is released
    when the first ``agent_settled`` boundary appears on stdout. Providers
    see the winning prompt's turn before that boundary, so request order is
    deterministic without sleeps.
    """
    events = []
    with subprocess.Popen([*command, ORIGINAL], env=env, cwd=root, text=True,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as proc:
        released = False
        lines = queue.Queue()
        def read():
            for line in proc.stdout:
                lines.put(line)
            lines.put(None)
        reader = threading.Thread(target=read)
        reader.start()
        try:
            while (line := lines.get(timeout=15)) is not None:
                frame = json.loads(line)
                if frame["type"] in BOUNDARIES | {"compaction_start", "compaction_end", "extension_error"}:
                    events.append(frame["type"])
                if frame["type"] == "agent_settled" and not released:
                    (root / "release-hook").touch()
                    released = True
            returncode = proc.wait(timeout=10)
            stderr = proc.stderr.read()
        finally:
            (root / "release-hook").touch()
            if proc.poll() is None:
                proc.kill()
            reader.join(timeout=5)
    assert returncode == 0, (returncode, stderr, events)
    assert not stderr, stderr
    return requests, events, recorded_hooks()


def check_saved_turns(root, delayed):
    entries = [json.loads(line) for line in (root / "session.jsonl").read_text().splitlines()]
    transcript = [(msg["role"], [part["text"] for part in msg["content"]])
                  for entry in entries if (msg := entry.get("message", {})).get("role") in ("user", "assistant")]
    turns = [SEED, FOLLOWUP, ORIGINAL] if delayed == ORIGINAL else [SEED, ORIGINAL]
    expected_messages = []
    for turn in turns:
        expected_messages.extend([("user", [turn]), ("assistant", ["seed answer" if turn == SEED else "turn answer"])])
    assert transcript == expected_messages, (delayed, transcript, expected_messages)


def run(binary, delayed, mode="rpc", check_disposal=False):
    requests = []
    original_ack = threading.Event()

    class Provider(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            messages = json.dumps(data["messages"])
            prompts = []
            for message in data["messages"]:
                if message["role"] == "user":
                    content = message["content"]
                    texts = [content] if isinstance(content, str) else [part.get("text") for part in content]
                    prompts.extend(text for text in texts if text in (ORIGINAL, FOLLOWUP))
            prompts = tuple(prompts)
            if "context summarization assistant" in messages:
                requests.append(("summary", prompts, SUMMARY in messages))
                tokens, answer = 20, SUMMARY
            elif prompts:
                requests.append(("turn", prompts, SUMMARY in messages))
                tokens, answer = 20, "turn answer"
                if mode == "rpc" and delayed in ("", "none") and prompts == (FOLLOWUP,):
                    assert original_ack.wait(timeout=10), "Original prompt did not acknowledge during follow-up"
            else:
                assert SEED in messages
                requests.append(("seed", (), False))
                tokens, answer = 19995, "seed answer"
            if check_disposal and len(requests) > 4:
                answer = "detached answer"
            chunk = {
                "id": "fixture",
                "choices": [{"index": 0, "delta": {"content": answer}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": tokens - 1, "completion_tokens": 1, "total_tokens": tokens},
            }
            if check_disposal and len(requests) == 4:
                call = {"index":0, "id":"probe", "type":"function", "function":{"name":"observe","arguments":'{"value":"probe"}'}}
                chunk["choices"][0].update(delta={"tool_calls":[call]}, finish_reason="tool_calls")
            body = f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_args):
            pass

    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        agent = root / "agent"
        agent.mkdir()
        extension = root / "followup.mjs"
        extension.write_text(EXTENSION.replace("DELAYED", json.dumps(delayed))
                             .replace("CHECK_DISPOSAL", json.dumps(check_disposal))
                             .replace("RELEASE_ON_SHUTDOWN", json.dumps(mode == "print")))
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                (agent / "models.json").write_text(json.dumps({"providers": {"local": {
                    "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                    "apiKey": "fixture", "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}],
                }}}))
                settings = {
                    "compaction": {"enabled": False, "keepRecentTokens": 3, "reserveTokens": 10},
                    "retry": {"enabled": False},
                }
                settings_path = agent / "settings.json"
                settings_path.write_text(json.dumps(settings))
                env = dict(_inherited(), HOME=directory, PI_CODING_AGENT_DIR=str(agent),
                           PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
                flags = ["--print"] if mode == "print" else ["--mode", mode]
                command = [str(Path(binary).resolve()), *flags, "--provider", "local",
                           "--model", "small", "--session", str(root / "session.jsonl"),
                           "--extension", str(extension)]

                def recorded_hooks():
                    hooks = root / "hook-prompts.jsonl"
                    return [json.loads(line) for line in hooks.read_text().splitlines()] if hooks.exists() else []

                if mode in ("json", "print"):
                    seed = subprocess.run([*command, SEED], env=env, cwd=root, stdin=subprocess.DEVNULL,
                                          capture_output=True, text=True, timeout=20)
                    assert seed.returncode == 0, seed.stderr
                    settings["compaction"]["enabled"] = True
                    settings_path.write_text(json.dumps(settings))
                    if delayed in (ORIGINAL, FOLLOWUP):
                        if mode == "print":
                            proc = subprocess.run([*command, ORIGINAL], env=env, cwd=root, stdin=subprocess.DEVNULL,
                                                  capture_output=True, text=True, timeout=20)
                            assert proc.returncode == 0 and not proc.stderr, (proc.returncode, proc.stderr)
                            assert proc.stdout.strip() == "turn answer", proc.stdout
                            result = requests, [], recorded_hooks()
                        else:
                            result = run_json_delayed(command, env, root, requests, recorded_hooks, delayed)
                        check_saved_turns(root, delayed)
                        if check_disposal:
                            log = [json.loads(line) for line in (root / "disposal.jsonl").read_text().splitlines()]
                            shutdown = max(i for i, event in enumerate(log) if event["name"] == "session_shutdown")
                            late = log[shutdown + 1:]
                            assert [e["name"] for e in late] == [
                                "before_provider_request", "tool_call", "before_provider_request", "agent_settled",
                            ], late
                            assert late[1]["tool"] == "observe" and late[1]["input"] == {"value":"probe"}, late
                            assert all(e["session"].startswith("This extension ctx is stale")
                                       and e["captured"] == e["session"] == e["tools"] for e in late), late
                            assert not (root / "tool-executed").exists()
                        return result
                    result = subprocess.run([*command, ORIGINAL], env=env, cwd=root, stdin=subprocess.DEVNULL,
                                            capture_output=True, text=True, timeout=20)
                    assert result.returncode == 1, result
                    error = "Agent is already processing a prompt. Use steer() or followUp() to queue messages, or wait for completion."
                    assert error in result.stderr, result.stderr
                    frames = [json.loads(line) for line in result.stdout.splitlines()]
                    events = [frame["type"] for frame in frames if frame["type"] in
                              BOUNDARIES | {"compaction_start", "compaction_end", "extension_error"}]
                    return requests, events, recorded_hooks()

                with subprocess.Popen(command, env=env, cwd=root, text=True, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, stderr=subprocess.PIPE) as rpc:
                    frames = queue.Queue()

                    def read_frames():
                        try:
                            for line in rpc.stdout:
                                frames.put(json.loads(line))
                        finally:
                            frames.put(None)

                    reader = threading.Thread(target=read_frames)
                    reader.start()

                    def send(kind, request_id, **fields):
                        rpc.stdin.write(json.dumps({"type": kind, "id": request_id, **fields}) + "\n")
                        rpc.stdin.flush()

                    def receive():
                        frame = frames.get(timeout=10)
                        assert frame is not None, "RPC exited before the expected event"
                        return frame

                    def wait_for(predicate):
                        while not predicate(receive()):
                            pass

                    try:
                        send("prompt", "seed", message=SEED)
                        wait_for(lambda f: f["type"] == "agent_settled")
                        send("set_auto_compaction", "enable", enabled=True)
                        wait_for(lambda f: f.get("id") == "enable" and f["success"])
                        send("prompt", "original", message=ORIGINAL)
                        events = []
                        expected_events = expected(delayed)[1]
                        while len(events) < len(expected_events):
                            frame = receive()
                            kind = frame["type"]
                            if kind == "response" and frame.get("id") == "original":
                                assert frame["success"] and frame["data"]["disposition"] == "started", frame
                                events.append("ack")
                                original_ack.set()
                            elif kind in BOUNDARIES or kind in ("compaction_start", "compaction_end"):
                                events.append(kind)
                                if kind == "agent_settled":
                                    (root / "release-hook").touch()
                            elif kind == "extension_error":
                                raise AssertionError(frame)
                            assert events == expected_events[:len(events)], (binary, delayed, events)
                        rpc.stdin.close()
                        assert rpc.wait(timeout=10) == 0
                        assert not rpc.stderr.read()
                        return requests, events, recorded_hooks()
                    finally:
                        (root / "release-hook").touch()
                        if rpc.poll() is None:
                            rpc.kill()
                        reader.join(timeout=5)
            finally:
                original_ack.set()
                server.shutdown()
                thread.join()


def expected(delayed):
    requests = [("seed", (), False), ("summary", (), False)]
    events = ["compaction_start", "compaction_end"]
    full_turn = ["agent_start", "agent_end", "agent_settled"]
    hooks = [] if delayed == "none" else [SEED, FOLLOWUP, ORIGINAL]
    if delayed == ORIGINAL:
        requests.extend([("turn", (FOLLOWUP,), True), ("turn", (FOLLOWUP, ORIGINAL), True)])
        events.extend([*full_turn, "ack", *full_turn])
    elif delayed == FOLLOWUP:
        requests.extend([("turn", (ORIGINAL,), True), ("turn", (ORIGINAL, FOLLOWUP), True)])
        events.extend(["ack", *full_turn, *full_turn])
    else:
        requests.append(("turn", (FOLLOWUP,), True))
        events.extend(["agent_start", "ack", "agent_settled", "agent_end", "agent_settled"])
    return requests, events, hooks


def expected_json(delayed):
    requests, _, hooks = expected(delayed)
    if delayed == ORIGINAL:
        # The follow-up hook completes first, so its turn runs and settles
        # before the released original runs a second turn.
        boundaries = ["compaction_start", "compaction_end",
                      "agent_start", "agent_end", "agent_settled",
                      "agent_start", "agent_end", "agent_settled"]
        return requests, boundaries, hooks
    if delayed == FOLLOWUP:
        # The original turn settles first and releases the follow-up hook.
        # Single-shot disposal has already unsubscribed from the session,
        # so the transport uses the last persisted history on its next request.
        requests[-1] = ("turn", (ORIGINAL,), True)
        boundaries = ["compaction_start", "compaction_end",
                      "agent_start", "agent_end", "agent_settled"]
        return requests, boundaries, hooks
    boundaries = ["compaction_start", "compaction_end", "agent_start", "agent_settled"]
    return requests[:2], boundaries, hooks


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    for delayed in ("", ORIGINAL, FOLLOWUP, "none"):
        for binary in sys.argv[1:]:
            result = run(binary, delayed)
            assert result == expected(delayed), (binary, delayed, result)
            print(f"{binary}: passed with delayed hook {delayed or '(neither)'}", flush=True)
    for delayed in ("", ORIGINAL, FOLLOWUP, "none"):
        for binary in sys.argv[1:]:
            result = run(binary, delayed, mode="json")
            assert result == expected_json(delayed), (binary, delayed, result)
            print(f"{binary}: passed JSON compaction follow-up with delayed hook "
                  f"{delayed or '(synchronous)'}", flush=True)

    for binary in sys.argv[1:]:
        requests, events, hooks = expected_json(FOLLOWUP)
        requests.append(requests[-1])
        result = run(binary, FOLLOWUP, mode="json", check_disposal=True)
        assert result == (requests, events, hooks), (binary, result)
        print(f"{binary}: passed tool call after JSON session disposal", flush=True)
        result = run(binary, FOLLOWUP, mode="print", check_disposal=True)
        assert result == (requests, [], hooks), (binary, result)
        print(f"{binary}: passed tool call after print session disposal", flush=True)

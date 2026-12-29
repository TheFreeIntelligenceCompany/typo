#!/usr/bin/env python3
"""Agent-loop parity probes: multiple compaction follow-ups, input
interception, hook errors (including original-prompt failures before, during
and after the winning turn), and cancellation before/during inference.

Usage: python3 tests/reference/agent-loop-followups.py /path/to/pi target/debug/pi-port

Each scenario runs against every binary and asserts identical observable
results: provider request contents, hook invocation order, RPC IDs and
acknowledgments, JSON boundaries, terminal errors, exit codes, and
settlement. Barriers are files released on observable process state
including the winning turn's end and settlement. Delayed-hook cases cover
both possible winners (original-first and follow-up-first).
"""
import argparse, http.server, json, os, queue, subprocess, tempfile, threading, time
from pathlib import Path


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

SEED, ORIGINAL = "seed fixture history", "original RPC prompt"
F1, F2, SUMMARY = "followup one", "followup two", "fixture checkpoint summary"
ERR = "Agent is already processing a prompt. Use steer() or followUp() to queue messages, or wait for completion."
BOUND = {"agent_start", "agent_end", "agent_settled", "compaction_start", "compaction_end", "extension_error"}

EXT = r'''
import { appendFileSync, existsSync } from "node:fs";
export default function(pi) {
    pi.on("session_compact", () => {
        pi.sendUserMessage("followup one", { deliverAs: "followUp" });
        if (MULTI) pi.sendUserMessage("followup two", { deliverAs: "followUp" });
    });
    if (INPUT_MODE === "transform") pi.on("input", e => ({ action: "transform", text: e.text + " [input]" }));
    if (INPUT_MODE === "pass") pi.on("input", () => ({ action: "continue" }));
    if (INPUT_MODE === "handled") pi.on("input", e => e.text.includes("followup") ? { action: "handled" } : undefined);
    pi.on("before_agent_start", async event => {
        appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
        const barrier = event.prompt === DELAYED ? "release-hook" :
            DELAYED === "both" && ["followup one", "followup two"].includes(event.prompt) ? "release-" + event.prompt : undefined;
        if (barrier) while (!existsSync(barrier)) await new Promise(r => setTimeout(r, 10));
        if (event.prompt === THROW_FOR) throw new Error("fixture hook failure");
        appendFileSync("hook-completions.jsonl", JSON.stringify(event.prompt) + "\n");
    });
    if (TOOL_GATE) pi.on("tool_result", async () => {
        appendFileSync("tool-result.jsonl", "result\n");
        if (TOOL_GATE === "tool-before-request") {
            appendFileSync("tool-held.jsonl", "held\n");
            while (!existsSync("release-tool")) await new Promise(r => setTimeout(r, 10));
        }
    });
    if (HOLD_REQUEST) pi.on("before_provider_request", async event => {
        const text = JSON.stringify(event.payload);
        const target = TOOL_GATE ? text.includes('"role":"tool"')
            : text.includes("followup one") || text.includes("followup two");
        if (target) {
            appendFileSync("request-held.jsonl", "held\n");
            while (!existsSync("release-request")) await new Promise(r => setTimeout(r, 10));
        }
    });
}
'''

def serve(requests, turn_received, release_turn, hold_for_abort,
          tool_gate=False, tool_called=None, tool_result_received=None):
    class P(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            m = json.dumps(data["messages"])
            roles = tuple(message["role"] for message in data["messages"])
            texts = []
            for message in data["messages"]:
                if message["role"] == "user":
                    content = message["content"]
                    texts.extend([content] if isinstance(content, str) else
                                 [block["text"] for block in content if block.get("type") == "text"])
            prompts = tuple(text for text in texts if text.removesuffix(" [input]") in (ORIGINAL, F1, F2))
            tool_output = "".join(
                message["content"] if isinstance(message["content"], str) else
                "".join(block.get("text", "") for block in message["content"] if isinstance(block, dict))
                for message in data["messages"] if message["role"] == "tool")
            tool = None
            # Only the plain assistant turn is gated by release_turn; seeds,
            # summaries and tool-call requests always answer immediately.
            hold = False
            if "context summarization assistant" in m:
                requests.append(("summary", prompts)); tok, ans = 20, SUMMARY
            elif texts and texts[-1].removesuffix(" [input]") == SEED:
                requests.append(("seed", ())); tok, ans = 19995, "seed answer"
            elif tool_gate and "tool" in roles:
                requests.append(("turn", prompts, roles, tool_output,
                                 tuple(sorted(t.get("function", {}).get("name") for t in data.get("tools", [])))))
                tok, ans = 20, "turn answer"
                tool_result_received.set()
            elif tool_gate and texts and texts[-1].removesuffix(" [input]") in (F1, F2):
                requests.append(("tool-call", prompts, roles,
                                 tuple(sorted(t.get("function", {}).get("name") for t in data.get("tools", [])))))
                tok, ans = 20, ""
                tool = ("write", {"path": "artifact.txt", "content": "tool artifact"})
                tool_called.set()
                hold = False
            else:
                requests.append(("turn", prompts, any(text.endswith(" [input]") for text in texts)))
                tok, ans = 20, "turn answer"
                turn_received.set()
                hold = True
            delta = {"content": ans} if tool is None else {
                "tool_calls": [{"index": 0, "id": "call_fixture", "type": "function",
                                "function": {"name": tool[0], "arguments": json.dumps(tool[1])}}]}
            if hold and not release_turn.wait(30):
                raise TimeoutError("Test did not release the provider request")
            chunk = {"id": "f",
                     "choices": [{"index": 0, "delta": delta,
                                  "finish_reason": "stop" if tool is None else "tool_calls"}],
                     "usage": {"prompt_tokens": tok - 1, "completion_tokens": 1, "total_tokens": tok}}
            body = f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode()
            self.send_response(200); self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(body)))
            try:
                self.end_headers(); self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                if not turn_received.is_set() or not (hold_for_abort or tool_gate):
                    raise
        def log_message(self, *_a): pass
    return P

def setup(root, server, multi, delayed, input_mode, throw_for, hold_request=False, tool_gate=""):
    agent = root / "agent"; agent.mkdir()
    ext = EXT.replace("MULTI", "true" if multi else "false").replace("DELAYED", json.dumps(delayed)) \
             .replace("INPUT_MODE", json.dumps(input_mode)).replace("THROW_FOR", json.dumps(throw_for)) \
             .replace("TOOL_GATE", json.dumps(tool_gate)) \
             .replace("HOLD_REQUEST", "true" if hold_request else "false")
    (root / "followup.mjs").write_text(ext)
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {
        "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
        "apiKey": "fixture", "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}]}}}))
    st = {"compaction": {"enabled": False, "keepRecentTokens": 3, "reserveTokens": 10}, "retry": {"enabled": False}}
    (agent / "settings.json").write_text(json.dumps(st))
    env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
    return env, st, agent / "settings.json"

def hooks(root):
    p = root / "hook-prompts.jsonl"
    return [json.loads(l) for l in p.read_text().splitlines()] if p.exists() else []

def transcript(root):
    path = root / "session.jsonl"
    if not path.exists():
        return []
    messages = []
    for line in path.read_text().splitlines():
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        message = entry.get("message") if entry.get("type") == "message" else None
        if not isinstance(message, dict):
            continue
        role = message.get("role")
        if role not in ("user", "assistant"):
            continue
        content = message.get("content")
        if isinstance(content, str):
            text = content
        else:
            text = "".join(block.get("text", "") for block in content or []
                           if isinstance(block, dict) and block.get("type") == "text")
        messages.append({"role": role, "text": text, "stopReason": message.get("stopReason")})
    return messages

def read_stderr(stream):
    lines, lock = [], threading.Lock()
    def read():
        try:
            for line in stream:
                with lock:
                    lines.append(line)
        except OSError:
            pass
    reader = threading.Thread(target=read)
    reader.start()
    return lines, lock, reader

def read_frames(stream):
    frames = queue.Queue()
    def read():
        try:
            for line in stream:
                frames.put(json.loads(line))
        except (ValueError, OSError) as error:
            frames.put(error)
        finally:
            frames.put(None)
    reader = threading.Thread(target=read)
    reader.start()
    def receive(timeout=15):
        frame = frames.get(timeout=timeout)
        if isinstance(frame, Exception):
            raise frame
        return frame
    return receive, reader

def wait_file(path, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if path.exists():
            return
        time.sleep(0.01)
    raise AssertionError(f"timed out waiting for {path}")

def run_gate(binary, mode, scenario):
    before_send = scenario == "gate-before-send"
    requests = []
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        turn_received, release_turn = threading.Event(), threading.Event()
        release_turn.set()
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), serve(requests, turn_received, release_turn, not before_send)) as server:
            t = threading.Thread(target=server.serve_forever); t.start()
            try:
                env, st, sp = setup(root, server, True, ORIGINAL, "none", "", hold_request=before_send)
                cmd = [str(Path(binary).resolve()), "--mode", mode, "--provider", "local", "--model", "small",
                       "--session", str(root / "session.jsonl"), "--extension", str(root / "followup.mjs")]
                custom = scenario == "gate-custom-after-receipt"
                if custom:
                    env["FOLLOWUP_PROVIDER_URL"] = f"http://127.0.0.1:{server.server_port}/v1/chat/completions"
                    cmd += ["-e", str(Path(__file__).resolve().parents[1] / "fixtures" / "followup-provider.mjs")]
                if mode == "json":
                    seed = subprocess.run([*cmd, SEED], env=env, cwd=root, stdin=subprocess.DEVNULL,
                                          capture_output=True, text=True, timeout=20)
                    assert seed.returncode == 0, seed.stderr
                    st["compaction"]["enabled"] = True; sp.write_text(json.dumps(st))
                    turn_received.clear()
                    if not before_send:
                        release_turn.clear()
                    proc = subprocess.Popen([*cmd, ORIGINAL], env=env, cwd=root, text=True, stdin=subprocess.DEVNULL,
                                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                    receive, reader = read_frames(proc.stdout)
                    errors, error_lock, error_reader = read_stderr(proc.stderr)
                    events = []
                    try:
                        if before_send:
                            wait_file(root / "request-held.jsonl")
                            assert not turn_received.is_set() and not any(r[0] == "turn" and r[1] == (F1,) for r in requests), requests
                        else:
                            assert turn_received.wait(15), (requests, hooks(root))
                            assert any(r[0] == "turn" and r[1] == (F1,) for r in requests), requests
                        with error_lock:
                            baseline = len(errors)
                        (root / "release-hook").touch()
                        end = time.monotonic() + 15
                        while time.monotonic() < end:
                            with error_lock:
                                if any(ERR in line for line in errors[baseline:]) or proc.poll() is not None:
                                    break
                            time.sleep(0.01)
                        else:
                            raise AssertionError(("no print-mode rejection", requests, events, hooks(root)))
                        if before_send:
                            assert not turn_received.is_set(), ("request reached provider before hook release", requests)
                            (root / "release-request").touch()
                        release_turn.set()
                        while (frame := receive()) is not None:
                            if frame["type"] in BOUND:
                                events.append(frame["type"])
                        rc = proc.wait(timeout=10)
                        with error_lock:
                            err = "".join(errors)
                    finally:
                        (root / "release-hook").touch(); (root / "release-request").touch(); release_turn.set()
                        if proc.poll() is None: proc.kill()
                        reader.join(timeout=5); error_reader.join(timeout=5)
                    turns = [r[1] for r in requests if r[0] == "turn"]
                    if before_send:
                        assert turns == [], (requests, events)
                    else:
                        assert turns == [(F1,)], (requests, events)
                    assert events == ["compaction_start", "compaction_end", "agent_start", "agent_settled", "agent_settled"], events
                    assert hooks(root) == [SEED, F1, F2, ORIGINAL], hooks(root)
                    assert rc == 1 and ERR in err, (rc, err)
                    if custom:
                        assert (root / "custom-stream-started").read_text().splitlines() == ["started"] * 3
                    return requests, events, hooks(root), rc, ERR in err, transcript(root)

                with subprocess.Popen(cmd, env=env, cwd=root, text=True, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, stderr=subprocess.PIPE) as rpc:
                    receive, th = read_frames(rpc.stdout)
                    errors, error_lock, error_reader = read_stderr(rpc.stderr)
                    def send(k, i, **f):
                        rpc.stdin.write(json.dumps({"type": k, "id": i, **f}) + "\n"); rpc.stdin.flush()
                    def recv():
                        frame = receive(); assert frame is not None; return frame
                    def until(pred):
                        while True:
                            frame = recv()
                            if pred(frame): return frame
                    try:
                        send("prompt", "seed", message=SEED); until(lambda f: f["type"] == "agent_settled")
                        send("set_auto_compaction", "enable", enabled=True)
                        until(lambda f: f.get("id") == "enable" and f["success"])
                        turn_received.clear()
                        if not before_send:
                            release_turn.clear()
                        send("prompt", "original", message=ORIGINAL)
                        events, acked = [], False
                        end = time.monotonic() + 20
                        while time.monotonic() < end:
                            barrier = (root / "request-held.jsonl").exists() if before_send else turn_received.is_set()
                            if not acked and barrier:
                                if before_send:
                                    assert not turn_received.is_set(), ("request reached provider before hook release", requests)
                                else:
                                    assert any(r[0] == "turn" and r[1] == (F1,) for r in requests), requests
                                (root / "release-hook").touch()
                            try:
                                frame = receive(timeout=0.5)
                            except queue.Empty:
                                continue
                            if frame is None:
                                break
                            kind = frame["type"]
                            if kind == "response" and frame.get("id") == "original":
                                events.append(("ack", frame["success"], frame.get("data", {}).get("disposition")))
                                acked = True
                                (root / "release-request").touch(); release_turn.set()
                            elif kind in BOUND:
                                events.append(kind)
                            if acked and events.count("agent_settled") >= 3:
                                break
                        else:
                            raise AssertionError(("timed out in RPC gate", requests, events, hooks(root)))
                        assert any(r[0] == "turn" and r[1] == (F1,) for r in requests), requests
                        assert events == ["compaction_start", "compaction_end", "agent_start", "agent_settled",
                                          "extension_error", ("ack", True, "started"), "agent_settled",
                                          "agent_end", "agent_settled"], events
                        assert hooks(root) == [SEED, F1, F2, ORIGINAL], hooks(root)
                        assert len([r for r in requests if r[0] == "turn" and r[1] == (F1,)]) == 1, requests
                        rpc.stdin.close(); rc = rpc.wait(timeout=10)
                        with error_lock:
                            err = "".join(errors)
                    finally:
                        (root / "release-hook").touch(); (root / "release-request").touch(); release_turn.set()
                        if rpc.poll() is None: rpc.kill()
                        th.join(timeout=5); error_reader.join(timeout=5)
                    return requests, events, hooks(root), rc, err, transcript(root)
            finally:
                release_turn.set()
                server.shutdown(); t.join()

def run_tool_gate(binary, mode, scenario):
    """A losing hook decides during a winning tool-call turn that spans two
    provider requests. `tool-before-request` releases the loser while the tool
    result hook holds the turn between requests; `tool-held` releases it while
    the second request waits in `before_provider_request`; `tool-after-receipt`
    while the provider holds the second response; `tool-after-settlement` after
    the whole turn finished. Every wait is bounded by one absolute deadline."""
    deadline = time.monotonic() + 90
    def left():
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise AssertionError(f"{binary}: absolute deadline exceeded during {scenario}, requests={requests}, events={events}")
        return remaining
    requests, events = [], []
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        turn_received, release_turn = threading.Event(), threading.Event()
        tool_called, tool_result_received = threading.Event(), threading.Event()
        hold_response = scenario == "tool-after-receipt"
        # The seed prompt runs before any gated request; only clear the gate
        # once the seed completed and the tool turn is about to begin.
        release_turn.set()
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), serve(
                requests, turn_received, release_turn, hold_response,
                True, tool_called, tool_result_received)) as server:
            t = threading.Thread(target=server.serve_forever); t.start()
            try:
                env, st, sp = setup(root, server, True, ORIGINAL, "none", "",
                                    hold_request=scenario == "tool-held", tool_gate=scenario)
                cmd = [str(Path(binary).resolve()), "--mode", mode, "--provider", "local", "--model", "small",
                       "--session", str(root / "session.jsonl"), "--extension", str(root / "followup.mjs")]
                if mode == "json":
                    seed = subprocess.run([*cmd, SEED], env=env, cwd=root, stdin=subprocess.DEVNULL,
                                          capture_output=True, text=True, timeout=min(20, left()))
                    assert seed.returncode == 0, seed.stderr
                    st["compaction"]["enabled"] = True; sp.write_text(json.dumps(st))
                    if hold_response:
                        release_turn.clear()
                    proc = subprocess.Popen([*cmd, ORIGINAL], env=env, cwd=root, text=True, stdin=subprocess.DEVNULL,
                                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                    receive, reader = read_frames(proc.stdout)
                    errors, error_lock, error_reader = read_stderr(proc.stderr)
                    released = False
                    try:
                        with error_lock:
                            baseline = len(errors)
                        def rejected():
                            with error_lock:
                                return any(ERR in line for line in errors[baseline:])
                        while time.monotonic() < deadline:
                            if not released:
                                if scenario == "tool-before-request" and (root / "tool-held.jsonl").exists():
                                    assert [r[0] for r in requests].count("tool-call") == 1, requests
                                    assert not any(r[0] == "turn" for r in requests), requests
                                    (root / "release-hook").touch(); released = True
                                elif scenario == "tool-held" and (root / "request-held.jsonl").exists():
                                    assert not any(r[0] == "turn" for r in requests), requests
                                    (root / "release-hook").touch(); released = True
                                elif scenario == "tool-after-receipt" and tool_result_received.is_set():
                                    assert any(r[0] == "turn" for r in requests), requests
                                    (root / "release-hook").touch(); released = True
                                elif scenario == "tool-after-settlement" and "agent_end" in events:
                                    (root / "release-hook").touch(); released = True
                            if scenario == "tool-before-request" and released and rejected() \
                                    and not (root / "release-tool").exists():
                                # The loser already failed; give print mode time
                                # to dispose the runtime before the winner can
                                # assemble its next provider request.
                                time.sleep(0.3)
                                assert not any(r[0] == "turn" for r in requests), requests
                                (root / "release-tool").touch()
                            if released and rejected():
                                # Let the aborting request and any held
                                # extension hook finish so the process can exit.
                                if scenario == "tool-held":
                                    time.sleep(0.3)
                                release_turn.set()
                                (root / "release-request").touch()
                            try:
                                frame = receive(timeout=0.2)
                            except queue.Empty:
                                continue
                            if frame is None:
                                break
                            if frame["type"] in BOUND:
                                events.append(frame["type"])
                        rc = proc.wait(timeout=max(1, left()))
                        with error_lock:
                            err = "".join(errors)
                    finally:
                        (root / "release-hook").touch(); (root / "release-tool").touch()
                        (root / "release-request").touch(); release_turn.set()
                        if proc.poll() is None: proc.kill()
                        reader.join(timeout=5); error_reader.join(timeout=5)
                else:
                    rpc = subprocess.Popen(cmd, env=env, cwd=root, text=True, stdin=subprocess.PIPE,
                                           stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                    receive, reader = read_frames(rpc.stdout)
                    errors, error_lock, error_reader = read_stderr(rpc.stderr)
                    def send(kind, i, **fields):
                        rpc.stdin.write(json.dumps({"type": kind, "id": i, **fields}) + "\n"); rpc.stdin.flush()
                    def until(pred):
                        while True:
                            frame = receive(timeout=min(15, left()))
                            assert frame is not None, (scenario, requests, events)
                            if pred(frame):
                                return frame
                    released = False
                    try:
                        with error_lock:
                            baseline = len(errors)
                        send("prompt", "seed", message=SEED); until(lambda f: f["type"] == "agent_settled")
                        send("set_auto_compaction", "enable", enabled=True)
                        until(lambda f: f.get("id") == "enable" and f["success"])
                        if hold_response:
                            release_turn.clear()
                        send("prompt", "original", message=ORIGINAL)
                        acked = ended = False
                        while time.monotonic() < deadline:
                            if not released:
                                if scenario == "tool-before-request" and (root / "tool-held.jsonl").exists():
                                    assert [r[0] for r in requests].count("tool-call") == 1, requests
                                    assert not any(r[0] == "turn" for r in requests), requests
                                    (root / "release-hook").touch(); released = True
                                elif scenario == "tool-held" and (root / "request-held.jsonl").exists():
                                    assert not any(r[0] == "turn" for r in requests), requests
                                    (root / "release-hook").touch(); released = True
                                elif scenario == "tool-after-receipt" and tool_result_received.is_set():
                                    assert any(r[0] == "turn" for r in requests), requests
                                    (root / "release-hook").touch(); released = True
                                elif scenario == "tool-after-settlement" and "agent_end" in events:
                                    (root / "release-hook").touch(); released = True
                            try:
                                frame = receive(timeout=0.2)
                            except queue.Empty:
                                continue
                            if frame is None:
                                break
                            kind = frame["type"]
                            if kind == "response" and frame.get("id") == "original":
                                events.append(("ack", frame["success"], frame.get("data", {}).get("disposition")))
                                acked = True
                                (root / "release-tool").touch(); (root / "release-request").touch()
                                release_turn.set()
                            elif kind in BOUND:
                                events.append(kind)
                                if kind == "agent_end" and acked:
                                    ended = True
                            if acked and ended:
                                break
                        rpc.stdin.close()
                        rc = rpc.wait(timeout=max(1, left()))
                        with error_lock:
                            err = "".join(errors)
                    finally:
                        (root / "release-hook").touch(); (root / "release-tool").touch()
                        (root / "release-request").touch(); release_turn.set()
                        if rpc.poll() is None: rpc.kill()
                        reader.join(timeout=5); error_reader.join(timeout=5)
                tool_calls = [r for r in requests if r[0] == "tool-call"]
                turns = [r for r in requests if r[0] == "turn"]
                if os.environ.get("FIXTURE_DEBUG"):
                    print(f"DEBUG {mode} {scenario}: requests={requests!r} events={events!r} "
                          f"hooks={hooks(root)!r} rc={rc} err={err!r} transcript={transcript(root)!r}", flush=True)
                assert len(tool_calls) == 1 and tool_calls[0][1] == (F1,), requests
                assert "write" in tool_calls[0][3], requests
                artifact = root / "artifact.txt"
                assert artifact.exists() and artifact.read_text() == "tool artifact", requests
                if mode == "rpc":
                    # A losing original prompt submitted while the winning run
                    # is active is acknowledged and dropped; the winner keeps
                    # the turn and its second provider request. Once the run
                    # settled, the original starts its own turn instead.
                    assert [e for e in events if isinstance(e, tuple)] == [("ack", True, "started")], events
                    assert "agent_end" in events, events
                    assert rc == 0 and ERR not in err, (rc, err)
                    assert "tool" in turns[0][2] and "Successfully wrote" in turns[0][3], requests
                    assert "write" in turns[0][4], requests
                    if scenario == "tool-after-settlement":
                        assert len(turns) == 2 and turns[0][1] == (F1,), requests
                        assert turns[1][1] == (F1, ORIGINAL), requests
                        assert len(transcript(root)) == 7, transcript(root)
                    else:
                        assert len(turns) == 1 and turns[0][1] == (F1,), requests
                        assert len(transcript(root)) == 5, transcript(root)
                elif scenario in ("tool-before-request", "tool-held"):
                    # The losing primary prompt tears down the print runtime
                    # before the winner can start its second provider turn.
                    assert turns == [], requests
                    assert (root / "request-held.jsonl").exists() == (scenario == "tool-held"), requests
                    assert rc == 1 and ERR in err, (rc, err)
                    assert len(transcript(root)) == 4, transcript(root)
                elif scenario == "tool-after-receipt":
                    # The second request was already dispatched. Both binaries
                    # can either dispose the run (the losing prompt throws) or
                    # enqueue the original behind the in-flight turn; which one
                    # wins is a scheduling race in both implementations, so
                    # accept only those two shapes.
                    assert len(turns) in (1, 2) and turns[0][1] == (F1,), requests
                    assert "tool" in turns[0][2] and "Successfully wrote" in turns[0][3], requests
                    assert "write" in turns[0][4], requests
                    if len(turns) == 1:
                        assert rc == 1 and ERR in err, (rc, err)
                        assert len(transcript(root)) == 4, transcript(root)
                    else:
                        assert turns[1][1] == (F1, ORIGINAL), requests
                        assert rc == 0, (rc, err)
                        assert len(transcript(root)) == 7, transcript(root)
                else:
                    assert len(turns) == 2 and turns[0][1] == (F1,), requests
                    assert "Successfully wrote" in turns[0][3], requests
                    assert turns[1][1] == (F1, ORIGINAL), requests
                    assert rc == 0, (rc, err)
                    assert len(transcript(root)) == 7, transcript(root)
                return (requests, events, hooks(root), rc, err, transcript(root))
            finally:
                (root / "release-hook").touch(); (root / "release-tool").touch()
                (root / "release-request").touch(); release_turn.set()
                server.shutdown(); t.join()

def run(binary, scenario, mode="rpc"):
    if scenario.startswith("gate-"):
        return run_gate(binary, mode, scenario)
    if scenario.startswith("tool-"):
        return run_tool_gate(binary, mode, scenario)
    multi = scenario.startswith("multi"); delayed = ORIGINAL if "delay-original" in scenario else F1 if "delay-followup" in scenario else "none"
    if scenario in ("multi-original-wins", "multi-original-held"):
        delayed = "both"
    input_mode = "transform" if scenario == "input-transform" else "handled" if scenario == "input-handled" else "pass" if scenario == "input-pass" else "none"
    throw_for = F1 if scenario == "hook-error" else ORIGINAL if "original-error" in scenario else ""
    requests = []
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        turn_received, release_turn = threading.Event(), threading.Event()
        release_after_winner = scenario.startswith("multi-settled-delay-")
        required_settlements = 3 if multi else 1 if input_mode == "handled" else 2
        hold_for_abort = scenario == "abort-inference"
        hold_for_multi = scenario in ("multi-held-delay-followup", "multi-original-held") and mode == "rpc"
        hold_json = mode == "json" and scenario in ("multi-held-delay-original", "multi-held-delay-original-error")
        release_turn.set()
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), serve(requests, turn_received, release_turn, hold_for_abort or hold_json)) as server:
            t = threading.Thread(target=server.serve_forever); t.start()
            try:
                env, st, sp = setup(root, server, multi, delayed, input_mode, throw_for)
                cmd = [str(Path(binary).resolve()), "--mode", mode, "--provider", "local", "--model", "small",
                       "--session", str(root / "session.jsonl"), "--extension", str(root / "followup.mjs")]
                if mode == "json":
                    seed = subprocess.run([*cmd, SEED], env=env, cwd=root, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=20)
                    assert seed.returncode == 0, seed.stderr
                    st["compaction"]["enabled"] = True; sp.write_text(json.dumps(st))
                    if hold_for_abort or hold_json:
                        release_turn.clear()
                    if delayed != "none":
                        events = []
                        with subprocess.Popen([*cmd, ORIGINAL], env=env, cwd=root, text=True, stdin=subprocess.DEVNULL,
                                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                            receive, reader = read_frames(proc.stdout)
                            try:
                                while (f := receive()) is not None:
                                    if f["type"] in BOUND: events.append(f["type"])
                                    if f["type"] == "agent_settled":
                                        if hold_json and events.count("agent_settled") == 1:
                                            assert turn_received.wait(10), (scenario, requests, events)
                                            (root / "release-hook").touch()
                                        elif hold_json:
                                            release_turn.set()
                                        elif not release_after_winner or "agent_end" in events:
                                            (root / "release-hook").touch()
                                rc = proc.wait(timeout=10); err = proc.stderr.read()
                            finally:
                                release_turn.set()
                                (root / "release-hook").touch()
                                if proc.poll() is None: proc.kill()
                                reader.join(timeout=5)
                        return requests, events, hooks(root), rc, ERR in err
                    r = subprocess.run([*cmd, ORIGINAL], env=env, cwd=root, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=20)
                    ev = [json.loads(l)["type"] for l in r.stdout.splitlines() if json.loads(l)["type"] in BOUND]
                    return requests, ev, hooks(root), r.returncode, ERR in r.stderr
                with subprocess.Popen(cmd, env=env, cwd=root, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as rpc:
                    receive, th = read_frames(rpc.stdout)
                    def send(k, i, **f): rpc.stdin.write(json.dumps({"type": k, "id": i, **f}) + "\n"); rpc.stdin.flush()
                    def recv():
                        f = receive(); assert f is not None; return f
                    def until(pred):
                        while True:
                            f = recv()
                            if pred(f): return f
                    try:
                        send("prompt", "seed", message=SEED); until(lambda f: f["type"] == "agent_settled")
                        send("set_auto_compaction", "enable", enabled=True); until(lambda f: f.get("id") == "enable" and f["success"])
                        if hold_for_abort or hold_for_multi:
                            release_turn.clear()
                        send("prompt", "original", message=ORIGINAL)
                        events, acked = [], False
                        abort_sent = abort_ack = ended = settled_after_end = False
                        for _ in range(60):
                            try:
                                f = recv()
                            except queue.Empty:
                                raise AssertionError(f"{binary}: timed out during {scenario}, events={events}, requests={requests}, hooks={hooks(root)}") from None
                            k = f["type"]
                            if k == "response" and f.get("id") == "original":
                                events.append(("ack", f["success"], f.get("data", {}).get("disposition"))); acked = True
                                if scenario == "abort-hook": send("abort", "ab1")
                            elif k in BOUND: events.append(k)
                            if hold_for_multi:
                                if delayed == "both":
                                    if k == "agent_start":
                                        assert turn_received.wait(15), (scenario, events)
                                        (root / ("release-" + F2)).touch()
                                    if k == "agent_settled":
                                        (root / ("release-" + F1)).touch()
                                elif k == "agent_settled":
                                    (root / "release-hook").touch()
                                if acked and events.count("agent_settled") >= 2 and not release_turn.is_set():
                                    assert turn_received.wait(15), (scenario, requests, events)
                                    completed = [json.loads(line) for line in (root / "hook-completions.jsonl").read_text().splitlines()]
                                    assert set(completed) == {SEED, ORIGINAL, F1, F2}, (scenario, completed)
                                    release_turn.set()
                                if release_turn.is_set() and k == "agent_end":
                                    ended = True
                                if ended and k == "agent_settled":
                                    settled_after_end = True
                                    break
                                continue
                            if hold_for_abort:
                                if k == "agent_start" and not abort_sent:
                                    assert turn_received.wait(15), "No provider turn to cancel"
                                    send("abort", "ab1")
                                    abort_sent = True
                                if k == "response" and f.get("id") == "ab1":
                                    assert f["success"], f
                                    abort_ack = True
                                if abort_sent and k == "agent_end":
                                    ended = True
                                if ended and k == "agent_settled":
                                    settled_after_end = True
                                if acked and abort_ack and settled_after_end:
                                    break
                                continue
                            if delayed == "both" and k == "agent_settled":
                                finished = events.count("agent_end")
                                if finished in (1, 2):
                                    (root / ("release-" + (F2 if finished == 1 else F1))).touch()
                            if k == "agent_end":
                                ended = True
                            if k == "agent_settled" and delayed != "none" and (ended or not release_after_winner):
                                (root / "release-hook").touch()
                            if scenario.startswith("abort") and k == "agent_settled": break
                            if acked and events.count("agent_settled") >= required_settlements and scenario not in ("abort-hook",): break
                        if hold_for_abort:
                            assert acked and abort_sent and abort_ack and settled_after_end, events
                        if hold_for_multi:
                            assert acked and ended and settled_after_end, events
                        if multi:
                            assert acked and events.count("agent_settled") == required_settlements, events
                        if scenario == "multi-original-held":
                            turns = [request[1] for request in requests if request[0] == "turn"]
                            assert turns == [(ORIGINAL,)], (events, requests)
                        if scenario == "multi-original-wins":
                            turns = [request[1] for request in requests if request[0] == "turn"]
                            assert turns == [(ORIGINAL,), (ORIGINAL, F2), (ORIGINAL, F2, F1)], (events, requests)
                        if release_after_winner:
                            first, second = (F1, ORIGINAL) if delayed == ORIGINAL else (F2, F1)
                            assert events.count("agent_end") == 2, (events, requests)
                            turns = [request[1] for request in requests if request[0] == "turn"]
                            assert turns == [(first,), (first, second)], (events, requests)
                        rpc.stdin.close(); rc = rpc.wait(timeout=10); err = rpc.stderr.read()
                        return requests, events, hooks(root), rc, err
                    finally:
                        for barrier in ("release-hook", "release-" + F1, "release-" + F2):
                            (root / barrier).touch()
                        release_turn.set()
                        if rpc.poll() is None: rpc.kill()
                        th.join(timeout=5)
            finally:
                release_turn.set()
                server.shutdown(); t.join()

# Uncontrolled delayed-hook scenarios release at a settlement event and race the
# winner's provider transport on both implementations. Keep them available through
# --scenario, but use the deterministic barrier scenarios in the default run.
RACY = {("multi-delay-original", "rpc"), ("multi-delay-original", "json"),
        ("multi-delay-followup", "rpc"), ("multi-delay-followup", "json"),
        ("abort-hook", "rpc"),
        # A losing original prompt released while the tool turn's second
        # request is in flight is either rejected (dispose, rc 1) or queued
        # behind the in-flight turn (rc 0) in both implementations.
        ("tool-after-receipt", "rpc"), ("tool-after-receipt", "json")}

SCENARIOS = [("single-sync", "rpc"), ("input-pass", "rpc"), ("multi-sync", "rpc"), ("multi-sync", "json"), ("multi-delay-original", "rpc"),
             ("multi-original-held", "rpc"), ("multi-original-wins", "rpc"), ("multi-settled-delay-original", "rpc"), ("multi-settled-delay-followup", "rpc"),
             ("multi-delay-followup", "rpc"), ("multi-held-delay-followup", "rpc"), ("multi-delay-original", "json"), ("multi-settled-delay-original", "json"), ("multi-held-delay-original", "json"), ("multi-delay-followup", "json"),
             ("input-transform", "rpc"), ("input-transform", "json"), ("input-handled", "rpc"),
             ("hook-error", "rpc"), ("hook-error", "json"), ("abort-hook", "rpc"), ("abort-inference", "rpc"),
             ("multi-original-error", "json"), ("multi-held-delay-original-error", "json"),
             ("multi-settled-delay-original-error", "json"),
             ("gate-before-send", "rpc"), ("gate-after-receipt", "rpc"),
             ("gate-before-send", "json"), ("gate-after-receipt", "json"), ("gate-custom-after-receipt", "json"),
             ("tool-before-request", "rpc"), ("tool-before-request", "json"),
             ("tool-held", "rpc"), ("tool-held", "json"),
             ("tool-after-receipt", "rpc"), ("tool-after-receipt", "json"),
             ("tool-after-settlement", "rpc"), ("tool-after-settlement", "json")]

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi")
    parser.add_argument("rust")
    parser.add_argument("--scenario", choices=sorted({s for s, _ in SCENARIOS}))
    parser.add_argument("--mode", choices=("rpc", "json"))
    args = parser.parse_args()
    selected = [(s, m) for s, m in SCENARIOS
                if args.scenario in (None, s) and args.mode in (None, m)
                and (args.scenario is not None or (s, m) not in RACY)]
    if not selected:
        parser.error("The selected scenario does not exercise this mode")
    failures = 0
    for scenario, mode in selected:
        try:
            results = [run(b, scenario, mode) for b in (args.pi, args.rust)]
            assert results[0] == results[1], results
        except Exception as error:
            failures += 1
            print(f"FAILED {scenario} ({mode}): {error!r}", flush=True)
        else:
            print(f"passed {scenario} ({mode}): {results[0]}", flush=True)
    print(f"{len(selected) - failures}/{len(selected)} scenarios matched.", flush=True)
    raise SystemExit(bool(failures))

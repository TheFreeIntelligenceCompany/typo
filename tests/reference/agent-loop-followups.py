#!/usr/bin/env python3
"""Agent-loop parity probes: multiple compaction follow-ups, input
interception, hook errors, and cancellation before/during inference.

Usage: python3 tests/reference/agent-loop-followups.py /path/to/pi target/debug/pi-port

Each scenario runs against every binary and asserts identical observable
results: provider request contents, hook invocation order, RPC IDs and
acknowledgments, JSON boundaries, terminal errors, exit codes, and
settlement. Barriers are files released on observable process state
(first ``agent_settled`` or an ack), never sleeps, and delayed-hook cases
cover both possible winners (original-first and follow-up-first).
"""
import argparse, http.server, json, os, queue, subprocess, tempfile, threading
from pathlib import Path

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
    if (INPUT_MODE === "handled") pi.on("input", e => e.text.includes("followup") ? { action: "handled" } : undefined);
    pi.on("before_agent_start", async event => {
        appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
        if (event.prompt === THROW_FOR) throw new Error("fixture hook failure");
        if (event.prompt === DELAYED) while (!existsSync("release-hook")) await new Promise(r => setTimeout(r, 10));
        appendFileSync("hook-completions.jsonl", JSON.stringify(event.prompt) + "\n");
    });
}
'''

def serve(requests, turn_received, release_turn, hold_for_abort):
    class P(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            m = json.dumps(data["messages"])
            prompts = tuple(p for p in (ORIGINAL, F1, F2) if p in m)
            if "context summarization assistant" in m:
                requests.append(("summary", prompts)); tok, ans = 20, SUMMARY
            elif prompts or "[input]" in m:
                requests.append(("turn", prompts, "[input]" in m))
                tok, ans = 20, "turn answer"
                turn_received.set()
                if not release_turn.wait(30):
                    raise TimeoutError("Test did not release the provider request")
            else:
                requests.append(("seed", ())); tok, ans = 19995, "seed answer"
            chunk = {"id": "f", "choices": [{"index": 0, "delta": {"content": ans}, "finish_reason": "stop"}],
                     "usage": {"prompt_tokens": tok - 1, "completion_tokens": 1, "total_tokens": tok}}
            body = f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode()
            self.send_response(200); self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(body)))
            try:
                self.end_headers(); self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                if not turn_received.is_set() or not hold_for_abort:
                    raise
        def log_message(self, *_a): pass
    return P

def setup(root, server, multi, delayed, input_mode, throw_for):
    agent = root / "agent"; agent.mkdir()
    ext = EXT.replace("MULTI", "true" if multi else "false").replace("DELAYED", json.dumps(delayed)) \
             .replace("INPUT_MODE", json.dumps(input_mode)).replace("THROW_FOR", json.dumps(throw_for))
    (root / "followup.mjs").write_text(ext)
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {
        "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
        "apiKey": "fixture", "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}]}}}))
    st = {"compaction": {"enabled": False, "keepRecentTokens": 3, "reserveTokens": 10}, "retry": {"enabled": False}}
    (agent / "settings.json").write_text(json.dumps(st))
    env = dict(os.environ, HOME=str(root), PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
    return env, st, agent / "settings.json"

def hooks(root):
    p = root / "hook-prompts.jsonl"
    return [json.loads(l) for l in p.read_text().splitlines()] if p.exists() else []

def run(binary, scenario, mode="rpc"):
    multi = scenario.startswith("multi"); delayed = ORIGINAL if scenario.endswith("delay-original") else F1 if scenario.endswith("delay-followup") else "none"
    input_mode = "transform" if scenario == "input-transform" else "handled" if scenario == "input-handled" else "none"
    throw_for = F1 if scenario == "hook-error" else ""
    requests = []
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        turn_received, release_turn = threading.Event(), threading.Event()
        hold_for_abort = scenario == "abort-inference"
        hold_for_multi = scenario == "multi-held-delay-followup" and mode == "rpc"
        if not (hold_for_abort or hold_for_multi):
            release_turn.set()
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), serve(requests, turn_received, release_turn, hold_for_abort)) as server:
            t = threading.Thread(target=server.serve_forever); t.start()
            try:
                env, st, sp = setup(root, server, multi, delayed, input_mode, throw_for)
                cmd = [str(Path(binary).resolve()), "--mode", mode, "--provider", "local", "--model", "small",
                       "--session", str(root / "session.jsonl"), "--extension", str(root / "followup.mjs")]
                if mode == "json":
                    seed = subprocess.run([*cmd, SEED], env=env, cwd=root, capture_output=True, text=True, timeout=20)
                    assert seed.returncode == 0, seed.stderr
                    st["compaction"]["enabled"] = True; sp.write_text(json.dumps(st))
                    if delayed != "none":
                        events = []
                        with subprocess.Popen([*cmd, ORIGINAL], env=env, cwd=root, text=True, stdin=subprocess.DEVNULL,
                                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                            try:
                                for line in proc.stdout:
                                    f = json.loads(line)
                                    if f["type"] in BOUND: events.append(f["type"])
                                    if f["type"] == "agent_settled" and not (root / "release-hook").exists():
                                        (root / "release-hook").touch()
                                rc = proc.wait(timeout=10); err = proc.stderr.read()
                            finally:
                                (root / "release-hook").touch()
                                if proc.poll() is None: proc.kill()
                        return requests, events, hooks(root), rc, bool(err)
                    r = subprocess.run([*cmd, ORIGINAL], env=env, cwd=root, capture_output=True, text=True, timeout=20)
                    ev = [json.loads(l)["type"] for l in r.stdout.splitlines() if json.loads(l)["type"] in BOUND]
                    return requests, ev, hooks(root), r.returncode, ERR in r.stderr
                with subprocess.Popen(cmd, env=env, cwd=root, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as rpc:
                    q = queue.Queue()
                    def rd():
                        for line in rpc.stdout: q.put(json.loads(line))
                        q.put(None)
                    th = threading.Thread(target=rd); th.start()
                    def send(k, i, **f): rpc.stdin.write(json.dumps({"type": k, "id": i, **f}) + "\n"); rpc.stdin.flush()
                    def recv():
                        f = q.get(timeout=15); assert f is not None; return f
                    def until(pred):
                        while True:
                            f = recv()
                            if pred(f): return f
                    try:
                        send("prompt", "seed", message=SEED); until(lambda f: f["type"] == "agent_settled")
                        send("set_auto_compaction", "enable", enabled=True); until(lambda f: f.get("id") == "enable" and f["success"])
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
                                if k == "agent_settled" and delayed != "none":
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
                            if k == "agent_settled" and delayed != "none" and not (root / "release-hook").exists():
                                (root / "release-hook").touch()
                            if scenario.startswith("abort") and k == "agent_settled": break
                            if acked and events.count("agent_settled") >= (2 if delayed != "none" or multi else 1) and scenario not in ("abort-hook",): break
                        if hold_for_abort:
                            assert acked and abort_sent and abort_ack and settled_after_end, events
                        if hold_for_multi:
                            assert acked and ended and settled_after_end, events
                        rpc.stdin.close(); rc = rpc.wait(timeout=10); err = rpc.stderr.read()
                        return requests, events, hooks(root), rc, err
                    finally:
                        (root / "release-hook").touch(); release_turn.set()
                        if rpc.poll() is None: rpc.kill()
                        th.join(timeout=5)
            finally:
                release_turn.set()
                server.shutdown(); t.join()

SCENARIOS = [("multi-sync", "rpc"), ("multi-sync", "json"), ("multi-delay-original", "rpc"),
             ("multi-delay-followup", "rpc"), ("multi-held-delay-followup", "rpc"), ("multi-delay-original", "json"), ("multi-delay-followup", "json"),
             ("input-transform", "rpc"), ("input-transform", "json"), ("input-handled", "rpc"),
             ("hook-error", "rpc"), ("hook-error", "json"), ("abort-hook", "rpc"), ("abort-inference", "rpc")]

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi")
    parser.add_argument("rust")
    parser.add_argument("--scenario", choices=sorted({s for s, _ in SCENARIOS}))
    parser.add_argument("--mode", choices=("rpc", "json"))
    args = parser.parse_args()
    selected = [(s, m) for s, m in SCENARIOS
                if args.scenario in (None, s) and args.mode in (None, m)]
    if not selected:
        parser.error("The selected scenario does not exercise this mode")
    for scenario, mode in selected:
        results = [run(b, scenario, mode) for b in (args.pi, args.rust)]
        assert results[0] == results[1], (scenario, mode, results)
        print(f"passed {scenario} ({mode}): {results[0]}", flush=True)

#!/usr/bin/env python3
"""Compare automatic compaction and cancellation. Pass the Pi and Rust binary paths."""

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


def run_rpc(command, root, env, action, tool_started, release_tool, summary_started, release_summary):
    abort = action in ("abort", "overflow-abort", "http-overflow-abort")
    frames = queue.Queue()
    with subprocess.Popen(
        command, cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True,
    ) as process:
        def read_frames():
            try:
                for line in process.stdout:
                    frames.put(json.loads(line))
            finally:
                frames.put(None)

        def send_and_ack(kind, command_id, **fields):
            process.stdin.write(json.dumps({"type": kind, "id": command_id, **fields}) + "\n")
            process.stdin.flush()
            await_frame(lambda frame: frame.get("id") == command_id and frame["type"] == "response")
            assert events[-1]["success"], events[-1]
            return events[-1]

        events = []

        def await_frame(matches):
            while True:
                frame = frames.get(timeout=15)
                if frame is None:
                    raise RuntimeError(f"RPC exited before expected frame: {events[-5:]}")
                events.append(frame)
                if matches(frame):
                    return

        reader = threading.Thread(target=read_frames)
        reader.start()
        try:
            send_and_ack("set_steering_mode", "mode", mode="one-at-a-time")
            send_and_ack("prompt", "prompt", message="read the sample file")
            if action == "before-and-during":
                assert tool_started.wait(timeout=15)
                send_and_ack("steer", "first", message="steer before summary")
                release_tool.set()
            await_frame(lambda frame: frame["type"] == "compaction_start")
            assert summary_started.wait(timeout=15)
            if abort:
                send_and_ack("abort", "abort-summary")
            else:
                send_and_ack("steer", "second", message="steer during summary")
            release_summary.set()
            if not any(frame["type"] == "agent_settled" for frame in events):
                await_frame(lambda frame: frame["type"] == "agent_settled")
            if abort:
                end = next(frame for frame in events if frame["type"] == "compaction_end")
                assert end["aborted"] and not end.get("result") and not end.get("errorMessage"), end
                entries = send_and_ack("get_entries", "entries")["data"]["entries"]
                assert all(entry["type"] != "compaction" for entry in entries)
            process.stdin.close()
            process.wait(timeout=10)
            stderr = process.stderr.read()
            assert process.returncode == 0 and not stderr, (process.returncode, stderr)
            return events
        finally:
            if process.poll() is None:
                process.kill()
            reader.join(timeout=5)


def run(binary, tool_response_tokens, action=None):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        agent = root / "agent"
        agent.mkdir()
        (root / "sample.txt").write_text("unique fixture read output\n")
        requests = []
        tool_started = threading.Event()
        release_tool = threading.Event()
        summary_started = threading.Event()
        release_summary = threading.Event()

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                messages = json.dumps(request["messages"])
                tokens = 20
                stop = "stop"
                if "context summarization assistant" in messages:
                    phase = "summary"
                    delta = {"content": "unique fixture summary"}
                elif not requests:
                    phase = "seed"
                    delta = {"content": "seed answer"}
                elif len(requests) == 1 and action in ("overflow-abort", "http-overflow-abort"):
                    requests.append(("overflow", messages))
                    frame = json.dumps({
                        "error": {"message": "Your input exceeds the context window of this model"},
                    })
                    if action == "http-overflow-abort":
                        body = frame.encode()
                        self.send_response(400)
                        self.send_header("Content-Type", "application/json")
                    else:
                        body = f"data: {frame}\n\ndata: [DONE]\n\n".encode()
                        self.send_response(200)
                        self.send_header("Content-Type", "text/event-stream")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                    return
                elif len(requests) == 1:
                    phase = "tool"
                    tokens = tool_response_tokens
                    stop = "tool_calls"
                    delta = {"tool_calls": [{
                        "index": 0,
                        "id": "call_read",
                        "type": "function",
                        "function": {"name": "read", "arguments": '{"path":"sample.txt"}'},
                    }]}
                    if action == "before-and-during":
                        tool_started.set()
                        assert release_tool.wait(timeout=15)
                else:
                    phase = "continue"
                    delta = {"content": "final answer"}
                requests.append((phase, messages))
                if phase == "summary" and action:
                    summary_started.set()
                    assert release_summary.wait(timeout=15)
                    if action in ("abort", "overflow-abort", "http-overflow-abort"):
                        return
                chunk = {
                    "choices": [{"index": 0, "delta": delta, "finish_reason": stop}],
                    "usage": {"prompt_tokens": tokens - 1, "completion_tokens": 1, "total_tokens": tokens},
                }
                body = (f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            (agent / "models.json").write_text(json.dumps({"providers": {"local": {
                "api": "openai-completions",
                "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture",
                "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}],
            }}}))
            (agent / "settings.json").write_text(json.dumps({
                "compaction": {"keepRecentTokens": 3, "reserveTokens": 10},
            }))
            env = dict(
                _inherited(), HOME=tmp, PI_CODING_AGENT_DIR=str(agent),
                PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1",
            )
            command = [
                str(Path(binary).resolve()), "--provider", "local", "--model", "small",
                "--tools", "read", "--session", str(root / "session.jsonl"),
            ]
            prompts = ["seed prompt with history"]
            if not action:
                prompts.append("read the sample file")
            for prompt in prompts:
                process = subprocess.run(
                    [*command, "--mode", "json", prompt], env=env, cwd=root,
                    capture_output=True, text=True, timeout=15,
                )
                if process.returncode:
                    raise RuntimeError((process.stdout[-1500:], process.stderr[-1500:]))

            if action:
                events = run_rpc(
                    [*command, "--mode", "rpc"], root, env, action,
                    tool_started, release_tool, summary_started, release_summary,
                )
            else:
                events = [json.loads(line) for line in process.stdout.splitlines()]
            boundary_types = {"turn_start", "turn_end", "compaction_start", "compaction_end"}
            continuations = [messages for phase, messages in requests if phase == "continue"]
            continuation = continuations[0] if continuations else ""
            return (
                [phase for phase, _ in requests],
                [(e["type"], e.get("reason"), e.get("aborted")) for e in events if e["type"] in boundary_types],
                "unique fixture summary" in continuation,
                "unique fixture read output" in continuation,
                ["steer before summary" in messages for messages in continuations],
                ["steer during summary" in messages for messages in continuations],
            )
        finally:
            release_tool.set()
            release_summary.set()
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    # With 19,990 reported tokens, the read result takes context over the threshold.
    cases = ((20, None), (19990, None), (19990, "during"), (19990, "before-and-during"),
             (19990, "abort"), (20, "overflow-abort"), (20, "http-overflow-abort"))
    for tokens, action in cases:
        reference, candidate = (run(binary, tokens, action) for binary in sys.argv[1:])
        print(tokens, action, "Pi:", reference)
        print(tokens, action, "Rust:", candidate)
        phases, events, summarized, retained_tool_result, before, during = reference
        overflow = action in ("overflow-abort", "http-overflow-abort")
        aborted = action == "abort" or overflow
        should_compact = tokens == 19990 or overflow
        reason = "overflow" if overflow else "threshold"
        summary_phases = ["summary", "summary"] if should_compact else []
        compaction_events = [
            ("compaction_start", reason, None), ("compaction_end", reason, aborted),
        ] if should_compact else []
        turn = [("turn_start", None, None), ("turn_end", None, None)]
        extra_turn = action == "before-and-during"
        continuation_phases = ["summary"] if aborted else [*summary_phases, *(["continue"] * (1 + extra_turn))]
        assert phases == ["seed", "overflow" if overflow else "tool", *continuation_phases]
        turns_after_summary = 0 if overflow else 1 + extra_turn
        assert events == [*turn, *compaction_events, *(turn * turns_after_summary)]
        if aborted:
            assert not summarized and not retained_tool_result and not before and not during
        else:
            assert summarized == should_compact and retained_tool_result
            assert before == ([True, True] if extra_turn else [False])
            assert during == ([False, True] if extra_turn else [bool(action)])
        if reference != candidate:
            sys.exit("Between-turn compaction behavior differs")

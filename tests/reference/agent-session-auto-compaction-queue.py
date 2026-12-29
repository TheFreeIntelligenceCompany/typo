#!/usr/bin/env python3
"""Compare the queued-message auto-compaction suite against Pi.

The six upstream literals in
packages/coding-agent/test/agent-session-auto-compaction-queue.test.ts split
into three public scenarios: a custom follow-up queued while a threshold
compaction settles, overflow recovery's one-retry guard, and threshold checks
driven by stale or failed assistant usage. This script drives the same JSON
mode session against Pi and the Rust port and requires identical observations.

Usage: agent-session-auto-compaction-queue.py <pi-binary> <rust-binary>
"""

from datetime import datetime, timezone
import http.server
import json
import os
from pathlib import Path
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

SUMMARY = "fixture checkpoint summary"
WINDOW = 20000
RESERVE = 10


def observe(events):
    boundaries = []
    for event in events:
        if event["type"] == "compaction_start":
            boundaries.append(("compaction_start", event.get("reason")))
        elif event["type"] == "compaction_end":
            boundaries.append((
                "compaction_end",
                event.get("reason"),
                event.get("aborted"),
                event.get("willRetry"),
                bool(event.get("errorMessage")),
                event.get("result", {}).get("summary"),
            ))
        elif event["type"] == "agent_end":
            boundaries.append(("agent_end", event.get("willRetry")))
    lifecycle = [
        event["type"] for event in events
        if event["type"] in {
            "agent_start", "agent_end", "agent_settled",
            "compaction_start", "compaction_end", "queue_update",
        }
    ]
    queues = [
        (event.get("steering"), event.get("followUp"))
        for event in events if event["type"] == "queue_update"
    ]
    return boundaries, lifecycle, queues


def append_checkpoint(session, seed_tokens):
    entries = [json.loads(line) for line in session.read_text().splitlines()]
    first_user = next(
        entry for entry in entries
        if entry.get("message", {}).get("role") == "user"
    )
    checkpoint = {
        "type": "compaction",
        "id": "c001cafe",
        "parentId": entries[-1]["id"],
        "firstKeptEntryId": first_user["id"],
        "summary": "prior fixture summary",
        "tokensBefore": seed_tokens,
        "timestamp": datetime.now(timezone.utc).isoformat(),
    }
    with session.open("a") as transcript:
        transcript.write(json.dumps(checkpoint) + "\n")


def run(binary, case):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        session = root / "session.jsonl"
        calls = []
        summary_requests = []

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                messages = json.dumps(request["messages"])
                oversized = "oversized new user input" in messages
                custom = "queued fixture custom" in messages
                if "context summarization assistant" in messages:
                    phase, text, tokens = "summary", SUMMARY, 20
                    summary_requests.append((
                        "seed fixture history" in messages,
                        oversized,
                        custom,
                        "Turn Context (split turn)" in messages,
                    ))
                elif custom:
                    phase, text, tokens = "custom", "custom answer", 20
                elif case == "overflow_guard":
                    calls.append("overflow")
                    body = json.dumps({
                        "error": {"message": "Your input exceeds the context window of this model"},
                    }).encode()
                    self.send_response(400)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                    return
                elif case == "threshold_resume" and "seed fixture history" in messages:
                    phase, text, tokens = "seed", "seed answer", 19991
                elif oversized:
                    calls.append("error")
                    body = json.dumps({
                        "error": {"message": "Synthetic failure without context overflow"},
                    }).encode()
                    self.send_response(500)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                    return
                elif "continue after checkpoint" in messages:
                    phase, text, tokens = "post", "continued answer", 20
                else:
                    phase, text, tokens = "seed", "seed answer", 19990
                calls.append(phase)
                chunk = {
                    "choices": [{"index": 0, "delta": {"content": text}, "finish_reason": "stop"}],
                    "usage": {
                        "prompt_tokens": tokens - 1,
                        "completion_tokens": 1,
                        "total_tokens": tokens,
                    },
                }
                body = f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode()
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
                "models": [{"id": "small", "contextWindow": WINDOW, "maxTokens": 1024}],
            }}}))
            (agent / "settings.json").write_text(json.dumps({
                "compaction": {"keepRecentTokens": 3, "reserveTokens": RESERVE},
                "retry": {"enabled": False},
            }))
            env = dict(
                _inherited(),
                HOME=temporary,
                PI_CODING_AGENT_DIR=str(agent),
                PI_OFFLINE="1",
                PI_SKIP_VERSION_CHECK="1",
            )
            command = [
                str(Path(binary).resolve()), "--mode", "json", "--provider", "local",
                "--model", "small", "--session", str(session),
            ]
            extension = None
            if case == "threshold_resume":
                extension = root / "queue.mjs"
                extension.write_text("""
export default function (pi) {
  pi.on("session_compact", event => {
    if (event.reason === "threshold" && !event.willRetry) {
      pi.sendMessage(
        {customType: "queue-resume", content: [{type: "text", text: "queued fixture custom"}], display: false},
        {deliverAs: "followUp"},
      );
    }
  });
}
""")
                command += ["--extension", str(extension)]

            def prompt(text):
                output = subprocess.run(
                    [*command, text], env=env, cwd=root,
                    capture_output=True, text=True, timeout=20,
                )
                if output.returncode:
                    raise RuntimeError((output.stdout[-2000:], output.stderr[-2000:]))
                return [json.loads(line) for line in output.stdout.splitlines()]

            first_events = []
            if case in {"stale_pre_prompt", "error_kept_stale"}:
                first_events = prompt("seed fixture history")
                assert calls == ["seed"], calls
                append_checkpoint(session, 19990)
            elif case in {"error_last_usage", "error_no_usage"}:
                if case == "error_last_usage":
                    first_events = prompt("seed fixture history")
                    assert calls == ["seed"], calls
            elif case == "threshold_resume":
                pass

            if case == "threshold_resume":
                second_prompt = "seed fixture history"
            elif case == "overflow_guard":
                second_prompt = "overflow twice"
            elif case == "stale_pre_prompt":
                second_prompt = "continue after checkpoint"
            else:
                second_prompt = "oversized new user input " + "z" * 400
            events = prompt(second_prompt)
            boundaries, lifecycle, queues = observe(first_events + events)
            return {
                "case": case,
                "calls": calls,
                "boundaries": boundaries,
                "lifecycle": lifecycle,
                "queues": queues,
                "summary_requests": summary_requests,
            }
        finally:
            server.shutdown()
            server.server_close()


def expected(case):
    if case == "threshold_resume":
        return {
            "case": case,
            "calls": ["seed", "summary", "custom"],
            "boundaries": [
                ("agent_end", False),
                ("compaction_start", "threshold"),
                ("compaction_end", "threshold", False, False, False,
                 "No prior history.\n\n---\n\n**Turn Context (split turn):**\n\n" + SUMMARY),
                ("agent_end", False),
            ],
            "lifecycle": [
                "agent_start", "agent_end", "compaction_start", "compaction_end",
                "agent_start", "agent_end", "agent_settled",
            ],
            "queues": [],
            "summary_requests": [(True, False, False, False)],
        }
    if case == "overflow_guard":
        return {
            "case": case,
            "calls": ["overflow", "summary", "overflow"],
            "boundaries": [
                ("agent_end", False),
                ("compaction_start", "overflow"),
                ("compaction_end", "overflow", False, True, False,
                 "No prior history.\n\n---\n\n**Turn Context (split turn):**\n\n" + SUMMARY),
                ("agent_end", False),
                ("compaction_end", "overflow", False, False, True, None),
            ],
            "lifecycle": [
                "agent_start", "agent_end", "compaction_start", "compaction_end",
                "agent_start", "agent_end", "compaction_end", "agent_settled",
            ],
            "queues": [],
            "summary_requests": [(False, False, False, False)],
        }
    if case == "stale_pre_prompt":
        return {
            "case": case,
            "calls": ["seed", "post"],
            "boundaries": [("agent_end", False), ("agent_end", False)],
            "lifecycle": [
                "agent_start", "agent_end", "agent_settled",
                "agent_start", "agent_end", "agent_settled",
            ],
            "queues": [],
            "summary_requests": [],
        }
    if case == "error_last_usage":
        return {
            "case": case,
            "calls": ["seed", "error", "summary"],
            "boundaries": [
                ("agent_end", False),
                ("agent_end", False),
                ("compaction_start", "threshold"),
                ("compaction_end", "threshold", False, False, False, SUMMARY),
            ],
            "lifecycle": [
                "agent_start", "agent_end", "agent_settled",
                "agent_start", "agent_end", "compaction_start",
                "compaction_end", "agent_settled",
            ],
            "queues": [],
            "summary_requests": [(True, False, False, False)],
        }
    if case == "error_no_usage":
        return {
            "case": case,
            "calls": ["error"],
            "boundaries": [("agent_end", False)],
            "lifecycle": ["agent_start", "agent_end", "agent_settled"],
            "queues": [],
            "summary_requests": [],
        }
    if case == "error_kept_stale":
        return {
            "case": case,
            "calls": ["seed", "error"],
            "boundaries": [("agent_end", False), ("agent_end", False)],
            "lifecycle": [
                "agent_start", "agent_end", "agent_settled",
                "agent_start", "agent_end", "agent_settled",
            ],
            "queues": [],
            "summary_requests": [],
        }
    raise ValueError(case)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    for name in (
        "threshold_resume", "overflow_guard", "stale_pre_prompt",
        "error_last_usage", "error_no_usage", "error_kept_stale",
    ):
        reference, candidate = (run(path, name) for path in sys.argv[1:])
        assert reference == expected(name), (name, reference)
        print(f"{name}: {reference}")
        if reference != candidate:
            print(f"{name} Rust: {candidate}")
            sys.exit(f"{name} differs")

#!/usr/bin/env python3
"""Compare compaction after provider errors. Pass the Pi and Rust binary paths."""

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


def run(binary, seed_tokens, stale_usage, queue_followup):
    recovery = queue_followup in ("overflow", "length")
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        session = root / "session.jsonl"
        requests = []
        followup_summaries = []
        summary_sources = []
        recovery_context = []

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                messages = json.dumps(request["messages"])
                if "context summarization assistant" in messages:
                    phase, text, tokens = "summary", "fixture checkpoint summary", 20
                    summary_sources.append(("seed fixture history" in messages, "z" * 400 in messages))
                elif "followup fixture text" in messages:
                    phase, text, tokens = "followup", "followup answer", 20
                    followup_summaries.append("fixture checkpoint summary" in messages)
                elif "seed fixture history" in messages and "z" * 400 not in messages:
                    phase, text, tokens = "seed", "seed answer", seed_tokens
                elif recovery and queue_followup in requests:
                    phase, text, tokens = "retry", "retry answer", 20
                    recovery_context.append((
                        "Turn Context (split turn)" in messages, "z" * 400 in messages,
                        "retry steering fixture text" in messages,
                    ))
                elif queue_followup == "length":
                    requests.append("length")
                    chunk = {
                        "choices": [{"index": 0, "delta": {"content": "partial reply"}, "finish_reason": "length"}],
                        "usage": {"prompt_tokens": 20, "completion_tokens": 1, "total_tokens": 21},
                    }
                    self.reply(200, "text/event-stream", f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n")
                    return
                else:
                    requests.append("overflow" if recovery else "error")
                    error = (
                        "Your input exceeds the context window of this model" if recovery
                        else "Synthetic failure without context overflow"
                    )
                    self.reply(400 if recovery else 500, "application/json", json.dumps({
                        "error": {"message": error},
                    }))
                    return
                requests.append(phase)
                chunk = {
                    "choices": [{"index": 0, "delta": {"content": text}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": tokens - 1, "completion_tokens": 1, "total_tokens": tokens},
                }
                self.reply(200, "text/event-stream", f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n")

            def reply(self, status, content_type, text):
                body = text.encode()
                self.send_response(status)
                self.send_header("Content-Type", content_type)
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
                "retry": {"enabled": False},
            }))
            env = dict(
                _inherited(), HOME=temporary, PI_CODING_AGENT_DIR=str(agent),
                PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1",
            )
            command = [
                str(Path(binary).resolve()), "--mode", "json", "--provider", "local",
                "--model", "small", "--session", str(session),
            ]
            if queue_followup:
                extension = root / "followup.mjs"
                if queue_followup == "session_compact" or recovery:
                    hook = """
  pi.on("session_compact", (event, ctx) => {
    if (!ctx.isIdle()) {
      if (event.willRetry) {
        pi.sendUserMessage("retry steering fixture text", {deliverAs: "steer"});
      }
      pi.sendUserMessage("followup fixture text", {deliverAs: "followUp"});
    }
  });"""
                else:
                    hook = """
  pi.on("agent_end", event => {
    if (event.messages.some(message => message.role === "assistant" && message.stopReason === "error")) {
      pi.sendUserMessage("followup fixture text", {deliverAs: "followUp"});
    }
  });"""
                extension.write_text("export default function (pi) {\n" + hook + "\n}\n")
                command += ["--extension", str(extension)]

            def prompt(text):
                output = subprocess.run(
                    [*command, text], env=env, cwd=root, capture_output=True, text=True, timeout=15,
                )
                if output.returncode:
                    raise RuntimeError((output.stdout[-1500:], output.stderr[-1500:]))
                return [json.loads(line) for line in output.stdout.splitlines()]

            if seed_tokens is not None:
                prompt("seed fixture history")
                assert requests == ["seed"], requests
            if stale_usage:
                entries = [json.loads(line) for line in session.read_text().splitlines()]
                first_user = next(entry for entry in entries if entry.get("message", {}).get("role") == "user")
                checkpoint = {
                    "type": "compaction", "id": "c001cafe", "parentId": entries[-1]["id"],
                    "firstKeptEntryId": first_user["id"], "summary": "prior fixture summary",
                    "tokensBefore": seed_tokens, "timestamp": datetime.now(timezone.utc).isoformat(),
                }
                with session.open("a") as transcript:
                    transcript.write(json.dumps(checkpoint) + "\n")

            events = prompt("oversized new user input " + "z" * 400)
            boundaries = [
                (event["type"], event.get("reason"), event.get("willRetry"))
                for event in events if event["type"] in {"agent_end", "compaction_start", "compaction_end"}
            ]
            summaries = [
                event.get("result", {}).get("summary")
                for event in events if event["type"] == "compaction_end"
            ]
            if recovery:
                lifecycle_types = {"agent_start", "turn_start", "turn_end", "agent_end",
                                   "compaction_start", "compaction_end"}
                lifecycle = [event["type"] for event in events if event["type"] in lifecycle_types]
                return requests, boundaries, summaries, followup_summaries, summary_sources, recovery_context, lifecycle
            return requests, boundaries, summaries, followup_summaries
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    cases = (
        (19990, False, None), (20, False, None), (None, False, None),
        (19990, True, None), (20, False, "agent_end"), (19990, False, "agent_end"),
        (19990, False, "session_compact"), (20, False, "overflow"), (20, False, "length"),
    )
    for seed_tokens, stale_usage, queue_followup in cases:
        reference, candidate = (run(path, seed_tokens, stale_usage, queue_followup) for path in sys.argv[1:])
        print(seed_tokens, stale_usage, queue_followup, "Pi:", reference)
        print(seed_tokens, stale_usage, queue_followup, "Rust:", candidate)
        if queue_followup in ("overflow", "length"):
            assert reference == (
                ["seed", queue_followup, "summary", "summary", "retry", "followup"],
                [("agent_end", None, False), ("compaction_start", "overflow", None),
                 ("compaction_end", "overflow", True), ("agent_end", None, False)],
                ["fixture checkpoint summary\n\n---\n\n**Turn Context (split turn):**\n\nfixture checkpoint summary"],
                [True], [(True, False), (False, True)], [(True, False, True)],
                ["agent_start", "turn_start", "turn_end", "agent_end", "compaction_start",
                 "compaction_end", "agent_start", "turn_start", "turn_end", "turn_start",
                 "turn_end", "agent_end"],
            ), reference
            if reference != candidate:
                sys.exit("Overflow recovery behavior differs")
            continue
        should_compact = seed_tokens == 19990 and not stale_usage
        requests = (["seed"] if seed_tokens is not None else []) + ["error"]
        boundaries = [("agent_end", None, False)]
        summaries = []
        if should_compact:
            requests.append("summary")
            boundaries += [("compaction_start", "threshold", None), ("compaction_end", "threshold", False)]
            summaries = ["fixture checkpoint summary"]
        if queue_followup:
            requests.append("followup")
            boundaries.append(("agent_end", None, False))
        followup_summaries = [should_compact] if queue_followup else []
        assert reference == (requests, boundaries, summaries, followup_summaries), reference
        if reference != candidate:
            sys.exit("Post-error compaction behavior differs")

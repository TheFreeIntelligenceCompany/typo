#!/usr/bin/env python3
"""Hold a branch summary and an ordinary prompt independently over RPC.

Usage: python3 tests/reference/rpc-summary-prompt-overlap.py PI RUST
"""
import argparse
import json
from pathlib import Path
import runpy
import tempfile
import threading
import time

support = runpy.run_path(str(Path(__file__).with_name("rpc-summary-commands.py")))
b = support["b"]
Client = support["Client"]
original = b.completions


def scenario(binary, root, first):
    provider = b.Provider()
    arrived = {key: threading.Event() for key in ("summary", "prompt")}
    release = {key: threading.Event() for key in arrived}

    def held(_, body):
        key = "summary" if "<conversation>" in json.dumps(body) else "prompt"
        arrived[key].set()
        if release[key].wait(25):
            yield from original("text", body)

    b.completions = held
    extension = b.extension_source().replace('pi.on("session_before_tree", () => (', 'void (() => (')
    box = b.Box(root, binary, provider, extension=extension)
    client = Client(box)

    def state():
        value = client.ask({"type": "get_state"})
        return {key: value.get(key) for key in ("isCompacting", "isStreaming", "messageCount")}

    def snapshot():
        return {"state": state(), "notifications": list(client.notes),
                "savedSummaries": len(box.summaries()),
                "roles": client.ask({"type": "get_messages"}).get("messages")}

    def wait_until(predicate):
        end = time.monotonic() + 4
        while time.monotonic() < end:
            if predicate(state()):
                return True
            time.sleep(0.04)
        return False

    try:
        client.send({"type": "prompt", "message": "/jump u1"})
        assert arrived["summary"].wait(12), "no summary request"
        ack = client.ask({"type": "prompt", "message": "during navigation"})
        result = {"accepted": ack.get("success"), "bothRequests": arrived["prompt"].wait(4)}
        if not result["bothRequests"]:
            return result
        result["bothHeld"] = snapshot()
        release[first].set()
        field = "isCompacting" if first == "summary" else "isStreaming"
        result["firstSettled"] = wait_until(lambda s: s[field] is False)
        result["oneHeld"] = snapshot()
        release["prompt" if first == "summary" else "summary"].set()
        assert wait_until(lambda s: s["isCompacting"] is False and s["isStreaming"] is False)
        client.pump(lambda: bool(client.notes), 2)
        result["final"] = snapshot()
        # IDs are generated independently by each executable. Preserve the
        # actual parent/child relationships and compare their record positions.
        entries = box.entries()
        indexes = {entry["id"]: index for index, entry in enumerate(entries)}
        result["transcript"] = [
            [entry["type"], entry.get("message", {}).get("role"), indexes.get(entry.get("parentId"))]
            for entry in entries]
        return result
    finally:
        for event in release.values():
            event.set()
        client.proc.kill()
        client.proc.wait()
        provider.server.shutdown()
        provider.server.server_close()
        b.completions = original


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    failed = 0
    with tempfile.TemporaryDirectory() as d:
        for first in ("prompt", "summary"):
            outcomes = {}
            for name in ("pi", "rust"):
                outcomes[name] = scenario(getattr(args, name).resolve(strict=True),
                                          Path(d) / (first + "-" + name), first)
            matches = outcomes["pi"] == outcomes["rust"] and outcomes["pi"]["bothRequests"]
            print(json.dumps({"first": first, "matched": matches, **outcomes}), flush=True)
            failed += not matches
    return int(bool(failed))


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""PTY differential for `/settings` cache-miss controls and notices.

Usage:
  python3 tests/reference/settings-notices-parity.py \
      --pi /tmp/pi-v100-darwin-reference/pi/pi \
      --port /tmp/df18-pi-port

The shared Cargo target directory can be overwritten by another worktree while
it is building, so copy the freshly linked DF18 binary before running this
script. Everything else is isolated under a temporary directory.

Cases compare Pi 1.0.0 and the Rust port through the same PTY driver:

* Cache-miss control: label, description, default, toggle, persistence.
* Project overrides: project values keep winning after a user toggle.
* Cache-miss notices: default-off, first-turn suppression, two-turn rendered
  notice in regular and fullscreen modes, and persistence across restart.
* Thinking-drop diagnostics from Anthropic responses.

Pi's Anthropic subscription warning and its `/settings` Warnings submenu are
not compared: Typo has no Claude subscription sign-in.

A deterministic local OpenAI-compatible mock supplies the cache-write then
cache-miss usage. No provider, network, credentials, or model text
controls the expected result.

Evidence class: TRUE-PTY.
"""
import argparse
import copy
import json
import os
import re
import runpy
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env, cell_signature  # noqa: E402

WIDTH = 120
HEIGHT = 40
SEED = {
    "quietStartup": True,
    "theme": "dark",
    "compaction": {"enabled": True},
    "cacheWarming": "off",
}
CACHE_LABEL = "Cache miss notices"
CACHE_DESCRIPTION = "Show transcript notices for cache costs and provider recovery diagnostics"
CACHE_TEXT = "Cache miss: 20k tokens re-billed (~$0.02)"


class Mock(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        body = json.loads(self.rfile.read(length) or b"{}")
        messages = body.get("messages") or []
        first_turn = not any(message.get("role") == "assistant" for message in messages)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()

        def send(payload):
            self.wfile.write(f"data: {json.dumps(payload)}\n\n".encode())
            self.wfile.flush()

        if self.path.partition("?")[0].rstrip("/").endswith("/messages"):
            turn = sum(message.get("role") == "assistant" for message in messages)
            count = [1, 1, 2, 0][min(turn, 3)]
            for event in [
                {"type":"message_start","message":{"type":"message","id":f"turn-{turn}","role":"assistant",
                    "model":body["model"],"content":[],"usage":{"input_tokens":10,"output_tokens":0}}},
                {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},
                {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":f"reply {turn}"}},
                {"type":"content_block_stop","index":0},
                {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":None},
                    "usage":{"output_tokens":1},
                    "input_transformations":[{"type":"thinking_dropped","path":"messages.0","reason":"fixture"}]*count},
                {"type":"message_stop"},
            ]:
                self.wfile.write(f"event: {event['type']}\n".encode())
                send(event)
            return
        send(
            {
                "id": "x",
                "object": "chat.completion.chunk",
                "model": body.get("model", ""),
                "choices": [
                    {"index": 0, "delta": {"content": "reply"}, "finish_reason": None}
                ],
            }
        )
        usage = {
            "prompt_tokens": 20000,
            "completion_tokens": 1,
            "total_tokens": 20001,
            "prompt_tokens_details": {
                "cached_tokens": 0,
                "cache_write_tokens": 20000 if first_turn else 0,
            },
        }
        send(
            {
                "id": "x",
                "object": "chat.completion.chunk",
                "model": body.get("model", ""),
                "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                "usage": usage,
            }
        )
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


def openai_models(base_url):
    return {
        "providers": {
            "mock": {
                "api": "openai-completions",
                "apiKey": "x",
                "baseUrl": base_url,
                "models": [
                    {
                        "id": "a",
                        "cost": {
                            "input": 1,
                            "output": 15,
                            "cacheRead": 0.1,
                            "cacheWrite": 1.25,
                        },
                    }
                ],
            }
        }
    }


def anthropic_models():
    return {
        "providers": {
            "anthropic": {
                "api": "anthropic-messages",
                "apiKey": "fixture",
                "baseUrl": "http://127.0.0.1:1",
                "models": [{"id": "claude-x"}],
            }
        }
    }


def settings_with(extra=None):
    value = copy.deepcopy(SEED)
    for key, item in (extra or {}).items():
        if isinstance(item, dict) and isinstance(value.get(key), dict):
            value[key].update(copy.deepcopy(item))
        else:
            value[key] = copy.deepcopy(item)
    return value


def write_root(path, settings, models):
    path.mkdir(parents=True, exist_ok=True)
    (path / "settings.json").write_text(json.dumps(settings, indent=2))
    (path / "models.json").write_text(json.dumps(models, indent=2))
    project = path / "project"
    project.mkdir(exist_ok=True)
    return project


def read_json(path):
    data = json.loads((path / "settings.json").read_text())
    data.pop("lastChangelogVersion", None)
    return data


def at(value, keys):
    for key in keys:
        if not isinstance(value, dict):
            return None
        value = value.get(key)
    return value


def launch(binary, root, project, mode, model, *, approve=False):
    args = [
        "--offline",
        "--tui-mode",
        mode,
        "--model",
        model,
        "--no-session",
    ]
    if approve:
        args.append("--approve")
    pty = Pty(
        str(binary),
        args,
        base_env(root),
        str(project),
        WIDTH,
        HEIGHT,
    )
    pty.settle(0.7, 30)
    return pty


def rows(pty, mode):
    return pty.screen.all_rows() if mode == "regular" else pty.screen.snapshot()


def has_text(pty, mode, needle):
    return any(needle in row["text"] for row in rows(pty, mode))


def wait_text(pty, mode, needle, timeout=20):
    deadline = time.time() + timeout
    while time.time() < deadline:
        pty.read_some(0.05)
        if has_text(pty, mode, needle):
            return True
    return False


def find_control(pty, label):
    pattern = re.compile(rf"^\s*[>→]\s+{re.escape(label)}\s{{2,}}(.*?)\s*$")
    for row in pty.screen.snapshot():
        match = pattern.match(row["text"])
        if match:
            return match.group(1)
    return None


def wait_control(pty, label, timeout=20):
    deadline = time.time() + timeout
    while time.time() < deadline:
        pty.read_some(0.05)
        value = find_control(pty, label)
        if value is not None:
            return value
    return None


def cache_rows(pty, mode):
    return [
        (row["text"], cell_signature(row))
        for row in rows(pty, mode)
        if "Cache miss" in row["text"]
    ]


def open_settings(pty):
    pty.send(b"/settings\r")


def close_settings(pty):
    pty.send(b"\x1b")


def toggle_cache_control(binary, root, mode, model):
    pty = launch(binary, root, root / "project", mode, model)
    try:
        open_settings(pty)
        pty.send(b"cache miss")
        before = wait_control(pty, CACHE_LABEL)
        description = has_text(pty, "fullscreen", CACHE_DESCRIPTION)
        if before is not None:
            pty.send(b"\r")
            after = wait_control(pty, CACHE_LABEL)
        else:
            after = None
        stored = at(read_json(root), ["showCacheMissNotices"])
        if after is not None:
            close_settings(pty)
        return before, after, description, stored
    finally:
        pty.close()


def run_turns(pty, mode, *, wait_for_notice):
    pty.send(b"first\r")
    assert wait_text(pty, mode, "↓1"), "First turn never reported its output token"
    first_notice = has_text(pty, mode, "Cache miss")
    pty.send(b"second\r")
    assert wait_text(pty, mode, "↓2"), "Second turn never reported its output token"
    found = wait_text(pty, mode, "Cache miss") if wait_for_notice else has_text(pty, mode, "Cache miss")
    return first_notice, found


class Checker:
    def __init__(self):
        self.failures = 0
        self.checks = 0

    def check(self, label, ref, cand, expected=None):
        self.checks += 1
        ok = ref == cand and (expected is None or ref == expected)
        print(f"{'PASS' if ok else 'FAIL'} {label}")
        if not ok:
            self.failures += 1
            print(f"  ref : {ref!r}")
            print(f"  cand: {cand!r}")
            if expected is not None:
                print(f"  want: {expected!r}")
        return ok

    def __call__(self, label, ref, cand, expected=None):
        return self.check(label, ref, cand, expected)

    def truth(self, label, value):
        self.checks += 1
        print(f"{'PASS' if value else 'FAIL'} {label}")
        if not value:
            self.failures += 1
        return value


def control_cases(ref_bin, cand_bin, root, check):
    settings, models = settings_with(), openai_models("http://127.0.0.1:1/v1")
    ref_root = root / "controls-cache-ref"
    cand_root = root / "controls-cache-cand"
    write_root(ref_root, settings, models)
    write_root(cand_root, settings, models)

    ref = toggle_cache_control(ref_bin, ref_root, "fullscreen", "mock/a")
    cand = toggle_cache_control(cand_bin, cand_root, "fullscreen", "mock/a")
    check("controls cache default", ref[0], cand[0], "false")
    check("controls cache description", ref[2], cand[2], True)
    check("controls cache toggle", ref[1], cand[1], "true")
    check("controls cache persistence", ref[3], cand[3], True)


def disabled_case(ref_bin, cand_bin, root, check, server_url):
    for mode in ("regular", "fullscreen"):
        outcomes = {}
        for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
            agent = root / f"disabled-{mode}-{name}"
            write_root(agent, settings_with(), openai_models(server_url))
            pty = launch(binary, agent, agent / "project", mode, "mock/a")
            try:
                first, found = run_turns(pty, mode, wait_for_notice=False)
                outcomes[name] = (first, found, cache_rows(pty, mode))
            finally:
                pty.close()
        check(f"cache-miss default-off first turn {mode}", outcomes["ref"][0], outcomes["cand"][0], False)
        check(f"cache-miss default-off notice {mode}", outcomes["ref"][1], outcomes["cand"][1], False)
        check(f"cache-miss default-off rows {mode}", outcomes["ref"][2], outcomes["cand"][2], [])


def restart_cache_case(ref_bin, cand_bin, root, check, server_url):
    for mode in ("regular", "fullscreen"):
        outcomes = {}
        for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
            agent = root / f"restart-cache-{mode}-{name}"
            write_root(agent, settings_with(), openai_models(server_url))
            first = toggle_cache_control(binary, agent, "fullscreen", "mock/a")
            if first[1] != "true" or first[3] is not True:
                outcomes[name] = None
                continue
            pty = launch(binary, agent, agent / "project", mode, "mock/a")
            try:
                first_notice, found = run_turns(pty, mode, wait_for_notice=True)
                outcomes[name] = (first_notice, found, cache_rows(pty, mode))
            finally:
                pty.close()
        check(f"cache-miss restart first turn {mode}", outcomes["ref"][0], outcomes["cand"][0], False)
        check(f"cache-miss restart notice {mode}", outcomes["ref"][1], outcomes["cand"][1], True)
        check(
            f"cache-miss restart rendered {mode}",
            outcomes["ref"][2],
            outcomes["cand"][2],
            [(" " + CACHE_TEXT, outcomes["ref"][2][0][1])] if outcomes["ref"][2] else [],
        )


def project_override_case(ref_bin, cand_bin, root, check):
    outcomes = {}
    for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
        agent = root / f"project-{name}"
        global_settings = settings_with({"showCacheMissNotices": True})
        project = write_root(agent, global_settings, anthropic_models())
        (project / ".pi").mkdir()
        (project / ".pi" / "settings.json").write_text(
            json.dumps({"showCacheMissNotices": True}, indent=2)
        )
        pty = launch(
            binary,
            agent,
            project,
            "fullscreen",
            "anthropic/claude-x",
            approve=True,
        )
        try:
            open_settings(pty)
            pty.send(b"cache miss")
            cache_before = wait_control(pty, CACHE_LABEL)
            pty.send(b"\r")
            cache_global = at(read_json(agent), ["showCacheMissNotices"])
            pty.send(b"\x1b")
            open_settings(pty)
            pty.send(b"cache miss")
            cache_after = wait_control(pty, CACHE_LABEL)
            outcomes[name] = (cache_before, cache_after, cache_global)
        finally:
            pty.close()
    check("project override cache row", outcomes["ref"][0], outcomes["cand"][0], "true")
    check("project override cache stays winning", outcomes["ref"][1], outcomes["cand"][1], "true")
    check("project override user cache write", outcomes["ref"][2], outcomes["cand"][2], False)


def diagnostic_case(ref_bin, cand_bin, root, check, server_url):
    for enabled in (True, False):
        counts = {}
        for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
            agent = root / f"diagnostics-{enabled}-{name}"
            models = anthropic_models()
            models["providers"]["anthropic"].update(apiKey="fixture", baseUrl=server_url.removesuffix("/v1"))
            write_root(agent, settings_with({"showCacheMissNotices": enabled}), models)
            pty = launch(binary, agent, agent / "project", "fullscreen", "anthropic/claude-x")
            counts[name] = []
            try:
                for turn in range(4):
                    pty.send(f"question {turn}\r".encode())
                    assert wait_text(pty, "fullscreen", f"↓{turn+1}"), (name, turn, [row["text"].strip() for row in rows(pty, "fullscreen") if row["text"].strip()])
                    notices = [row["text"].strip() for row in rows(pty, "fullscreen")
                               if "Anthropic dropped" in row["text"]]
                    counts[name].append(notices)
            finally:
                pty.close()
        one = "Anthropic dropped 1 thinking block (details in session)"
        two = "Anthropic dropped 2 thinking blocks (details in session)"
        expected = [[one], [one], [one, two], [one, two]] if enabled else [[], [], [], []]
        check(f"thinking drop notices, enabled={enabled}", counts["ref"], counts["cand"], expected)


def summary_cost_case(ref_bin, cand_bin, root, check):
    for mode in ("regular", "fullscreen"):
        for enabled in (True, False):
            outcomes = {}
            for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
                agent = root.resolve() / f"summary-cost-{mode}-{enabled}-{name}"
                project = write_root(agent, settings_with({"showCacheMissNotices": enabled}),
                                     openai_models("http://127.0.0.1:1/v1"))
                timestamp = "2026-01-01T00:00:00.000Z"
                usage = {"input": 1130, "output": 94, "cacheRead": 20, "cacheWrite": 6,
                         "cost": {"input": 0.125, "cacheRead": 0, "cacheWrite": 0, "output": 0, "total": 0.125}}
                entries = [
                    {"type":"session","version":3,"id":"summary-cost","cwd":str(project)},
                    {"type":"message","id":"u1","parentId":None,
                     "message":{"role":"user","content":"start","timestamp":0}},
                    {"type":"message","id":"a1","parentId":"u1","message":{"role":"assistant","api":"openai-completions",
                     "provider":"mock","model":"a","content":[{"type":"text","text":"initial response"}],
                     "usage":{**usage,"totalTokens":1250},"stopReason":"stop","timestamp":1}},
                    {"type":"branch_summary","id":"b1","parentId":"a1","fromId":"u1",
                     "summary":"branch summary","usage":usage},
                    {"type":"compaction","id":"c1","parentId":"b1","firstKeptEntryId":"b1",
                     "tokensBefore":700,"summary":"compacted history","usage":{**usage,"cost":{**usage["cost"],"total":0.009}}},
                    {"type":"message","id":"u2","parentId":"c1",
                     "message":{"role":"user","content":"cost fixture ready","timestamp":1}},
                ]
                session = project / "cost-example.jsonl"
                session.write_text("".join(json.dumps({**entry,"timestamp":timestamp})+"\n" for entry in entries))
                pty = Pty(str(binary), ["--offline","--session",str(session),"--tui-mode",mode,"--model","mock/a"],
                          base_env(agent),str(project),WIDTH,HEIGHT)
                try:
                    assert wait_text(pty, mode, "cost fixture ready"), (name, mode, [row["text"].strip() for row in rows(pty, mode) if row["text"].strip()])
                    pty.settle(0.2, 5)
                    lines = [row["text"].strip() for row in rows(pty, mode) if "tokens billed" in row["text"]]
                    outcomes[name] = sorted(lines)
                finally:
                    pty.close()
            expected = ["Branch summary: 1.3k tokens billed (~$0.13)", "Compaction: 1.3k tokens billed"] if enabled else []
            check(f"saved summary cost, {mode}, enabled={enabled}", outcomes["ref"], outcomes["cand"], expected)


def live_compaction_cost(ref_bin, cand_bin, root, check):
    fixture = runpy.run_path(str(Path(__file__).with_name("branch-summaries.py")))
    provider = fixture["Provider"]()
    try:
        for mode in ("regular", "fullscreen"):
            observed = {}
            for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
                home = root.resolve() / f"live-compaction-{mode}-{name}"
                home.mkdir()
                box = fixture["Box"](home, binary, provider)
                (box.agent / "settings.json").write_text(json.dumps(settings_with({
                    "defaultProvider": "fixture", "defaultModel": "summary-model",
                    "compaction": {"keepRecentTokens": 1}, "showCacheMissNotices": True})))
                pty = Pty(str(binary), ["--offline","--session",str(box.session),"--tui-mode",mode],
                          base_env(box.agent), str(box.project), WIDTH, HEIGHT)
                try:
                    assert wait_text(pty, mode, "abandoned"), (name, mode)
                    pty.send(b"/compact\r")
                    text = "Compaction: 20 tokens billed"
                    found = wait_text(pty, mode, text)
                    saved = [e for e in box.entries() if e.get("type") == "compaction"]
                    observed[name] = (found, len(provider.requests), len(saved))
                finally:
                    pty.close()
            check(f"live manual compaction cost in {mode}", observed["ref"], observed["cand"], (True, 2, 1))
    finally:
        provider.server.shutdown()
        provider.server.server_close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pi", default="/tmp/pi-v100-darwin-reference/pi/pi")
    parser.add_argument(
        "--port",
        default=str(
            Path(os.environ.get("CARGO_TARGET_DIR", Path(__file__).resolve().parents[2] / "target"))
            / "debug"
            / "pi-port"
        ),
    )
    args = parser.parse_args()
    ref_bin = Path(args.pi).resolve()
    cand_bin = Path(args.port).resolve()
    if not os.access(ref_bin, os.X_OK) or not os.access(cand_bin, os.X_OK):
        print("both binaries must be executable", file=sys.stderr)
        return 2

    server = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    server_url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    check = Checker()
    try:
        with tempfile.TemporaryDirectory(prefix="settings-notices-") as directory:
            root = Path(directory).resolve()
            control_cases(ref_bin, cand_bin, root, check)
            disabled_case(ref_bin, cand_bin, root, check, server_url)
            restart_cache_case(ref_bin, cand_bin, root, check, server_url)
            project_override_case(ref_bin, cand_bin, root, check)
            diagnostic_case(ref_bin, cand_bin, root, check, server_url)
            summary_cost_case(ref_bin, cand_bin, root, check)
            live_compaction_cost(ref_bin, cand_bin, root, check)
    finally:
        server.shutdown()
    print(f"\n{check.checks - check.failures}/{check.checks} checks passed")
    return 1 if check.failures else 0


if __name__ == "__main__":
    sys.exit(main())

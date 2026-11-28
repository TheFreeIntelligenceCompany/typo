#!/usr/bin/env python3
"""PTY differential for `/settings` cache-miss and warning controls.

Usage:
  python3 tests/reference/settings-notices-parity.py \
      --pi /tmp/pi-v100-darwin-reference/pi/pi \
      --port /tmp/df18-pi-port

The shared Cargo target directory can be overwritten by another worktree while
it is building, so copy the freshly linked DF18 binary before running this
script. Everything else is isolated under a temporary directory.

Cases compare Pi 1.0.0 and the Rust port through the same PTY driver:

* Cache-miss control: label, description, default, toggle, persistence.
* Warnings submenu: `Anthropic extra usage`, default, toggle, persistence.
* Project overrides: project values keep winning after a user toggle.
* Cache-miss notices: default-off, first-turn suppression, two-turn rendered
  notice in regular and fullscreen modes, and persistence across restart.
* Anthropic warning: rendered text/SGR in regular and fullscreen, suppression
  after toggling, restart persistence, and project override suppression.

A deterministic local OpenAI-compatible mock supplies the cache-write then
cache-miss usage. The Anthropic warning uses a fake `sk-ant-oat…` key and a dead
base URL; no request is made. No provider, network, credentials, or model text
controls the expected result.

Evidence class: TRUE-PTY.
"""
import argparse
import copy
import json
import os
import re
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
WARNING_LABEL = "Warnings"
WARNING_DESCRIPTION = "Enable or disable individual warnings"
ANTHROPIC_LABEL = "Anthropic extra usage"
ANTHROPIC_DESCRIPTION = "Warn when Anthropic subscription auth may use paid extra usage"
WARNING_TEXT = (
    "Warning: Anthropic subscription auth is active. Third-party harness usage "
    "draws from extra usage and is billed per token, not your Claude plan limits. "
    "Manage extra usage at https://claude.ai/settings/usage. Disable this warning "
    "in /settings."
)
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
                "apiKey": "sk-ant-oat01-test",
                "baseUrl": "http://127.0.0.1:1",
                "models": [{"id": "claude-x"}],
            }
        }
    }


def mixed_models(base_url):
    models = openai_models(base_url)
    models["providers"].update(anthropic_models()["providers"])
    return models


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


def warning_rows(pty, mode):
    result = []
    found = False
    for row in rows(pty, mode):
        text = row["text"]
        if "Warning: Anthropic subscription auth is active" in text:
            found = True
        if not found:
            continue
        if not text.startswith(" "):
            break
        result.append((text, cell_signature(row)))
    return result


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


def toggle_warning_control(binary, root, mode, model):
    pty = launch(binary, root, root / "project", mode, model)
    try:
        open_settings(pty)
        pty.send(b"warnings")
        main_before = wait_control(pty, WARNING_LABEL)
        main_description = has_text(pty, "fullscreen", WARNING_DESCRIPTION)
        if main_before is None:
            return (main_before, main_description, None, None, None, None, None)
        pty.send(b"\r")
        child_before = wait_control(pty, ANTHROPIC_LABEL)
        child_description = has_text(pty, "fullscreen", ANTHROPIC_DESCRIPTION)
        if child_before is not None:
            pty.send(b"\r")
            child_after = wait_control(pty, ANTHROPIC_LABEL)
        else:
            child_after = None
        stored = at(read_json(root), ["warnings", "anthropicExtraUsage"])
        close_settings(pty)
        main_after = wait_control(pty, WARNING_LABEL)
        return (
            main_before,
            main_description,
            child_before,
            child_description,
            child_after,
            stored,
            main_after,
        )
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
    for name, settings, models in (
        ("cache", settings_with(), openai_models("http://127.0.0.1:1/v1")),
        ("warning", settings_with(), anthropic_models()),
    ):
        ref_root = root / f"controls-{name}-ref"
        cand_root = root / f"controls-{name}-cand"
        write_root(ref_root, settings, models)
        write_root(cand_root, settings, models)

        if name == "cache":
            ref = toggle_cache_control(ref_bin, ref_root, "fullscreen", "mock/a")
            cand = toggle_cache_control(cand_bin, cand_root, "fullscreen", "mock/a")
            check("controls cache default", ref[0], cand[0], "false")
            check("controls cache description", ref[2], cand[2], True)
            check("controls cache toggle", ref[1], cand[1], "true")
            check("controls cache persistence", ref[3], cand[3], True)
        else:
            ref = toggle_warning_control(ref_bin, ref_root, "fullscreen", "anthropic/claude-x")
            cand = toggle_warning_control(cand_bin, cand_root, "fullscreen", "anthropic/claude-x")
            check("controls warnings row", ref[0], cand[0], "configure")
            check("controls warnings description", ref[1], cand[1], True)
            check("controls submenu default", ref[2], cand[2], "true")
            check("controls submenu description", ref[3], cand[3], True)
            check("controls submenu toggle", ref[4], cand[4], "false")
            check("controls submenu persistence", ref[5], cand[5], False)
            check("controls submenu return", ref[6], cand[6], "configure")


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


def warning_render_case(ref_bin, cand_bin, root, check, server_url):
    for mode in ("regular", "fullscreen"):
        outcomes = {}
        for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
            agent = root / f"warning-render-{mode}-{name}"
            write_root(agent, settings_with(), anthropic_models())
            pty = launch(binary, agent, agent / "project", mode, "anthropic/claude-x")
            try:
                wait_text(pty, mode, "Warning: Anthropic subscription auth", 20)
                warning = warning_rows(pty, mode)
                text = " ".join(row[0].strip() for row in warning)
                outcomes[name] = (warning, text)
            finally:
                pty.close()
        check(f"warning rendered text {mode}", outcomes["ref"][1], outcomes["cand"][1], WARNING_TEXT)
        check(f"warning rendered rows {mode}", outcomes["ref"][0], outcomes["cand"][0])


    outcomes = {}
    for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
        agent = root / f"ordinary-key-{name}"
        models = anthropic_models()
        models["providers"]["anthropic"]["apiKey"] = "fixture-sk-ant-oat-interior"
        write_root(agent, settings_with(), models)
        pty = launch(binary, agent, agent / "project", "fullscreen", "anthropic/claude-x")
        try:
            outcomes[name] = has_text(pty, "fullscreen", "Warning: Anthropic subscription auth")
        finally:
            pty.close()
    check("subscription marker inside an ordinary key", outcomes["ref"], outcomes["cand"], False)


def model_switch_warning_case(ref_bin, cand_bin, root, check, server_url):
    outcomes = {}
    for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
        agent = root / f"model-warning-{name}"
        write_root(agent, settings_with(), mixed_models(server_url))
        pty = launch(binary, agent, agent / "project", "fullscreen", "mock/a")
        try:
            pty.send(b"/model\r")
            pty.settle(0.5, 20)
            pty.send(b"\x1b")
            pty.settle(0.5, 20)
            canceled = has_text(pty, "fullscreen", "Warning: Anthropic subscription auth")
            pty.send(b"/model\r")
            pty.settle(0.5, 20)
            pty.send(b"claude-x")
            pty.settle(0.5, 20)
            pty.send(b"\r")
            switched = wait_text(pty, "fullscreen", "Warning: Anthropic subscription auth", 20)
            outcomes[name] = (canceled, switched)
        finally:
            pty.close()
    check("warning model cancel stays silent", outcomes["ref"][0], outcomes["cand"][0], False)
    check("warning model switch renders", outcomes["ref"][1], outcomes["cand"][1], True)


def warning_restart_case(ref_bin, cand_bin, root, check, server_url):
    outcomes = {}
    for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
        agent = root / f"warning-restart-{name}"
        write_root(agent, settings_with(), anthropic_models())
        first = toggle_warning_control(binary, agent, "fullscreen", "anthropic/claude-x")
        if first[4] != "false" or first[5] is not False:
            outcomes[name] = None
            continue
        pty = launch(binary, agent, agent / "project", "fullscreen", "anthropic/claude-x")
        try:
            pty.settle(0.8, 20)
            found = has_text(pty, "fullscreen", "Warning: Anthropic subscription auth")
            outcomes[name] = (found, warning_rows(pty, "fullscreen"))
        finally:
            pty.close()
    check("warning restarts disabled", outcomes["ref"][0], outcomes["cand"][0], False)
    check("warning restarts disabled rows", outcomes["ref"][1], outcomes["cand"][1], [])


def project_override_case(ref_bin, cand_bin, root, check):
    outcomes = {}
    for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
        agent = root / f"project-{name}"
        global_settings = settings_with(
            {
                "showCacheMissNotices": True,
                "warnings": {"anthropicExtraUsage": False},
            }
        )
        project = write_root(agent, global_settings, anthropic_models())
        (project / ".pi").mkdir()
        (project / ".pi" / "settings.json").write_text(
            json.dumps(
                {
                    "showCacheMissNotices": True,
                    "warnings": {"anthropicExtraUsage": False},
                },
                indent=2,
            )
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
            warning = has_text(pty, "fullscreen", "Warning: Anthropic subscription auth")
            open_settings(pty)
            pty.send(b"cache miss")
            cache_before = wait_control(pty, CACHE_LABEL)
            pty.send(b"\r")
            cache_global = at(read_json(agent), ["showCacheMissNotices"])
            pty.send(b"\x1b")
            open_settings(pty)
            pty.send(b"cache miss")
            cache_after = wait_control(pty, CACHE_LABEL)
            pty.send(b"\x1b")
            open_settings(pty)
            pty.send(b"warnings")
            pty.send(b"\r")
            child_before = wait_control(pty, ANTHROPIC_LABEL)
            pty.send(b"\r")
            warning_global = at(
                read_json(agent), ["warnings", "anthropicExtraUsage"]
            )
            pty.send(b"\x1b")
            pty.send(b"\x1b")
            open_settings(pty)
            pty.send(b"warnings")
            pty.send(b"\r")
            child_after = wait_control(pty, ANTHROPIC_LABEL)
            outcomes[name] = (
                warning,
                cache_before,
                cache_after,
                cache_global,
                child_before,
                child_after,
                warning_global,
            )
        finally:
            pty.close()
    check("project override warning suppressed", outcomes["ref"][0], outcomes["cand"][0], False)
    check("project override cache row", outcomes["ref"][1], outcomes["cand"][1], "true")
    check("project override cache stays winning", outcomes["ref"][2], outcomes["cand"][2], "true")
    check("project override user cache write", outcomes["ref"][3], outcomes["cand"][3], False)
    check("project override warning row", outcomes["ref"][4], outcomes["cand"][4], "false")
    check("project override warning stays winning", outcomes["ref"][5], outcomes["cand"][5], "false")
    check("project override user warning write", outcomes["ref"][6], outcomes["cand"][6], True)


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
            warning_render_case(ref_bin, cand_bin, root, check, server_url)
            model_switch_warning_case(ref_bin, cand_bin, root, check, server_url)
            warning_restart_case(ref_bin, cand_bin, root, check, server_url)
            project_override_case(ref_bin, cand_bin, root, check)
    finally:
        server.shutdown()
    print(f"\n{check.checks - check.failures}/{check.checks} checks passed")
    return 1 if check.failures else 0


if __name__ == "__main__":
    sys.exit(main())

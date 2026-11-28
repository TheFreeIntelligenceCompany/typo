#!/usr/bin/env python3
"""Differential: Pi 1.0.0 per-model thinking overrides.

Drives the same settings UI in Pi 1.0.0 and the Rust port, compares the two
steps (model list, supported levels, clear row, summaries), then verifies the
persisted ``modelThinkingLevels`` key and the ``reasoning_effort`` sent by
subsequent provider requests. A loopback OpenAI-compatible endpoint makes the
runtime checks deterministic and needs no credentials.

Usage:
  python3 tests/reference/settings-thinking-parity.py \
      --port "$CARGO_TARGET_DIR/debug/pi-port" \
      --pi /tmp/pi-v100-darwin-reference/pi/pi
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

TEMP = tempfile.TemporaryDirectory(prefix="thinking-parity-")
ROOT = Path(TEMP.name)
MODEL_RE = re.compile(r"^[>→]?\s*([^[]+?\s*\[[^\]]+\])(?:\s{2,}(\w+))?$")
LEVEL_RE = re.compile(
    r"^\s*[>→]?\s*(✓)?\s*(off|minimal|low|medium|high|xhigh|max)\s{2,}(.*)$"
)
SETTING_RE = re.compile(r"^\s*[>→]\s+Default thinking level per model\s{2,}(.+?)\s*$")
FOOTER_RE = re.compile(r"\(fake\) reasoner • ([a-z]+)")


class Recorder(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.bodies.append(body)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        self.wfile.write(
            b'data: {"choices":[{"index":0,"delta":{"role":"assistant",'
            b'"content":"ok"},"finish_reason":"stop"}]}\n\n'
            b"data: [DONE]\n\n"
        )


def bin_args(path):
    path = str(Path(path).resolve(strict=True))
    return ("node", [path]) if path.endswith(".js") else (path, [])


def env_for(root):
    return base_env(root, {"PI_OFFLINE": "1", "PI_SKIP_VERSION_CHECK": "1"})


def text(term):
    return "\n".join(row["text"] for row in term.screen.snapshot())


def wait(term, predicate, timeout=10):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        term.read_some(0.05)
        if predicate():
            return True
    return False


def wait_text(term, needle, timeout=10):
    if not wait(term, lambda: needle in text(term), timeout):
        raise AssertionError(f"missing {needle!r}; screen:\n{text(term)}")
    return text(term)


def key(term, data):
    os.write(term.master, data)
    time.sleep(0.05)
    term.settle(0.08, 0.8)


def setup(server_url, overrides=None, thinking="medium"):
    root = Path(tempfile.mkdtemp(dir=ROOT))
    models = {
        "providers": {
            "fake": {
                "api": "openai-completions",
                "apiKey": "x",
                "baseUrl": server_url,
                "models": [
                    {"id": "reasoner", "name": "Reasoner", "reasoning": True},
                    {"id": "plain", "name": "Plain", "reasoning": False},
                    {
                        "id": "limited",
                        "name": "Limited",
                        "reasoning": True,
                        "thinkingLevelMap": {"xhigh": None, "max": None},
                    },
                    {
                        "id": "extended",
                        "name": "Extended",
                        "reasoning": True,
                        "thinkingLevelMap": {"xhigh": "xhigh", "max": "max"},
                    },
                ],
            },
            "other": {
                "api": "openai-completions",
                "apiKey": "x",
                "baseUrl": server_url,
                "models": [{"id": "reasoner", "name": "Reasoner", "reasoning": True}],
            },
        }
    }
    (root / "models.json").write_text(json.dumps(models))
    (root / "settings.json").write_text(
        json.dumps(
            {
                "quietStartup": True,
                "theme": "system",
                "tuiMode": "fullscreen",
                "defaultThinkingLevel": thinking,
                "modelThinkingLevels": overrides or {},
            }
        )
    )
    return root, env_for(root)


def launch_ui(exe, args, root):
    term = Pty(
        exe,
        [
            *args,
            "--offline",
            "--tui-mode",
            "fullscreen",
            "--model",
            "fake/reasoner",
            "--no-session",
        ],
        env_for(root),
        str(root),
        110,
        40,
    )
    term.settle(0.5, 20)
    return term


def open_submenu(term, query=""):
    open_settings(term)
    key(term, b"model")
    wait_text(term, "Default thinking level per model")
    key(term, b"\r")
    wait_text(term, "Per-Model Thinking Level")
    if query:
        key(term, query.encode())
    return text(term)


def open_settings(term):
    key(term, b"/settings\r")
    wait_text(term, "Auto-compact")
    return text(term)


def settings_summary(term):
    key(term, b"model")
    wait_text(term, "Default thinking level per model")
    return setting_value(text(term))


def model_rows(screen):
    rows = []
    for line in screen.splitlines():
        if line.strip().startswith(("Per-Model", "Step 1/", "Type to filter")):
            continue
        match = MODEL_RE.match(line.strip())
        if match:
            rows.append((match.group(1).strip(), match.group(2) or None))
    return rows


def level_rows(screen):
    rows = []
    for line in screen.splitlines():
        match = LEVEL_RE.match(line)
        if match:
            rows.append(
                {
                    "level": match.group(2),
                    "active": bool(match.group(1)),
                    "description": match.group(3).strip(),
                }
            )
        elif "(clear override)" in line:
            _, description = line.split("(clear override)", 1)
            rows.append({"level": "(clear override)", "description": description.strip()})
    return rows


def setting_value(screen):
    for line in screen.splitlines():
        match = SETTING_RE.match(line)
        if match:
            return match.group(1)
    return None


def footer_level(screen):
    match = FOOTER_RE.search(screen)
    return match.group(1) if match else None


def stored(root):
    data = json.loads((root / "settings.json").read_text())
    data.pop("lastChangelogVersion", None)
    return data


def run_cli(exe, args, root, model, thinking=None, server=None):
    before = len(server.bodies) if server else 0
    command = [
        exe,
        *args,
        "--offline",
        "--no-session",
        "--provider",
        model.split("/")[0],
        "--model",
        model.split("/")[1],
        "-p",
        "hello",
    ]
    if thinking:
        command.extend(["--thinking", thinking])
    proc = subprocess.run(
        command,
        cwd=root,
        env=env_for(root),
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert proc.returncode == 0, (command, proc.stdout, proc.stderr)
    body = server.bodies[-1] if server and len(server.bodies) > before else None
    return body


def effort(body, field="reasoning_effort"):
    return body.get(field) if body else None


def ui_survey(exe, args, server_url):
    root, _ = setup(server_url, {"fake/reasoner": "low"})
    (root / "keybindings.json").write_text(json.dumps({"app.thinking.cycle": ["f4"]}))
    term = launch_ui(exe, args, root)
    try:
        open_settings(term)
        summary = settings_summary(term)
        wait_text(term, "F4 cycles in-session.")
        key(term, b"\r")
        wait_text(term, "Per-Model Thinking Level")
        models = model_rows(text(term))
        key(term, b"\x1b[B")
        key(term, b"\r")
        wait_text(term, f"Thinking Level for {models[1][0]}")
        key(term, b"\x1b")
        wait_text(term, "Per-Model Thinking Level")
        key(term, b"\r")
        wait_text(term, "Thinking Level for reasoner [fake]")
        reasoner = level_rows(text(term))
        key(term, b"\x1b")
        wait_text(term, "Per-Model Thinking Level")
        key(term, b"\x1b")
        wait_text(term, "Default thinking level per model")
        key(term, b"\x1b")
        wait(term, lambda: "Default thinking level per model" not in text(term) and "Per-Model Thinking Level" not in text(term))

        open_submenu(term, "plain")
        key(term, b"\r")
        wait_text(term, "Thinking Level for plain [fake]")
        plain = level_rows(text(term))
        key(term, b"\x1b")
        wait_text(term, "Per-Model Thinking Level")
        key(term, b"\x1b")
        wait_text(term, "Default thinking level per model")
        key(term, b"\x1b")
        wait(term, lambda: "Default thinking level per model" not in text(term) and "Per-Model Thinking Level" not in text(term))

        open_submenu(term, "limited")
        key(term, b"\r")
        wait_text(term, "Thinking Level for limited [fake]")
        limited = level_rows(text(term))
        key(term, b"\x1b")
        wait_text(term, "Per-Model Thinking Level")
        key(term, b"\x1b")
        wait_text(term, "Default thinking level per model")
        key(term, b"\x1b")
        wait(term, lambda: "Default thinking level per model" not in text(term) and "Per-Model Thinking Level" not in text(term))

        open_submenu(term, "extended")
        key(term, b"\r")
        wait_text(term, "Thinking Level for extended [fake]")
        extended = level_rows(text(term))
        key(term, b"\x1b")
        wait_text(term, "Per-Model Thinking Level")
        key(term, b"\x1b")
        wait_text(term, "Default thinking level per model")
        key(term, b"\x1b")
        wait(term, lambda: "Default thinking level per model" not in text(term) and "Per-Model Thinking Level" not in text(term))

        other_models = model_rows(open_submenu(term, "other"))
        key(term, b"\r")
        wait_text(term, "Thinking Level for reasoner [other]")
        other = level_rows(text(term))
        for _ in range(4):
            key(term, b"\x1b[B")
        key(term, b"\r")
        wait_text(term, "Per-Model Thinking Level")
        after_other = model_rows(text(term))
        key(term, b"\x1b")
        wait_text(term, "Default thinking level per model")
        key(term, b"\x1b")
        wait(term, lambda: "Default thinking level per model" not in text(term) and "Per-Model Thinking Level" not in text(term))
        saved = stored(root)
        return {
            "summary": summary,
            "models": models,
            "reasoner": reasoner,
            "plain": plain,
            "limited": limited,
            "extended": extended,
            "other_models": other_models,
            "other": other,
            "after_other": after_other,
            "modelThinkingLevels": saved.get("modelThinkingLevels"),
            "root": str(root),
        }
    finally:
        term.close()


def install_settings_probe(root):
    extensions = root / "extensions"
    extensions.mkdir(exist_ok=True)
    (extensions / "thinking-probe.ts").write_text("""
import {writeFileSync} from "node:fs";
export default pi => pi.registerCommand("read-thinking-overrides", {
  handler() {
    const settings = pi.getSettings();
    writeFileSync("thinking-probe.json", JSON.stringify({
      present: Object.hasOwn(settings, "modelThinkingLevels"),
      value: settings.modelThinkingLevels,
    }));
  },
});
""")


def check_extension_settings(term, root, expected):
    key(term, b"/read-thinking-overrides\r")
    output = root / "thinking-probe.json"
    assert wait(term, output.is_file), f"extension settings query did not run:\n{text(term)}"
    actual = json.loads(output.read_text())
    assert actual == expected, (actual, expected)


def clear_override(exe, args, server_url, bodies):
    root, _ = setup(server_url, {"fake/reasoner": "low"})
    install_settings_probe(root)
    term = launch_ui(exe, args, root)
    try:
        footer_before = footer_level(text(term))
        open_submenu(term)
        key(term, b"\r")
        wait_text(term, "Thinking Level for reasoner [fake]")
        for _ in range(3):
            key(term, b"\x1b[B")
        key(term, b"\r")
        wait_text(term, "Per-Model Thinking Level")
        key(term, b"\x1b")
        wait_text(term, "Default thinking level per model")
        summary = setting_value(text(term))
        key(term, b"\x1b")
        wait(term, lambda: "Default thinking level per model" not in text(term) and "Per-Model Thinking Level" not in text(term))
        assert wait(term, lambda: footer_level(text(term)) == "medium", 5), "clear footer"
        footer_after = footer_level(text(term))
        check_extension_settings(term, root, {"present": False})
        before = len(bodies)
        key(term, b"cleared\r")
        assert wait(term, lambda: len(bodies) > before, 10), "clear request"
        body = bodies[-1]
        return {
            "stored": stored(root),
            "effort": effort(body),
            "summary": summary,
            "footer_before": footer_before,
            "footer_after": footer_after,
            "root": str(root),
        }
    finally:
        term.close()


def set_current(exe, args, server_url, bodies):
    root, _ = setup(server_url, {"fake/reasoner": "low"})
    install_settings_probe(root)
    term = launch_ui(exe, args, root)
    try:
        footer_before = footer_level(text(term))
        open_submenu(term)
        key(term, b"\r")
        wait_text(term, "Thinking Level for reasoner [fake]")
        for _ in range(2):
            key(term, b"\x1b[B")
        key(term, b"\r")
        wait_text(term, "Per-Model Thinking Level")
        key(term, b"\x1b")
        wait_text(term, "Default thinking level per model")
        key(term, b"\x1b")
        wait(term, lambda: "Default thinking level per model" not in text(term) and "Per-Model Thinking Level" not in text(term))
        assert wait(term, lambda: footer_level(text(term)) == "high", 5), "selection footer"
        footer_after = footer_level(text(term))
        check_extension_settings(term, root, {"present": True, "value": {"fake/reasoner": "high"}})
        before = len(bodies)
        key(term, b"selected\r")
        assert wait(term, lambda: len(bodies) > before, 10), "selection request"
        body = bodies[-1]
        return {
            "stored": stored(root),
            "effort": effort(body),
            "footer_before": footer_before,
            "footer_after": footer_after,
            "root": str(root),
        }
    finally:
        term.close()


def cycle_session(exe, args, server_url, bodies):
    root, _ = setup(server_url, {"fake/reasoner": "low"})
    term = launch_ui(exe, args, root)
    try:
        footer_before = footer_level(text(term))
        before = len(bodies)
        key(term, b"\x1b[Z")
        assert wait(term, lambda: footer_level(text(term)) == "medium", 5), "cycle footer"
        footer_after = footer_level(text(term))
        key(term, b"cycled\r")
        assert wait(term, lambda: len(bodies) > before, 10), "cycle request"
        return {
            "effort": effort(bodies[-1]),
            "stored": stored(root),
            "footer_before": footer_before,
            "footer_after": footer_after,
            "root": str(root),
        }
    finally:
        term.close()


def comparable(value):
    if isinstance(value, dict):
        return {key: comparable(item) for key, item in value.items() if key != "root"}
    if isinstance(value, list):
        return [comparable(item) for item in value]
    return value


def compare(label, left, right, failures):
    if comparable(left) != comparable(right):
        failures.append((label, {"port": left, "pi": right}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", required=True)
    parser.add_argument("--pi", default="/tmp/pi-v100-darwin-reference/pi/pi")
    options = parser.parse_args()
    binaries = {"port": bin_args(options.port), "pi": bin_args(options.pi)}
    failures = []

    with ThreadingHTTPServer(("127.0.0.1", 0), Recorder) as server:
        server.bodies = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        url = f"http://127.0.0.1:{server.server_port}/v1"
        try:
            records = {}
            for name, (exe, args) in binaries.items():
                survey = ui_survey(exe, args, url)
                records[name] = {"ui": survey}
                survey_root = Path(survey["root"])
                records[name]["provider_scope"] = {
                    "fake": effort(run_cli(exe, args, survey_root, "fake/reasoner", server=server)),
                    "other": effort(run_cli(exe, args, survey_root, "other/reasoner", server=server)),
                }

                # Startup precedence: persisted override, explicit --thinking,
                # non-reasoning clamping, and unsupported max clamping.
                root, _ = setup(url, {"fake/reasoner": "low", "fake/plain": "high"})
                records[name]["restart"] = {
                    "override": effort(run_cli(exe, args, root, "fake/reasoner", server=server)),
                    "explicit": effort(run_cli(exe, args, root, "fake/reasoner", "high", server)),
                    "off": effort(run_cli(exe, args, root, "fake/reasoner", "off", server)),
                    "non_reasoning": effort(run_cli(exe, args, root, "fake/plain", server=server)),
                    "non_reasoning_explicit": effort(
                        run_cli(exe, args, root, "fake/plain", "high", server)
                    ),
                    "unsupported_max": effort(run_cli(exe, args, root, "fake/limited", "max", server)),
                    "unsupported_xhigh": effort(
                        run_cli(exe, args, root, "fake/limited", "xhigh", server)
                    ),
                    "extended_max": effort(run_cli(exe, args, root, "fake/extended", "max", server)),
                    "extended_xhigh": effort(
                        run_cli(exe, args, root, "fake/extended", "xhigh", server)
                    ),
                }

                set_result = set_current(exe, args, url, server.bodies)
                records[name]["set_current"] = set_result
                records[name]["set_restart"] = effort(
                    run_cli(exe, args, Path(set_result["root"]), "fake/reasoner", server=server)
                )

                clear_result = clear_override(exe, args, url, server.bodies)
                records[name]["clear"] = clear_result
                clear_root = Path(clear_result["root"])
                records[name]["clear_restart"] = effort(
                    run_cli(exe, args, clear_root, "fake/reasoner", server=server)
                )

                cycle = cycle_session(exe, args, url, server.bodies)
                records[name]["cycle"] = cycle
                cycle_root = Path(cycle["root"])
                records[name]["cycle_restart"] = effort(
                    run_cli(exe, args, cycle_root, "fake/reasoner", server=server)
                )
                records[name]["cycle_explicit"] = effort(
                    run_cli(exe, args, cycle_root, "fake/reasoner", "high", server)
                )
            compare("UI survey", records["port"]["ui"], records["pi"]["ui"], failures)
            compare("provider scope", records["port"]["provider_scope"], records["pi"]["provider_scope"], failures)
            compare("restart precedence", records["port"]["restart"], records["pi"]["restart"], failures)
            compare("set current", records["port"]["set_current"], records["pi"]["set_current"], failures)
            compare("set restart", records["port"]["set_restart"], records["pi"]["set_restart"], failures)
            compare("clear", records["port"]["clear"], records["pi"]["clear"], failures)
            compare("clear restart", records["port"]["clear_restart"], records["pi"]["clear_restart"], failures)
            compare("cycle", records["port"]["cycle"], records["pi"]["cycle"], failures)
            compare("cycle restart", records["port"]["cycle_restart"], records["pi"]["cycle_restart"], failures)
            compare("cycle explicit", records["port"]["cycle_explicit"], records["pi"]["cycle_explicit"], failures)
            for name in binaries:
                print(name, json.dumps(records[name], indent=2))
        finally:
            server.shutdown()
            thread.join()

    print()
    if failures:
        print(f"{len(failures)} FAILURE(S)")
        for failure in failures:
            print(json.dumps(failure, indent=2))
        return 1
    print("settings per-model thinking parity: Pi 1.0.0 and port match")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Differential: changelog expansion, collapse, and startup bookkeeping.

Runs Pi 1.0.0 against a copied executable with a local release-note fixture and
the native port against the same package changelog. Each case uses an isolated agent
directory and a local-only loopback provider. All network use is mocked:
`PI_OFFLINE=1`, `PI_TELEMETRY=0`, and the provider points at 127.0.0.1.

Usage:
  python3 tests/reference/changelog-startup-parity.py \
      --port "$CARGO_TARGET_DIR/debug/pi-port" \
      --pi /tmp/pi-v100-darwin-reference/pi/pi
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

TEMP = tempfile.TemporaryDirectory(prefix="changelog-startup-")
ROOT = Path(TEMP.name)
OFFICIAL_VERSION = "1.0.0"
PORT_HEADER = "pi-port 0.1.0"
OFFICIAL_OLD = "0.9.0"
NOTE = "Fixture release note"


class Loopback(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        self.rfile.read(length)
        body = (
            'data: {"id":"chatcmpl-fixture","object":"chat.completion.chunk",'
            '"created":0,"model":"a","choices":[{"index":0,"delta":{"role":"assistant",'
            '"content":"ok"},"finish_reason":"stop"}]}\n\n'
            "data: [DONE]\n\n"
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def start_loopback():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Loopback)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def package_binary(source):
    """Copy the official binary beside a fixture package.json and changelog."""
    package = ROOT / "official-package"
    if not package.exists():
        package.mkdir()
        shutil.copy2(source, package / "pi")
        (package / "package.json").write_text(json.dumps({"version": OFFICIAL_VERSION}))
        (package / "CHANGELOG.md").write_text(
            "\n".join(
                [
                    "# Changelog",
                    "",
                    "## 1.0.0",
                    "",
                    "- Fixture release note",
                    "- Another fixture note",
                    "",
                    "## 0.9.0",
                    "",
                    "- Older fixture note",
                    "",
                ]
            )
        )
    return package / "pi"


def env_for(root, agent):
    return base_env(
        root,
        {
            "HOME": str(root),
            "PI_CODING_AGENT_DIR": str(agent),
            "PI_OFFLINE": "1",
            "PI_TELEMETRY": "0",
            "PI_PACKAGE_DIR": str(ROOT / "official-package"),
            "PI_SKIP_VERSION_CHECK": "1",
        },
    )


def prepare(port, settings=None):
    root = Path(tempfile.mkdtemp(dir=ROOT))
    agent = root / "agent"
    agent.mkdir()
    (agent / "models.json").write_text(
        json.dumps(
            {
                "providers": {
                    "fake": {
                        "api": "openai-completions",
                        "apiKey": "x",
                        "baseUrl": f"http://127.0.0.1:{port}/v1",
                        "models": [{"id": "a"}],
                    }
                }
            }
        )
    )
    if settings is not None:
        (agent / "settings.json").write_text(json.dumps(settings, indent=2))
    return root, agent


def settings_file(agent):
    path = agent / "settings.json"
    if not path.exists():
        return {}
    return json.loads(path.read_text())


def visible(p):
    return "\n".join(line["text"] for line in p.screen.snapshot() if line["text"].strip())


def interactive(exe, agent, mode="regular", session=None, expected=None):
    root = agent.parent
    env = env_for(root, agent)
    args = ["--offline", "--model", "fake/a", "--tui-mode", mode]
    args += ["--session", str(session)] if session else ["--no-session"]
    p = Pty(exe, args, env, str(root), 110, 45)
    try:
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline and p.proc.poll() is None:
            p.read_some(0.1)
            rendered = visible(p)
            if "%/" in rendered and (expected is None or expected in rendered):
                break
        p.settle(0.5, 2)
        return visible(p), settings_file(agent)
    finally:
        p.close()


def noninteractive(exe, agent, session=None):
    root = agent.parent
    env = env_for(root, agent)
    args = ["--offline", "--model", "fake/a"]
    args += ["--session", str(session)] if session else ["--no-session"]
    args += ["-p", "hello"]
    result = subprocess.run(
        [exe, *args], cwd=root, env=env, text=True, capture_output=True, timeout=30
    )
    return result.stdout + result.stderr, settings_file(agent)


def has_changelog(text):
    return "What's New" in text or "Updated to v" in text


def run_suite(kind, exe, loopback_port):
    old = OFFICIAL_OLD
    version = OFFICIAL_VERSION
    note = NOTE
    header = "▀▀█" if kind == "pi" else PORT_HEADER
    results = []

    def check(case, condition, detail):
        results.append({"case": case, "ok": bool(condition), "detail": detail})

    root, agent = prepare(loopback_port)
    text, saved = interactive(exe, agent)
    check(
        "fresh install",
        not has_changelog(text) and saved.get("lastChangelogVersion") == version,
        {"changelog": has_changelog(text), "settings": saved},
    )

    if os.name == "posix" and os.geteuid() != 0:
        root, agent = prepare(loopback_port, {})
        directory = root / "immutable"
        directory.mkdir()
        original = directory / "settings.json"
        original.write_text("{}")
        (agent / "settings.json").unlink()
        (agent / "settings.json").symlink_to(original)
        original.chmod(0o444)
        directory.chmod(0o555)
        try:
            text, saved = interactive(exe, agent)
            check("read-only settings allow startup", "0.0%/" in text and saved == {},
                  {"text": text, "settings": saved})
        finally:
            directory.chmod(0o755)
            original.chmod(0o644)

    root, agent = prepare(loopback_port, {"lastChangelogVersion": old})
    text, saved = interactive(exe, agent)
    check(
        "upgrade expands",
        "What's New" in text
        and note in text
        and "Updated to v" not in text
        and saved.get("lastChangelogVersion") == version,
        {"text": text, "settings": saved},
    )
    restart_text, restart_saved = interactive(exe, agent)
    check(
        "restart stays quiet",
        not has_changelog(restart_text)
        and restart_saved.get("lastChangelogVersion") == version,
        {"text": restart_text, "settings": restart_saved},
    )

    root, agent = prepare(
        loopback_port, {"lastChangelogVersion": old, "collapseChangelog": True}
    )
    text, saved = interactive(exe, agent)
    check(
        "collapse regular",
        f"Updated to v{version}. Use /changelog to view full changelog." in text
        and "What's New" not in text
        and saved.get("lastChangelogVersion") == version,
        {"text": text, "settings": saved},
    )

    root, agent = prepare(loopback_port, {"lastChangelogVersion": old})
    text, saved = interactive(exe, agent, mode="fullscreen", expected=note)
    check(
        "upgrade fullscreen",
        "What's New" in text and note in text,
        {"text": text, "settings": saved},
    )

    root, agent = prepare(
        loopback_port, {"lastChangelogVersion": old, "collapseChangelog": True}
    )
    text, saved = interactive(exe, agent, mode="fullscreen", expected="Updated to v")
    check(
        "collapse fullscreen",
        f"Updated to v{version}. Use /changelog to view full changelog." in text
        and "What's New" not in text,
        {"text": text, "settings": saved},
    )

    root, agent = prepare(
        loopback_port, {"lastChangelogVersion": old, "quietStartup": True}
    )
    text, saved = interactive(exe, agent)
    check(
        "quiet true",
        header not in text and "What's New" in text and note in text,
        {"text": text, "settings": saved},
    )

    root, agent = prepare(
        loopback_port, {"lastChangelogVersion": old, "quietStartup": "header"}
    )
    text, saved = interactive(exe, agent)
    check(
        "quiet header",
        header in text and "What's New" in text and note in text,
        {"text": text, "settings": saved},
    )

    root, agent = prepare(loopback_port, {"lastChangelogVersion": old})
    session = root / "resumed.jsonl"
    output, saved = noninteractive(exe, agent, session=session)
    check(
        "non-interactive leaves marker",
        "What's New" not in output
        and "Updated to v" not in output
        and saved.get("lastChangelogVersion") == old,
        {"output": output, "settings": saved},
    )
    text, saved = interactive(exe, agent, session=session)
    check(
        "resumed session skips",
        not has_changelog(text) and saved.get("lastChangelogVersion") == old,
        {"text": text, "settings": saved},
    )

    return results


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", required=True)
    parser.add_argument("--pi", required=True)
    args = parser.parse_args()

    port_exe = str(Path(args.port).resolve())
    pi_exe = str(package_binary(Path(args.pi).resolve()))
    loopback = start_loopback()
    loopback_port = loopback.server_address[1]
    try:
        records = {
            "pi": run_suite("pi", pi_exe, loopback_port),
            "port": run_suite("port", port_exe, loopback_port),
        }
    finally:
        loopback.shutdown()
        loopback.server_close()

    failures = []
    by_kind = {
        kind: {row["case"]: row for row in rows} for kind, rows in records.items()
    }
    for case in by_kind["pi"]:
        a = by_kind["pi"][case]
        b = by_kind["port"][case]
        ok = a["ok"] and b["ok"]
        print(f"{case:28} pi={'ok' if a['ok'] else 'FAIL'} port={'ok' if b['ok'] else 'FAIL'}")
        if not ok:
            failures.append((case, a, b))
    if failures:
        for case, a, b in failures:
            print(f"\n--- {case} ---")
            print("pi:", json.dumps(a["detail"], indent=2))
            print("port:", json.dumps(b["detail"], indent=2))
        return 1
    print(f"changelog startup parity: {len(by_kind['pi'])} cases match")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

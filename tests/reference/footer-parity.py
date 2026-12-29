#!/usr/bin/env python3
"""PTY differential for the built-in interactive footer: official Pi vs Rust.

Usage: python3 tests/reference/footer-parity.py /path/to/pi /path/to/pi-port

Runs both binaries against a deterministic local OpenAI-compatible mock and
compares the footer rows (text and canonical SGR runs) in regular and
fullscreen mode. Covers the initial footer, a completed turn, model/thinking
changes, session naming, context warning/error colors, a non-default git
branch, disabled auto-compaction, provider-count prefixes, and extension
status rows. Live branch switching is not a parity case: official Pi's
fs.watch branch watcher does not fire for every HEAD replacement on macOS,
while the Rust port refreshes the branch while idle.

Evidence class: TRUE-PTY. No provider, network, or credentials are used.
"""
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env, cell_signature  # noqa: E402

WIDTH = 100
HEIGHT = 30


class IndexedPalettePty(Pty):
    """Terminal that exposes indexed colors and does not implement OSC color queries."""
    withhold_osc = True


class ReportedPalettePty(Pty):
    """Terminal that implements OSC color queries; delays the keyboard DA1 reply."""
    delay_initial_da1 = True
    separate_replies = True


class Mock(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        body = json.loads(self.rfile.read(length) or b"{}")
        messages = body.get("messages") or []
        last = messages[-1].get("content") if messages else ""
        text = last if isinstance(last, str) else "".join(
            part.get("text", "") for part in last or [] if isinstance(part, dict)
        )
        serialized = json.dumps(messages)
        prompt = 950 if "RED" in serialized else 800 if "AMBER" in serialized else 100
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()

        def send(payload):
            self.wfile.write(f"data: {json.dumps(payload)}\n\n".encode())
            self.wfile.flush()

        send({
            "id": "x",
            "object": "chat.completion.chunk",
            "model": body.get("model", ""),
            "choices": [{"index": 0, "delta": {"content": f"ECHO:{text[-200:]}"}, "finish_reason": None}],
        })
        send({
            "id": "x",
            "object": "chat.completion.chunk",
            "model": body.get("model", ""),
            "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": prompt, "completion_tokens": 10, "total_tokens": prompt + 10},
        })
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


def models(base_url, second_provider=False):
    data = {
        "providers": {
            "mock": {
                "baseUrl": base_url,
                "api": "openai-completions",
                "apiKey": "x",
                "models": [
                    {
                        "id": "echo-a",
                        "reasoning": True,
                        "contextWindow": 1000,
                        "maxTokens": 100,
                        "cost": {"input": 1000, "output": 2000, "cacheRead": 500, "cacheWrite": 1000},
                    },
                    {
                        "id": "echo-b",
                        "reasoning": False,
                        "contextWindow": 5000,
                        "maxTokens": 100,
                        "cost": {"input": 3000, "output": 4000, "cacheRead": 100, "cacheWrite": 3000},
                    },
                ],
            }
        }
    }
    if second_provider:
        data["providers"]["other"] = {
            "baseUrl": base_url,
            "api": "openai-completions",
            "apiKey": "x",
            "models": [{"id": "other-a", "contextWindow": 2000}],
        }
    return data


def write_config(agent, base_url, *, second_provider=False, auto_compact=True, theme=None):
    agent.mkdir(parents=True)
    (agent / "models.json").write_text(json.dumps(models(base_url, second_provider)))
    enabled = ["mock/echo-a", "mock/echo-b"]
    if second_provider:
        enabled.append("other/other-a")
    settings = {
        "defaultProvider": "mock",
        "defaultModel": "echo-a",
        "enabledModels": enabled,
        "compaction": {"enabled": auto_compact},
    }
    if theme:
        settings["theme"] = theme
    (agent / "settings.json").write_text(json.dumps(settings))


def footer_rows(pty):
    """Rows from the cwd/branch line through the footer's last nonblank row."""
    rows = pty.screen.snapshot()
    start = None
    for index, row in enumerate(rows):
        if "(fixture)" in row["text"] or "(other)" in row["text"]:
            start = index
            break
    if start is None:
        return None
    end = start
    while end < len(rows) and rows[end]["text"].strip():
        end += 1
    return [(row["text"], cell_signature(row)) for row in rows[start:end]]


def wait_footer(pty, predicate=lambda rows: True, timeout=15.0):
    """Wait until the footer exists, satisfies predicate, and stays stable."""
    deadline = time.time() + timeout
    previous = None
    stable_since = None
    while time.time() < deadline:
        pty.read_some(0.05)
        rows = footer_rows(pty)
        current = json.dumps(rows, sort_keys=True) if rows is not None else None
        if rows is not None and predicate(rows):
            if current == previous:
                if stable_since is not None and time.time() - stable_since >= 0.4:
                    return rows
            else:
                previous = current
                stable_since = time.time()
        else:
            previous = current
            stable_since = None
    rows = footer_rows(pty)
    return rows if rows is not None and predicate(rows) else None


def run_case(label, ref_bin, cand_bin, root, project, *, mode="regular", extra=(), config=None):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base_url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    settings = config or {}
    processes = []
    try:
        results = {}
        for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
            agent = root / f"{label}-{name}"
            write_config(agent, base_url, **settings)
            lock = agent / "auth.json.lock"
            if lock.is_dir():
                lock.rmdir()
            elif lock.exists():
                lock.unlink()
            env = base_env(root / "home", {"PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1"})
            pty = IndexedPalettePty(
                binary,
                ["--offline", "--tui-mode", mode, "--no-session", *extra],
                env,
                str(project),
                WIDTH,
                HEIGHT,
            )
            processes.append(pty)
            results[name] = {"pty": pty, "rows": wait_footer(pty)}
        failed = 0
        checks = []

        def compare(suffix, predicate=lambda rows: True):
            nonlocal failed
            ref = results["ref"]
            cand = results["cand"]
            if suffix != "initial":
                for item in (ref, cand):
                    item["rows"] = wait_footer(item["pty"], predicate)
            a, b = ref["rows"], cand["rows"]
            ok = a == b and a is not None and predicate(a)
            print(f"{'PASS' if ok else 'FAIL'} {label} {suffix}")
            if not ok:
                failed += 1
                print(f"  ref : {a}")
                print(f"  cand: {b}")
            checks.append(ok)

        compare("initial", lambda rows: any("echo-a" in text for text, _ in rows))
        for item in results.values():
            item["pty"].send(b"GO\r")
        compare("turn", lambda rows: any("↑100 ↓10 $0.120 11.0%" in text for text, _ in rows))

        # Branch reads are covered deterministically by the branch case below:
        # official Pi's fs.watch branch watcher does not fire for every HEAD
        # replacement on macOS, while the Rust port also refreshes on idle.

        for item in (results["ref"]["pty"], results["cand"]["pty"]):
            item.send(b"\x10")  # Ctrl+P
        compare("model", lambda rows: any("echo-b" in text for text, _ in rows))

        for item in (results["ref"]["pty"], results["cand"]["pty"]):
            item.send(b"\x10")
        compare("model-back", lambda rows: any("echo-a" in text for text, _ in rows))

        for item in (results["ref"]["pty"], results["cand"]["pty"]):
            item.send(b"AMBER\r")
        compare("context-warning", lambda rows: any("81.0%" in text for text, _ in rows))

        for item in (results["ref"]["pty"], results["cand"]["pty"]):
            item.send(b"RED\r")
        compare("context-error", lambda rows: any("96.0%" in text for text, _ in rows))

        # Typo shows the name in the line above the message box, Pi beside the folder.
        cand = results["cand"]["pty"]
        cand.send(b"/name Demo\r")
        rows = wait_footer(cand, lambda _: any(row["text"].rstrip().endswith("─ Demo ─") for row in cand.screen.snapshot()))
        ok = rows is not None and not any("Demo" in text for text, _ in rows)
        print(f"{'PASS' if ok else 'FAIL'} {label} session-name")
        failed += not ok
        checks.append(ok)

        return failed, len(checks)
    finally:
        for pty in processes:
            pty.close()
        server.shutdown()


def simple_case(label, ref_bin, cand_bin, root, project, *, mode="regular", extra=(), config=None, terminal=None, expected=(), absent=()):
    """One-shot case: compare the initial footer of both binaries."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base_url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    processes = []
    try:
        rows = {}
        for name, binary in (("ref", ref_bin), ("cand", cand_bin)):
            agent = root / f"{label}-{name}"
            write_config(agent, base_url, **(config or {}))
            lock = agent / "auth.json.lock"
            if lock.is_dir():
                lock.rmdir()
            elif lock.exists():
                lock.unlink()
            env = base_env(root / "home", {"PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1"})
            pty = (terminal or IndexedPalettePty)(
                binary,
                ["--offline", "--tui-mode", mode, "--no-session", *extra],
                env,
                str(project),
                WIDTH,
                HEIGHT,
            )
            processes.append(pty)
            def matches(rows):
                text = "\n".join(line for line, _ in rows)
                return all(fragment in text for fragment in expected) and all(fragment not in text for fragment in absent)

            rows[name] = wait_footer(pty, matches)
        ok = rows["ref"] == rows["cand"] and rows["ref"] is not None
        print(f"{'PASS' if ok else 'FAIL'} {label} initial")
        if not ok:
            print(f"  ref : {rows['ref']}")
            print(f"  cand: {rows['cand']}")
        return (0 if ok else 1), 1
    finally:
        for pty in processes:
            pty.close()
        server.shutdown()


def main():
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] != "--reported-palette"):
        print(__doc__)
        return 2
    ref_bin, cand_bin = (Path(arg).resolve() for arg in sys.argv[1:3])
    if not os.access(ref_bin, os.X_OK) or not os.access(cand_bin, os.X_OK):
        print("both binaries must be executable", file=sys.stderr)
        return 2
    with tempfile.TemporaryDirectory(prefix="pifoot-") as directory:
        return compare(ref_bin, cand_bin, Path(directory).resolve())


def compare(ref_bin, cand_bin, root):
    (root / "home").mkdir()
    project = root / "home" / "project"
    project.mkdir()
    subprocess.run(["git", "init", "-q", "-b", "fixture"], cwd=project, check=True)

    failures = checks = 0
    if "--reported-palette" in sys.argv:
        failures, _ = simple_case("reported-palette", ref_bin, cand_bin, root, project, terminal=ReportedPalettePty, expected=("echo-a",))
        return failures
    for mode in ("regular", "fullscreen"):
        f, c = run_case(f"{mode}-lifecycle", ref_bin, cand_bin, root, project, mode=mode, config={"theme": "dark"} if mode == "fullscreen" else None)
        failures += f
        checks += c

    f, c = simple_case("no-auto-compact", ref_bin, cand_bin, root, project, config={"auto_compact": False}, expected=("0.0%/1.0k",), absent=("(auto)",))
    failures += f
    checks += c
    f, c = simple_case(
        "provider-count",
        ref_bin,
        cand_bin,
        root,
        project,
        config={"second_provider": True},
        expected=("(mock)",),
    )
    failures += f
    checks += c
    # Compare a footer that starts on a non-default branch, avoiding the
    # fs.watch timing difference documented above.
    subprocess.run(["git", "-C", str(project), "checkout", "-q", "-b", "other"], check=True)
    f, c = simple_case("branch-read", ref_bin, cand_bin, root, project, expected=("(other)",))
    failures += f
    checks += c
    subprocess.run(["git", "-C", str(project), "symbolic-ref", "HEAD", "refs/heads/fixture"], check=True)
    f, c = simple_case("thinking-high", ref_bin, cand_bin, root, project, extra=("--thinking", "high"), expected=("echo-a • high",))
    failures += f
    checks += c

    status_extension = root / "status.mjs"
    status_extension.write_text(
        'export default pi => pi.on("session_start", (_e, ctx) => {\n'
        '  ctx.ui.setStatus("z", "Second status");\n'
        '  ctx.ui.setStatus("a", "  First  status ");\n'
        "});\n"
    )
    f, c = simple_case("statuses", ref_bin, cand_bin, root, project, extra=("-e", str(status_extension)), expected=("First status Second status",))
    failures += f
    checks += c

    print(f"{checks - failures}/{checks} matched")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())

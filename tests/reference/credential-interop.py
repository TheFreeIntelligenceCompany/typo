#!/usr/bin/env python3
"""Credential-store interoperability: Pi 1.0.0 and the Rust port, one profile.

Usage: python3 credential-interop.py /path/to/pi /path/to/pi-port

Every profile is a throwaway HOME/PI_CODING_AGENT_DIR containing only a
synthetic `fixture` radius provider. The gateway is a loopback
ThreadingHTTPServer on 127.0.0.1. No real credential store is read and no
live provider is contacted.

Covered:
  * serial rotation in both orders (Pi then Rust, Rust then Pi);
  * deterministic concurrent rotation in both orders (the first process is
    held in the gateway while the second starts);
  * simultaneous races and native Pi/Pi and Rust/Rust races;
  * malformed stores (invalid JSON, array, null, string, empty, missing) in
    both orders, including file preservation;
  * stale `auth.json.lock` directories (Pi and Rust both reclaim them);
  * the legacy regular `auth.json.lock` file written by older pi-port builds
    (Pi cannot reclaim it; current Rust can, then Pi works again);
  * cancelling a waiter blocked behind the other implementation's rotation;
  * cleanup: no `auth.json.lock`, `oauth-refresh-*.lock`, or temp files.

Known gaps are printed at the end and are not failures:
  * Pi creates `models-store.json`; the port does not yet;
  * Pi writes auth fields as access/refresh/expires while Rust writes
    expires/access/refresh, so profiles written by Rust have a different key
    order (JSON values are equal);
  * Windows and NFS lock semantics were not exercised here.
"""
import argparse
import itertools
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("reference", type=Path)
parser.add_argument("candidate", type=Path)
options = parser.parse_args()
PI = options.reference.resolve(strict=True)
PORT = options.candidate.resolve(strict=True)
WORKSPACE = tempfile.TemporaryDirectory(prefix="pi-credential-interop-")
KNOWN_NOTES = []
FAILURES = []
REQUESTS = []
LOCK = threading.Lock()
NEXT = itertools.count(1)
GATE = {
    "enabled": False,
    "started": threading.Event(),
    "release": threading.Event(),
}


def note(text):
    KNOWN_NOTES.append(text)
    print(f"NOTE {text}")


def check(name, condition, detail=""):
    if condition:
        print(f"OK   {name}")
        return True
    FAILURES.append((name, detail))
    print(f"FAIL {name}\n  {detail}")
    return False


def profile(url, auth=None):
    root = Path(tempfile.mkdtemp(dir=WORKSPACE.name))
    agent = root / "agent"
    agent.mkdir()
    models = {
        "providers": {
            "fixture": {
                "oauth": "radius",
                "baseUrl": url,
                "models": [
                    {
                        "id": "fixture-model",
                        "name": "Fixture",
                        "api": "openai-completions",
                    }
                ],
            }
        }
    }
    (agent / "models.json").write_text(json.dumps(models))
    if auth is not None:
        (agent / "auth.json").write_text(auth if isinstance(auth, str) else json.dumps(auth))
    return root, agent


def expired_auth():
    return {
        "fixture": {
            "type": "oauth",
            "access": "access-initial",
            "refresh": "refresh-initial",
            "expires": 1,
        },
        "other": {"type": "api_key", "key": "keep-me"},
    }


def environment(root, agent):
    inherited = (
        "PATH",
        "SystemRoot",
        "WINDIR",
        "ComSpec",
        "PATHEXT",
        "TMP",
        "TEMP",
        "TMPDIR",
        "ProgramFiles",
        "ProgramW6432",
        "LANG",
    )
    env = {name: os.environ[name] for name in inherited if name in os.environ}
    env.update(
        HOME=str(root),
        USERPROFILE=str(root),
        APPDATA=str(root / "roaming"),
        LOCALAPPDATA=str(root / "local"),
        PI_CODING_AGENT_DIR=str(agent),
        PI_OFFLINE="1",
    )
    return env


def start(binary, root, agent, command="print-bearer-token", *options):
    return subprocess.Popen(
        [str(binary), "auth", command, "--provider", "fixture", *options],
        env=environment(root, agent),
        cwd=root,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )


def finish(process, timeout=60):
    out, err = process.communicate(timeout=timeout)
    return process.returncode, out.strip(), err.strip()


def run(binary, root, agent):
    return finish(start(binary, root, agent))


def reset_gate():
    GATE["enabled"] = False
    GATE["release"].clear()
    GATE["started"].clear()


def arm_gate():
    reset_gate()
    GATE["enabled"] = True


def release_gate():
    GATE["enabled"] = False
    GATE["release"].set()


def reset_requests():
    global NEXT
    with LOCK:
        REQUESTS.clear()
        NEXT = itertools.count(1)


def request_snapshot():
    with LOCK:
        return list(REQUESTS)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        length = int(self.headers.get("content-length", 0))
        body = self.rfile.read(length).decode()
        form = {
            key: values[0]
            for key, values in parse_qs(body, keep_blank_values=True).items()
        }
        with LOCK:
            number = next(NEXT)
            REQUESTS.append(
                {
                    "number": number,
                    "path": self.path,
                    "refresh": form.get("refresh_token"),
                }
            )
            first = len(REQUESTS) == 1
        if GATE["enabled"] and first:
            GATE["started"].set()
            GATE["release"].wait(timeout=30)
        payload = {
            "access_token": f"access-{number}",
            "refresh_token": f"refresh-{number}",
            "expires_in": 3600,
        }
        data = json.dumps(payload).encode()
        try:
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass


def stored(agent):
    path = agent / "auth.json"
    if not path.exists():
        return None
    try:
        return json.loads(path.read_text())
    except (json.JSONDecodeError, OSError):
        return path.read_text()


def lock_artifacts(agent):
    return sorted(
        path.name
        for path in agent.iterdir()
        if path.name.endswith(".lock") or ".tmp" in path.name
    )


def assert_synthetic(agent):
    resolved = agent.resolve()
    assert WORKSPACE.name in str(resolved), f"profile escaped the workspace: {resolved}"
    text = (resolved / "auth.json").read_text(errors="replace") if (resolved / "auth.json").exists() else ""
    for forbidden in ("sk-ant-", "sk-proj-", "OPENAI_API_KEY"):
        assert forbidden not in text, f"synthetic profile contains {forbidden}"


def assert_rotation(label, results, requests, agent):
    """Both processes succeed, one request rotates once, and state is clean."""
    values = stored(agent)
    check(
        f"{label}: one refresh request",
        len(requests) == 1,
        f"requests={[(r['number'], r['refresh']) for r in requests]}",
    )
    check(
        f"{label}: request used the synthetic refresh token",
        bool(requests) and requests[0]["refresh"] == "refresh-initial",
        f"requests={requests}",
    )
    for name, result in results:
        check(
            f"{label}: {name} used the rotated access token",
            result == (0, "access-1", ""),
            f"result={result!r}",
        )
    expected = {
        "access": "access-1",
        "refresh": "refresh-1",
    }
    record = values.get("fixture") if isinstance(values, dict) else None
    check(
        f"{label}: stored rotation is complete",
        isinstance(record, dict)
        and record.get("access") == expected["access"]
        and record.get("refresh") == expected["refresh"]
        and "expires" in record,
        f"stored={values!r}",
    )
    check(
        f"{label}: unrelated credential preserved",
        isinstance(values, dict) and values.get("other") == {"type": "api_key", "key": "keep-me"},
        f"stored={values!r}",
    )
    check(f"{label}: no lock or temp artifacts", not lock_artifacts(agent), f"{lock_artifacts(agent)}")
    assert_synthetic(agent)


def serial_case(label, first, second, url):
    reset_requests()
    root, agent = profile(url, expired_auth())
    first_result = run(first, root, agent)
    second_result = run(second, root, agent)
    results = [(first.name, first_result), (second.name, second_result)]
    assert_rotation(label, results, request_snapshot(), agent)


def concurrent_case(label, first, second, url):
    reset_requests()
    arm_gate()
    root, agent = profile(url, expired_auth())
    holder = start(first, root, agent)
    waiter = None
    try:
        started = GATE["started"].wait(timeout=10)
        check(f"{label}: first process reached the gated refresh", started, "gateway saw no request")
        waiter = start(second, root, agent)
        time.sleep(0.5)
        waiter_was_blocked = waiter.poll() is None
        check(
            f"{label}: second process waits for the first",
            waiter_was_blocked,
            f"second process already exited with {waiter.poll()!r}",
        )
    finally:
        release_gate()
    first_result = finish(holder)
    if waiter is None:
        check(f"{label}: second process started", False, "process failed to start")
        return
    second_result = finish(waiter)
    if not waiter_was_blocked:
        note(f"{label}: the second process failed or finished before the first released its lock")
    assert_rotation(
        label,
        [(first.name, first_result), (second.name, second_result)],
        request_snapshot(),
        agent,
    )


def race_case(label, left, right, url, repetitions=3):
    for repetition in range(repetitions):
        reset_requests()
        root, agent = profile(url, expired_auth())
        left_process = start(left, root, agent)
        right_process = start(right, root, agent)
        time.sleep(0.2)
        results = [
            (left.name, finish(left_process)),
            (right.name, finish(right_process)),
        ]
        assert_rotation(f"{label}:{repetition + 1}", results, request_snapshot(), agent)


def native_case(label, binary, url):
    serial_case(label, binary, binary, url)


def malformed_case(label, raw, url):
    """Both implementations agree and leave the malformed document alone."""
    solo = {}
    for binary in (PI, PORT):
        reset_requests()
        root, agent = profile(url, raw)
        result = run(binary, root, agent)
        solo[binary.name] = (result, (agent / "auth.json").read_text() if (agent / "auth.json").exists() else None)
        check(
            f"malformed:{label}:{binary.name}: no lock artifacts",
            not lock_artifacts(agent),
            f"{lock_artifacts(agent)}",
        )
    check(
        f"malformed:{label}: implementations agree",
        solo[PI.name][0] == solo[PORT.name][0],
        f"pi={solo[PI.name][0]!r} rust={solo[PORT.name][0]!r}",
    )
    if raw is not None:
        check(
            f"malformed:{label}: document is preserved",
            solo[PI.name][1] == raw and solo[PORT.name][1] == raw,
            f"pi={solo[PI.name][1]!r} rust={solo[PORT.name][1]!r}",
        )

    for label_order, first, second in (
        ("pi-rust", PI, PORT),
        ("rust-pi", PORT, PI),
    ):
        reset_requests()
        root, agent = profile(url, raw)
        first_result = run(first, root, agent)
        after_first = (agent / "auth.json").read_text() if (agent / "auth.json").exists() else None
        second_result = run(second, root, agent)
        after_second = (agent / "auth.json").read_text() if (agent / "auth.json").exists() else None
        check(
            f"malformed:{label}:{label_order}: no lock artifacts",
            not lock_artifacts(agent),
            f"{lock_artifacts(agent)}",
        )
        check(
            f"malformed:{label}:{label_order}: no refresh attempted",
            not request_snapshot(),
            f"{request_snapshot()}",
        )
        if raw is not None:
            check(
                f"malformed:{label}:{label_order}: shared document preserved",
                after_first == raw and after_second == raw,
                f"after-first={after_first!r} after-second={after_second!r}",
            )
        check(
            f"malformed:{label}:{label_order}: results agree",
            first_result[0] == second_result[0] and first_result[2] == second_result[2],
            f"first={first_result!r} second={second_result!r}",
        )


def credential_read_age_cases(url):
    # Valid unexpired fixture credentials isolate lock behavior from refresh HTTP.
    for age, command in ((12, "print-bearer-token"), (2, "print-bearer-token"), (2, "check")):
        pairs = []
        for binary in (PI, PORT):
            credentials = expired_auth()
            credentials["fixture"]["expires"] = 4102444800000
            root, agent = profile(url, credentials)
            lock = agent / "auth.json.lock"
            lock.mkdir()
            timestamp = time.time() - age
            os.utime(lock, (timestamp, timestamp))
            options = ("--json",) if command == "check" else ()
            pairs.append((binary, lock, start(binary, root, agent, command, *options)))
        for binary, lock, process in pairs:
            code, out, err = finish(process, timeout=45)
            if command == "check":
                check(f"read-age:{binary.name}: auth check waits for the async lock",
                      code == 0 and not lock.exists() and json.loads(out) ==
                      {"status": "ready", "provider": "fixture", "authType": "oauth"},
                      f"code={code} out={out!r} lock_exists={lock.exists()} {err}")
            elif age == 12:
                check(f"read-age:{binary.name}: sync reclaim",
                      (code, out, lock.exists()) == (0, "access-initial", False),
                      f"code={code} lock_exists={lock.exists()} {err}")
            else:
                check(f"read-age:{binary.name}: credential deadline preserves fresh lock",
                      code != 0 and not out and "Failed to resolve credential" in err and lock.is_dir(),
                      f"code={code} lock_exists={lock.exists()} {err}")


def stale_lock_case(url):
    for binary in (PI, PORT):
        reset_requests()
        root, agent = profile(url, expired_auth())
        lock = agent / "auth.json.lock"
        lock.mkdir()
        old = time.time() - 60
        os.utime(lock, (old, old))
        result = run(binary, root, agent)
        check(
            f"stale-lock:{binary.name}: reclaimed",
            result == (0, "access-1", "") and not lock.exists(),
            f"result={result!r} requests={request_snapshot()}",
        )
    for label, first, second in (("pi-rust", PI, PORT), ("rust-pi", PORT, PI)):
        reset_requests()
        root, agent = profile(url, expired_auth())
        lock = agent / "auth.json.lock"
        lock.mkdir()
        old = time.time() - 60
        os.utime(lock, (old, old))
        first_result = run(first, root, agent)
        second_result = run(second, root, agent)
        assert_rotation(
            f"stale-lock:{label}",
            [(first.name, first_result), (second.name, second_result)],
            request_snapshot(),
            agent,
        )


def legacy_lock_file_case(url):
    """A profile last written by pi-port 7a55983 has a regular lock file."""
    reset_requests()
    root, agent = profile(url, expired_auth())
    lock = agent / "auth.json.lock"
    lock.write_text("")
    pi_result = run(PI, root, agent)
    check(
        "legacy-lock: Pi 1.0.0 cannot reclaim a foreign regular lock file",
        pi_result[0] != 0 and lock.is_file(),
        f"result={pi_result!r} lock={'file' if lock.is_file() else 'gone'}",
    )
    note(
        "Pi 1.0.0 waits for a regular file at auth.json.lock and then fails "
        "(proper-lockfile uses rmdir, which cannot remove a file). Current "
        "Rust migrates that state."
    )
    rust_result = run(PORT, root, agent)
    requests = request_snapshot()
    check(
        "legacy-lock: Rust reclaims it and rotates",
        rust_result == (0, "access-1", "") and not lock.exists() and len(requests) == 1,
        f"result={rust_result!r} lock={lock.exists()} requests={requests}",
    )
    pi_after = run(PI, root, agent)
    check(
        "legacy-lock: Pi works again after Rust migrates the profile",
        pi_after == (0, "access-1", "") and not lock.exists() and len(request_snapshot()) == 1,
        f"result={pi_after!r} lock={lock.exists()} requests={request_snapshot()}",
    )


def cancellation_case(label, holder_binary, waiter_binary, url):
    if os.name == "nt":
        note("cancellation: skipped signal delivery on Windows")
        return
    reset_requests()
    arm_gate()
    root, agent = profile(url, expired_auth())
    holder = start(holder_binary, root, agent)
    waiter = None
    waiter_result = None
    try:
        started = GATE["started"].wait(timeout=10)
        check(f"{label}: holder reached the gated refresh", started, "gateway saw no request")
        waiter = start(waiter_binary, root, agent)
        time.sleep(0.5)
        blocked = waiter.poll() is None
        check(
            f"{label}: waiter is blocked before cancellation",
            blocked,
            f"waiter already exited with {waiter.poll()!r}",
        )
        if blocked:
            signalled = time.time()
            waiter.send_signal(signal.SIGINT)
            waiter_result = finish(waiter, timeout=10)
            elapsed = time.time() - signalled
            check(
                f"{label}: waiter exits promptly",
                elapsed < 5,
                f"elapsed={elapsed:.1f}s result={waiter_result!r}",
            )
        else:
            waiter_result = finish(waiter)
    finally:
        release_gate()
    holder_result = finish(holder)
    requests = request_snapshot()
    check(
        f"{label}: only the holder refreshed",
        len(requests) == 1,
        f"requests={[(r['number'], r['refresh']) for r in requests]}",
    )
    check(
        f"{label}: holder rotated successfully",
        holder_result == (0, "access-1", ""),
        f"holder={holder_result!r}",
    )
    check(
        f"{label}: cancelled waiter did not write",
        waiter_result is not None and waiter_result[0] != 0 and waiter_result[1] == "",
        f"waiter={waiter_result!r}",
    )
    assert_rotation(
        label,
        [(holder_binary.name, holder_result)],
        requests,
        agent,
    )


def main():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    url = f"http://127.0.0.1:{server.server_port}"
    print(f"pi={PI}\nrust={PORT}\ngateway={url}\nworkspace={WORKSPACE.name}")
    try:
        serial_case("serial:pi-rust", PI, PORT, url)
        serial_case("serial:rust-pi", PORT, PI, url)
        concurrent_case("concurrent:pi-first", PI, PORT, url)
        concurrent_case("concurrent:rust-first", PORT, PI, url)
        race_case("race:pi-rust", PI, PORT, url)
        race_case("race:rust-pi", PORT, PI, url)
        native_case("native:pi-pi", PI, url)
        native_case("native:rust-rust", PORT, url)
        for label, raw in (
            ("invalid-json", "{invalid"),
            ("array", "[]"),
            ("null", "null"),
            ("string", '"text"'),
            ("empty", ""),
            ("missing", None),
        ):
            malformed_case(label, raw, url)
        credential_read_age_cases(url)
        stale_lock_case(url)
        legacy_lock_file_case(url)
        cancellation_case("cancel:pi-holder-rust-waiter", PI, PORT, url)
        cancellation_case("cancel:rust-holder-pi-waiter", PORT, PI, url)
    finally:
        release_gate()
        server.shutdown()
        server.server_close()
        WORKSPACE.cleanup()

    print()
    if KNOWN_NOTES:
        print("Known gaps / observations (not failures):")
        for text in KNOWN_NOTES:
            print(f"  - {text}")
        print()
    if FAILURES:
        print(f"{len(FAILURES)} failure(s):")
        for name, detail in FAILURES:
            print(f"  - {name}: {detail}")
        return 1
    print("All interoperability checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

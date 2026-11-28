#!/usr/bin/env python3
"""Auth.json directory-lock ownership and takeover interop.

Usage: python3 credential-lock-ownership.py /path/to/pi /path/to/pi-port

All profiles are throwaway HOME/PI_CODING_AGENT_DIR trees with one synthetic
`fixture` radius provider. The gateway is a loopback ThreadingHTTPServer; no
real credential store is read and no live provider is contacted.

The process-barrier cases suspend a Rust holder after it has acquired
`auth.json.lock` and reached the gateway, age the lock directory past Pi's
30-second stale threshold, and run a Rust or Pi takeover. They check that the
resumed old holder does not remove the takeover's lock and cannot persist a
stale rotated credential. A separate holder uses the pinned Pi
`proper-lockfile` package to cover the Pi-owner compromise path.

Simultaneous stale reclaim, a held legacy advisory lock, and symlink aliases
are covered separately. Different aliases still use different literal lock
paths, matching Pi; that limitation is reported, not asserted away.

Pi's CLI refresh has a 15-second HTTP deadline and its proper-lockfile
heartbeat fires every 15 seconds, so a CLI refresh cannot stay suspended long
enough to observe a replacement lock. The optional --proper-lockfile argument
runs a small node holder using the pinned Pi dependency directly; it checks
the same compromise callback without an HTTP deadline.
"""
import argparse
import itertools
import json
import os
import select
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
parser.add_argument("--only", default="", help="comma-separated case label prefix")
parser.add_argument(
    "--proper-lockfile",
    type=Path,
    default=Path(os.environ["PI_PROPER_LOCKFILE"])
    if os.environ.get("PI_PROPER_LOCKFILE")
    else None,
    help="path to the pinned Pi node_modules/proper-lockfile",
)
options = parser.parse_args()
ONLY = [part for part in options.only.split(",") if part]
PI = options.reference.resolve(strict=True)
PORT = options.candidate.resolve(strict=True)
PROPER_LOCKFILE = (
    options.proper_lockfile.resolve(strict=True) if options.proper_lockfile else None
)
NODE = shutil.which("node")
WORKSPACE = tempfile.TemporaryDirectory(prefix="pi-lock-ownership-")
NOTES = []
FAILURES = []
REQUESTS = []
LOCK = threading.Lock()
NEXT = itertools.count(1)
GATE_LOCK = threading.Lock()
GATES = {}
ARMED = set()
POSIX = os.name != "nt"


def note(text):
    NOTES.append(text)
    print(f"NOTE {text}", flush=True)


def check(name, condition, detail=""):
    if condition:
        print(f"OK   {name}", flush=True)
        return True
    FAILURES.append((name, detail))
    print(f"FAIL {name}\n  {detail}", flush=True)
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
        (agent / "auth.json").write_text(
            auth if isinstance(auth, str) else json.dumps(auth)
        )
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


def start(binary, root, agent):
    return subprocess.Popen(
        [str(binary), "auth", "check", "--provider", "fixture", "--json", "--credentials"],
        env=environment(root, agent),
        cwd=root,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )


def finish(process, timeout=60):
    try:
        out, err = process.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        process.kill()
        out, err = process.communicate(timeout=10)
        return ("timeout", out.strip(), err.strip())
    out = out.strip()
    err = err.strip()
    if out.startswith("{"):
        try:
            result = json.loads(out)
            if process.returncode == 0 and result.get("status") == "ready":
                out = result.get("credentials", out)
            elif result.get("status") != "ready":
                out = ""
        except json.JSONDecodeError:
            pass
    return process.returncode, out, err


NODE_HOLDER = """const lockfile = require(process.argv[2]);
const path = process.argv[3];
const wait = Number(process.argv[4]);
let compromised = false;
lockfile
  .lock(path, {
    realpath: false,
    retries: 0,
    stale: 30000,
    onCompromised: () => {
      compromised = true;
    },
  })
  .then(async (release) => {
    console.log("LOCKED");
    await new Promise((resolve) => setTimeout(resolve, wait));
    console.log(compromised ? "COMPROMISED" : "OWNED");
    console.log(compromised ? "WRITE_SKIPPED" : "WOULD_WRITE");
    try {
      await release();
      console.log("RELEASED");
    } catch (error) {
      console.log(`RELEASE_ERROR ${error.code || error.message}`);
    }
  })
  .catch((error) => {
    console.log(`LOCK_ERROR ${error.code || error.message}`);
    process.exit(1);
  });
"""


def start_node_holder(agent, wait_ms):
    helper = Path(WORKSPACE.name) / "pi-lock-holder.cjs"
    helper.write_text(NODE_HOLDER)
    return subprocess.Popen(
        [
            NODE,
            str(helper),
            str(PROPER_LOCKFILE),
            str(agent / "auth.json"),
            str(wait_ms),
        ],
        cwd=agent.parent,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )


def wait_line(process, expected, timeout=15):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        ready, _, _ = select.select([process.stdout], [], [], 0.1)
        if not ready:
            continue
        line = process.stdout.readline().strip()
        if line == expected:
            return True
    return False


def node_output(process, timeout=30):
    out, err = process.communicate(timeout=timeout)
    return process.returncode, out.strip(), err.strip()


def reset_requests():
    global NEXT
    with LOCK:
        REQUESTS.clear()
        NEXT = itertools.count(1)
    with GATE_LOCK:
        GATES.clear()
        ARMED.clear()


def arm(number):
    with GATE_LOCK:
        ARMED.add(number)
        GATES.setdefault(
            number, {"started": threading.Event(), "release": threading.Event()}
        )


def wait_started(number, timeout=15):
    with GATE_LOCK:
        gate = GATES.setdefault(
            number, {"started": threading.Event(), "release": threading.Event()}
        )
    return gate["started"].wait(timeout=timeout)


def release(number):
    with GATE_LOCK:
        gate = GATES.setdefault(
            number, {"started": threading.Event(), "release": threading.Event()}
        )
    gate["release"].set()


def release_all():
    with GATE_LOCK:
        for gate in GATES.values():
            gate["release"].set()


def halt(process):
    os.kill(process.pid, signal.SIGSTOP)


def resume(process):
    os.kill(process.pid, signal.SIGCONT)


def auth_record(agent):
    return json.loads((agent / "auth.json").read_text())["fixture"]


def stored_access(agent):
    return auth_record(agent)["access"]


def lock_path(agent):
    return agent / "auth.json.lock"


def set_stale(agent):
    path = lock_path(agent)
    old = time.time() - 120
    os.utime(path, (old, old))


def artifacts(agent):
    return sorted(
        p.name
        for p in agent.iterdir()
        if ".lock" in p.name or "-reclaim-" in p.name or p.name.endswith(".tmp")
    )


def request_count():
    with LOCK:
        return len(REQUESTS)


class Gateway(BaseHTTPRequestHandler):
    def do_POST(self):
        number = next(NEXT)
        with LOCK:
            REQUESTS.append(number)
        length = int(self.headers.get("content-length", "0"))
        parse_qs(self.rfile.read(length).decode())
        with GATE_LOCK:
            gate = GATES.get(number) if number in ARMED else None
        if gate is not None:
            gate["started"].set()
            gate["release"].wait(timeout=90)
        body = json.dumps(
            {
                "access_token": f"access-{number}",
                "refresh_token": f"refresh-{number}",
                "expires_in": 3600,
                "token_type": "Bearer",
            }
        ).encode()
        try:
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except BrokenPipeError:
            pass

    def log_message(self, *_args):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Gateway)
server.daemon_threads = True
threading.Thread(target=server.serve_forever, daemon=True).start()
URL = f"http://127.0.0.1:{server.server_port}"


def run_pair(label, holder_bin, takeover_bin, takeover_holds_lock):
    """A holder is suspended under a live request, then a takeover begins."""
    reset_requests()
    root, agent = profile(URL, expired_auth())
    arm(1)
    holder = start(holder_bin, root, agent)
    if not check(f"{label}: holder reached gateway", wait_started(1)):
        holder.kill()
        finish(holder)
        return
    halt(holder)
    set_stale(agent)
    arm(2)
    takeover = start(takeover_bin, root, agent)
    if not check(f"{label}: takeover reached gateway", wait_started(2)):
        resume(holder)
        release(1)
        holder.kill()
        takeover.kill()
        finish(holder)
        finish(takeover)
        return

    if takeover_holds_lock:
        # Resume the old holder while the takeover still holds its lock.
        if POSIX:
            resume(holder)
            # Release the request before the HTTP deadline to exercise the
            # stale holder's write attempt while the takeover still owns the lock.
            release(1)
            holder_result = finish(holder)
            check(
                f"{label}: old holder rejected after takeover",
                holder_result[0] != 0 and holder_result[1] == "",
                repr(holder_result),
            )
            check(
                f"{label}: old holder did not remove takeover lock",
                lock_path(agent).is_dir(),
                f"lock present={lock_path(agent).is_dir()}",
            )
        else:
            release(1)
            holder_result = finish(holder)
            note(f"{label}: SIGSTOP ownership barrier skipped on Windows")
        release(2)
        takeover_result = finish(takeover)
    else:
        # Let the takeover finish and release before the old holder resumes.
        release(2)
        takeover_result = finish(takeover)
        if POSIX:
            resume(holder)
            release(1)
            holder_result = finish(holder)
            check(
                f"{label}: old holder refused write after takeover",
                holder_result[0] != 0 and holder_result[1] == "",
                repr(holder_result),
            )
        else:
            release(1)
            holder_result = finish(holder)
            note(f"{label}: SIGSTOP write barrier skipped on Windows")

    check(
        f"{label}: takeover succeeded",
        takeover_result == (0, "access-2", ""),
        repr(takeover_result),
    )
    check(
        f"{label}: final credential is the takeover's",
        stored_access(agent) == "access-2",
        stored_access(agent),
    )
    check(
        f"{label}: both rotations were requested",
        request_count() == 2,
        f"requests={REQUESTS}",
    )
    check(
        f"{label}: no lock artifacts remain",
        artifacts(agent) == [],
        f"artifacts={artifacts(agent)}",
    )


def pi_lock_holder(label):
    """Pi's proper-lockfile owner observes a replacement without an HTTP deadline."""
    if PROPER_LOCKFILE is None or NODE is None:
        note(f"{label}: set --proper-lockfile and install node to run the Pi lock holder")
        return
    reset_requests()
    root, agent = profile(URL, expired_auth())
    node = start_node_holder(agent, 18_000)
    if not check(f"{label}: proper-lockfile holder acquired", wait_line(node, "LOCKED")):
        node.kill()
        node_output(node)
        return
    set_stale(agent)
    arm(1)
    takeover = start(PORT, root, agent)
    if not check(f"{label}: Rust takeover reached gateway", wait_started(1)):
        node.kill()
        takeover.kill()
        node_output(node)
        finish(takeover)
        return
    release(1)
    takeover_result = finish(takeover)
    node_result = node_output(node)
    lines = node_result[1].splitlines()
    check(
        f"{label}: proper-lockfile marked the holder compromised",
        "COMPROMISED" in lines,
        repr(node_result),
    )
    check(
        f"{label}: compromised Pi holder skipped the write",
        "WRITE_SKIPPED" in lines,
        repr(node_result),
    )
    check(
        f"{label}: Rust takeover succeeded",
        takeover_result == (0, "access-1", ""),
        repr(takeover_result),
    )
    check(
        f"{label}: final credential is the takeover's",
        stored_access(agent) == "access-1",
        stored_access(agent),
    )
    check(f"{label}: no lock artifacts", artifacts(agent) == [], artifacts(agent))


def first_heartbeat(label, binary):
    reset_requests()
    root, agent = profile(URL, expired_auth())
    arm(1)
    holder = start(binary, root, agent)
    try:
        if not check(f"{label}: refresh started", wait_started(1)):
            return
        lock = lock_path(agent)
        initial = lock.stat().st_mtime_ns
        # The async lock's first renewal is due at 15s. Sample while the
        # loopback response is gated, before the 15s HTTP deadline.
        time.sleep(11)
        check(f"{label}: no early heartbeat", holder.poll() is None and
              lock.is_dir() and lock.stat().st_mtime_ns == initial)
    finally:
        release(1)
        result = finish(holder)
    check(f"{label}: refresh completed", result == (0, "access-1", ""), repr(result))


def heartbeat_replacement(label, holder_bin):
    """A resumed stale owner must not touch or delete a replacement lock."""
    reset_requests()
    root, agent = profile(URL, expired_auth())
    arm(1)
    holder = start(holder_bin, root, agent)
    if not check(f"{label}: holder reached gateway", wait_started(1)):
        holder.kill()
        finish(holder)
        return
    halt(holder)
    path = lock_path(agent)
    path.rmdir()
    path.mkdir()
    old = time.time() - 120
    os.utime(path, (old, old))
    before = path.stat().st_mtime_ns
    resume(holder)
    time.sleep(6 if holder_bin == PI else 11)
    after = path.stat().st_mtime_ns
    check(
        f"{label}: old holder did not touch replacement",
        before == after,
        f"before={before} after={after}",
    )
    release(1)
    result = finish(holder)
    check(
        f"{label}: old owner rejected",
        result[0] != 0 and result[1] == "",
        repr(result),
    )
    check(
        f"{label}: drop did not delete replacement",
        path.is_dir(),
        f"replacement present={path.is_dir()}",
    )
    check(f"{label}: no reclaimed artifacts", artifacts(agent) == ["auth.json.lock"], artifacts(agent))
    path.rmdir()


def stale_race(label, left_bin, right_bin, rounds=3):
    for round_number in range(rounds):
        reset_requests()
        root, agent = profile(URL, expired_auth())
        lock_path(agent).mkdir()
        set_stale(agent)
        left = start(left_bin, root, agent)
        right = start(right_bin, root, agent)
        left_result = finish(left)
        right_result = finish(right)
        prefix = f"{label}[{round_number}]"
        check(
            f"{prefix}: both reclaimers completed",
            left_result[0] == 0 and right_result[0] == 0,
            f"left={left_result!r} right={right_result!r}",
        )
        check(
            f"{prefix}: exactly one rotation",
            request_count() == 1,
            f"requests={REQUESTS}",
        )
        check(
            f"{prefix}: final credential rotated",
            stored_access(agent) == "access-1",
            stored_access(agent),
        )
        check(f"{prefix}: no artifacts", artifacts(agent) == [], artifacts(agent))


def legacy_lock(label, binary):
    if not POSIX:
        note(f"{label}: advisory flock barrier skipped on Windows")
        return
    import fcntl

    reset_requests()
    root, agent = profile(URL, expired_auth())
    path = lock_path(agent)
    path.write_text("legacy")
    descriptor = os.open(path, os.O_RDWR)
    fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
    process = start(binary, root, agent)
    time.sleep(0.7)
    check(f"{label}: waits for held legacy lock", process.poll() is None)
    fcntl.flock(descriptor, fcntl.LOCK_UN)
    os.close(descriptor)
    result = finish(process)
    check(f"{label}: migrated after release", result == (0, "access-1", ""), repr(result))
    check(
        f"{label}: legacy file removed",
        not path.exists() and not path.is_dir(),
        f"lock exists={path.exists()}",
    )
    check(f"{label}: no artifacts", artifacts(agent) == [], artifacts(agent))


def symlink_aliases():
    if not POSIX:
        note("symlink aliases: symlink creation skipped on Windows")
        return
    reset_requests()
    root = Path(tempfile.mkdtemp(dir=WORKSPACE.name))
    shared = root / "shared"
    shared.mkdir()
    target = shared / "auth.json"
    target.write_text(json.dumps(expired_auth()))
    agents = []
    for name in ("a", "b"):
        agent = root / name / "agent"
        agent.mkdir(parents=True)
        models = json.loads((profile(URL)[1] / "models.json").read_text())
        (agent / "models.json").write_text(json.dumps(models))
        (agent / "auth.json").symlink_to(target)
        agents.append(agent)
    a, b = agents

    result = finish(start(PORT, root, a))
    check("symlink: rust alias rotated target", result == (0, "access-1", ""), repr(result))
    result = finish(start(PI, root, b))
    check("symlink: pi alias reused rotation", result == (0, "access-1", ""), repr(result))
    check("symlink: one serial rotation", request_count() == 1, f"requests={REQUESTS}")
    check("symlink: target is regular", target.is_file() and not target.is_symlink())
    check("symlink: aliases remain symlinks", a.joinpath("auth.json").is_symlink() and b.joinpath("auth.json").is_symlink())
    check(
        "symlink: no lock artifacts beside target",
        not (shared / "auth.json.lock").exists()
        and not list(shared.glob("*reclaim*")),
        f"shared={sorted(p.name for p in shared.iterdir())}",
    )

    # Same alias path: Pi and Rust share the literal lock directory.
    reset_requests()
    target.write_text(json.dumps(expired_auth()))
    arm(1)
    rust = start(PORT, root, a)
    check("symlink: same-alias rust reached gateway", wait_started(1))
    pi = start(PI, root, a)
    time.sleep(0.6)
    check("symlink: same-alias pi waited", pi.poll() is None)
    release(1)
    rust_result = finish(rust)
    pi_result = finish(pi)
    check("symlink: same-alias rust succeeded", rust_result == (0, "access-1", ""), repr(rust_result))
    check("symlink: same-alias pi reused rotation", pi_result == (0, "access-1", ""), repr(pi_result))
    check("symlink: same-alias one rotation", request_count() == 1, f"requests={REQUESTS}")

    # Different aliases have different literal lock paths. Measure rather than
    # pretend the aliases serialize; this is the pinned Pi behavior too.
    reset_requests()
    target.write_text(json.dumps(expired_auth()))
    arm(1)
    first = start(PORT, root, a)
    check("symlink: different-alias first reached gateway", wait_started(1))
    second = start(PORT, root, b)
    time.sleep(1.0)
    second_requested = request_count() >= 2
    release(1)
    first_result = finish(first)
    second_result = finish(second)
    check("symlink: different-alias first completed", first_result[0] == 0, repr(first_result))
    check("symlink: different-alias second completed", second_result[0] == 0, repr(second_result))
    if second_requested:
        note(
            "symlink aliases with different literal lock paths refresh concurrently "
            "(matching Pi); the final token is whichever write lands last"
        )
    check(
        "symlink: different aliases did not share a lock",
        second_requested,
        f"requests={REQUESTS} (expected a second refresh)",
    )


def selected(label):
    return not ONLY or any(label.startswith(part) for part in ONLY)


try:
    cases = [
        ("rust-holder/rust-takeover/drop", lambda: run_pair("rust-holder/rust-takeover/drop", PORT, PORT, True)),
        ("rust-holder/pi-takeover/drop", lambda: run_pair("rust-holder/pi-takeover/drop", PORT, PI, True)),
        ("rust-holder/rust-takeover/write", lambda: run_pair("rust-holder/rust-takeover/write", PORT, PORT, False)),
        ("rust-holder/pi-takeover/write", lambda: run_pair("rust-holder/pi-takeover/write", PORT, PI, False)),
        ("first-heartbeat/pi", lambda: first_heartbeat("first-heartbeat/pi", PI)),
        ("first-heartbeat/rust", lambda: first_heartbeat("first-heartbeat/rust", PORT)),
        ("rust-heartbeat", lambda: heartbeat_replacement("rust-heartbeat", PORT)),
        ("pi-lock-holder", lambda: pi_lock_holder("pi-lock-holder")),
        ("stale-race/rust-rust", lambda: stale_race("stale-race/rust-rust", PORT, PORT)),
        ("stale-race/pi-rust", lambda: stale_race("stale-race/pi-rust", PI, PORT)),
        ("legacy/rust", lambda: legacy_lock("legacy/rust", PORT)),
        ("symlink", symlink_aliases),
    ]
    for label, case in cases:
        if selected(label):
            case()
finally:
    release_all()
    server.shutdown()
    server.server_close()
    WORKSPACE.cleanup()

print(flush=True)
for text in NOTES:
    print(f"NOTE {text}", flush=True)
if FAILURES:
    print(f"\n{len(FAILURES)} failure(s)", flush=True)
    for name, detail in FAILURES:
        print(f"  - {name}: {detail}", flush=True)
    sys.exit(1)
print("All auth lock ownership checks passed", flush=True)

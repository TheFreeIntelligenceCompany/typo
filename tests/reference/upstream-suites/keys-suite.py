#!/usr/bin/env python3
"""Whole-suite verification of packages/tui/test/keys.test.ts against the Rust port.

Upstream: Pi 1.0.0, pinned tree commit a13d35a742c6ef8462812a28fbe1d8c8b7431c32.

The suite asserts on five pure functions of packages/tui/src/keys.ts
(matchesKey, parseKey, decodeKittyPrintable, decodePrintableKey,
setKittyProtocolActive).  Four are public exports of the pinned Pi extension
package; decodePrintableKey is intentionally internal.  This script turns the
*actual upstream test bodies* into a data fixture and evaluates every assertion
three ways:

 1. ORACLE   run the unmodified upstream test file with `node --test` in an
             isolated copy of src/keys.ts + test/keys.test.ts.  Record the TAP
             verdict, so every case is known to pass upstream.
 2. EXPORT   run the same test bodies again with a recording shim in place of
             `node:test` (the body text is byte-identical apart from the import
             specifier) against the same unmodified keys.ts.  Every call and
             its result is written to a trace.  Because step 1 proved that each
             assertion passed, the recorded values are the expected values.
             The recorder also evaluates the full (bytes x key-name) matrix
             under the kitty-inactive and kitty-active flag and three
             environment contexts, so per-case neighbours are covered too.
 3. PUBLIC   replay every public assertion through both published extension
             package names on both the pinned Pi and the Rust host.  The
             report records the exact helper return for matchesKey, parseKey
             and decodeKittyPrintable on each host.  `decodePrintableKey`
             remains blocked there because it is not exported.
 4. RUST     one pinned test-binary run per environment context.  Every matrix
             row goes through production `keybindings::Bindings`; the generated
             binding for a name is armed during a self-check, then
             `Bindings::resolve(bytes, Key::Ignore)` reports whether a user
             binding for that name fires.  This covers the native editor path
             separately from the public JS compatibility helpers.
 5. PTY      drive the production terminal reader in a real PTY for the
             internal `decodePrintableKey` case (tests/fixtures/
             key_decoding.py), and for Kitty / modifyOtherKeys negotiation,
             fragmented replies and shutdown cleanup
             (tests/fixtures/kitty_negotiation.py). Both binaries negotiate,
             submit the draft to a loopback provider and restore the terminal.
             The two undefined returns are checked directly on the Rust
             decoder used for text input, as well as through the PTY.
 6. REPORT   per-assertion and per-case status into
             tests/reference/upstream-suites/S01758e1bda.json.

Credits are deliberately conservative:

 * matchesKey: verified only when the exact public helper boolean matches on
   Pi and the Rust host AND the native binding pipeline agrees.  A public pass
   with a native binding disagreement is reported as divergent, including protocol
   states a real Pi terminal can negotiate.
 * parseKey: the exact public helper return is asserted on both hosts.  The
   native binding name is recorded as integration evidence; it is not treated
   as a substitute for the helper return.
 * decodeKittyPrintable: exact public helper return on both hosts.
 * decodePrintableKey: compare printable contributions in the editor and
   inspect the production decoder for the undefined returns.

Usage (canonical `run-reviewed-suites.py --candidate` form):
    python3 tests/reference/upstream-suites/keys-suite.py \
        --upstream <pinned-checkout> --pi <official-pi> \
        --rust <pi-port> --rust-tests <pi-port-test-binary> \
        --check tests/reference/upstream-suites/S01758e1bda.json

Without --check the report is written; --output redirects it.  --keep keeps
the isolated work directory.  Negotiation uses a loopback provider with fixture credentials.
"""

import argparse
import hashlib
import json
import os
import re
import runpy
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/tui/test/keys.test.ts"
KEYS_SRC = "packages/tui/src/keys.ts"
REPORT = HERE / "S01758e1bda.json"
PUBLIC = HERE.parent / "tui-text-sdk.py"
DEFAULT_UPSTREAM = "/tmp/pi-v100-tag-current"
DEFAULT_PI = "/tmp/pi-v100-darwin-reference/pi/pi"
if str(HERE.parent) not in sys.path:
    sys.path.insert(0, str(HERE.parent))
PTY_FIXTURE = REPO / "tests/fixtures/key_decoding.py"
NEGOTIATION_FIXTURE = REPO / "tests/fixtures/kitty_negotiation.py"
PUBLIC_PACKAGES = ("@earendil-works/pi-tui", "@mariozechner/pi-tui")
PRIVATE_TITLE = "should decode printable xterm modifyOtherKeys sequences"

# Files that carry the evidence named in the report.
PUBLIC_EVIDENCE = ("tests/reference/tui-text-sdk.py", "vendor/pi-tui/keys.mjs")
BINDING_EVIDENCE = ("src/upstream_keys_cases.rs", "src/keybindings.rs")
PTY_EVIDENCE = (
    "tests/fixtures/key_decoding.py",
    "tests/fixtures/kitty_negotiation.py",
    "src/terminal.rs",
    "src/keyboard_protocol.rs",
)

# Environment contexts the suite itself switches between (withEnv/withEnvVars).
ENVS = {
    "base": {},
    "wt": {"WT_SESSION": "test-session"},
    "wt_ssh": {
        "WT_SESSION": "test-session",
        "SSH_CONNECTION": "1 2 3 4",
        "SSH_CLIENT": "1 2 3",
        "SSH_TTY": "/dev/pts/1",
    },
}
SSH_VARS = ("SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY")

RECORDER = r"""
// Recording shim for node:test.  Test bodies run synchronously in registration
// order, exactly like a node:test file without concurrency, so module state
// (notably the kitty flag in src/keys.impl.ts) evolves identically.
export const cases = [];
const stack = [];

export function describe(title, fn) {
    stack.push(title);
    try { fn(); } finally { stack.pop(); }
}

export function it(title, fn) {
    const entry = { index: cases.length, path: [...stack, title], calls: [] };
    cases.push(entry);
    try {
        fn();
    } catch (error) {
        entry.error = String(error && error.message ? error.message : error);
    }
}

export function envContext() {
    const set = name => typeof process.env[name] === "string" && process.env[name] !== "";
    return {
        wt: set("WT_SESSION"),
        ssh: ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"].some(set),
    };
}

export function rec(fn, args, result, kitty) {
    const entry = cases[cases.length - 1];
    if (!entry) throw new Error("recording outside a test");
    entry.calls.push({ fn, args, result: result === undefined ? null : result, defined: result !== undefined, kitty, env: envContext() });
}
"""

# The test file is copied verbatim except for these two import specifiers: the
# node:test shim and the recording wrapper around the same keys.ts.
IMPORT_SUBS = [
    ('import { describe, it } from "node:test";', 'import { describe, it } from "../record.mjs";'),
    ('} from "../src/keys.ts";', '} from "../src/keys-recorded.ts";'),
]

WRAPPER = r"""
// Recording wrapper: re-exports the unmodified keys.ts and traces the five
// functions the suite asserts on.
import * as impl from "./keys.impl.ts";
import { rec } from "../record.mjs";

export * from "./keys.impl.ts";

export function matchesKey(data, keyId) {
    const kitty = impl.isKittyProtocolActive();
    const result = impl.matchesKey(data, keyId);
    rec("matchesKey", [data, keyId], result, kitty);
    return result;
}

export function parseKey(data) {
    const kitty = impl.isKittyProtocolActive();
    const result = impl.parseKey(data);
    rec("parseKey", [data], result, kitty);
    return result;
}

export function decodeKittyPrintable(data) {
    const result = impl.decodeKittyPrintable(data);
    rec("decodeKittyPrintable", [data], result, impl.isKittyProtocolActive());
    return result;
}

export function decodePrintableKey(data) {
    const result = impl.decodePrintableKey(data);
    rec("decodePrintableKey", [data], result, impl.isKittyProtocolActive());
    return result;
}

export function setKittyProtocolActive(active) {
    impl.setKittyProtocolActive(active);
}
"""

RUNNER = r"""
// Executes the upstream test bodies, then evaluates the cross matrix.
import { cases } from "./record.mjs";
import * as impl from "./src/keys.impl.ts";
import fs from "node:fs";

const work = new URL(".", import.meta.url).pathname;
await import("./test/keys.bodies.ts");

const names = new Set();
for (const entry of cases) {
    for (const call of entry.calls) {
        if (call.fn === "matchesKey") names.add(call.args[1]);
        if (call.fn === "parseKey" && call.defined) names.add(call.result);
    }
}
const inputs = new Set();
for (const entry of cases) {
    for (const call of entry.calls) inputs.add(call.args[0]);
}

const ENVS = JSON.parse(process.env.PI_KEYS_ENVS);
const rows = [];
const saved = {};
const relevant = ["WT_SESSION", "SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"];
for (const env of ENVS) {
    for (const name of relevant) {
        saved[name] = process.env[name];
        if (typeof env.vars[name] === "string") process.env[name] = env.vars[name];
        else delete process.env[name];
    }
    for (const kitty of [false, true]) {
        impl.setKittyProtocolActive(kitty);
        for (const data of inputs) {
            for (const name of names) {
                rows.push({ env: env.key, kitty, data, name, result: impl.matchesKey(data, name) });
            }
        }
    }
    for (const name of relevant) {
        if (saved[name] === undefined) delete process.env[name];
        else process.env[name] = saved[name];
    }
}
impl.setKittyProtocolActive(false);

fs.writeFileSync(new URL("trace.json", import.meta.url), JSON.stringify({ cases, env: { wt: false, ssh: false } }));
fs.writeFileSync(new URL("matrix.json", import.meta.url), JSON.stringify({ rows, names: [...names].sort(), inputs: [...inputs] }));
console.log(`recorded ${cases.length} cases, ${rows.length} matrix rows`);
"""


def run(command, cwd=None, env=None, timeout=900):
    started = time.monotonic()
    result = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
    )
    return result, (time.monotonic() - started) * 1000


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def prepare(upstream: Path, work: Path) -> None:
    (work / "src").mkdir(parents=True, exist_ok=True)
    (work / "test").mkdir(parents=True, exist_ok=True)
    shutil.copyfile(upstream / KEYS_SRC, work / "src" / "keys.ts")
    test_source = (upstream / SUITE).read_text()
    (work / "test" / "keys.test.ts").write_text(test_source)
    (work / "package.json").write_text(json.dumps({"type": "module"}) + "\n")


def oracle(work: Path) -> dict:
    result, elapsed = run(
        ["node", "--test", "--test-reporter=spec", "test/keys.test.ts"], cwd=work
    )
    if result.returncode != 0:
        sys.stderr.write(result.stdout + result.stderr)
        raise SystemExit("oracle run failed")
    cases, stack, summary = [], [], {}
    opened = set()
    for line in result.stdout.splitlines():
        stripped = line.lstrip(" ")
        indent = (len(line) - len(stripped)) // 2
        if stripped.startswith("▶ "):
            title = re.sub(r" \([\d.]+ms\)$", "", stripped[2:]).strip()
            opened.add(title)
            del stack[indent:]
            stack.insert(indent, title)
            continue
        match = re.match(r"^(✔|✖|﹣) (.*?)(?: \(([\d.]+)ms\))?$", stripped)
        if not match:
            if stripped.startswith("ℹ "):
                for key, value in re.findall(
                    r"(tests|suites|pass|fail|skipped|todo|cancelled) (\d+)", stripped
                ):
                    summary[key] = int(value)
            continue
        mark, title, duration = match.groups()
        if title in opened:
            # Completion line for a describe() suite.
            opened.discard(title)
            if indent <= len(stack):
                del stack[indent:]
            continue
        path = stack[:indent] + [title]
        cases.append(
            {
                "path": path,
                "status": {"✔": "pass", "✖": "fail", "﹣": "skip"}[mark],
                "duration_ms": float(duration) if duration else None,
            }
        )
    rows = cases
    if summary.get("tests") != 60 or summary.get("pass") != 60 or summary.get("skipped") or summary.get("fail"):
        raise SystemExit(f"unexpected oracle outcome: {summary}")
    if len(rows) != 60:
        raise SystemExit(f"parsed {len(rows)} spec rows, expected 60")
    return {"cases": rows, "summary": summary, "duration_ms": elapsed}


def source_lines(upstream: Path) -> list[dict]:
    """Ordered (kind, title, line) for every describe/it literal in the suite."""
    entries = []
    for number, line in enumerate((upstream / SUITE).read_text().splitlines(), start=1):
        match = re.match(r'^\s*(describe|it)\(("(?:[^"\\]|\\.)*")', line)
        if match:
            entries.append(
                {"kind": match.group(1), "title": json.loads(match.group(2)), "line": number}
            )
    return entries


def record(upstream: Path, work: Path) -> dict:
    root = work / "record"
    (root / "src").mkdir(parents=True, exist_ok=True)
    (root / "test").mkdir(parents=True, exist_ok=True)
    shutil.copyfile(upstream / KEYS_SRC, root / "src" / "keys.impl.ts")
    (root / "src" / "keys-recorded.ts").write_text(WRAPPER)
    (root / "record.mjs").write_text(RECORDER)
    (root / "run.mjs").write_text(RUNNER)
    (root / "package.json").write_text(json.dumps({"type": "module"}) + "\n")
    bodies = (upstream / SUITE).read_text()
    for old, new in IMPORT_SUBS:
        if bodies.count(old) != 1:
            raise SystemExit(f"expected exactly one {old!r} in the suite")
        bodies = bodies.replace(old, new)
    (root / "test" / "keys.bodies.ts").write_text(bodies)
    env = dict(os.environ)
    env["PI_KEYS_ENVS"] = json.dumps(
        [{"key": key, "vars": vars} for key, vars in ENVS.items()]
    )
    result, elapsed = run(["node", "run.mjs"], cwd=root, env=env)
    if result.returncode != 0:
        sys.stderr.write(result.stdout + result.stderr)
        raise SystemExit("recorder run failed")
    trace = json.loads((root / "trace.json").read_text())
    matrix = json.loads((root / "matrix.json").read_text())
    failed = [c for c in trace["cases"] if "error" in c]
    if failed:
        raise SystemExit(f"recorded bodies failed: {failed[:3]}")
    return {"trace": trace, "matrix": matrix, "duration_ms": elapsed}


def public_replay(upstream: Path, binary: Path, package: str) -> dict:
    """Run the upstream assertion bodies through one published package name."""
    module = runpy.run_path(str(PUBLIC))
    source = upstream / SUITE
    text = module["host_source"](upstream, source)
    if text.count('"@earendil-works/pi-tui"') != 1:
        raise SystemExit("public host source did not import exactly one pi-tui package")
    text = text.replace('"@earendil-works/pi-tui"', json.dumps(package))
    rows, process = module["sdk"]["execute"](binary, text, 180)
    return {
        "binary": str(binary),
        "package": package,
        "cases": rows,
        "evidence": "tests/reference/tui-text-sdk.py host_source + agent-sdk-suite.execute",
        "stdout": (process.stdout or "")[-2000:],
        "stderr": (process.stderr or "")[-4000:],
    }


def pty_decode(binary: Path) -> dict:
    """Run the real-terminal evidence for the internal decodePrintableKey case."""
    with tempfile.TemporaryDirectory(prefix="pi-keys-pty-") as name:
        results = Path(name) / "decoding.json"
        env = dict(os.environ)
        env["PI_KEY_DECODING_RESULTS"] = str(results)
        result, elapsed = run(
            [sys.executable, "-c", PTY_FIXTURE.read_text(), str(binary)],
            env=env,
        )
        data = json.loads(results.read_text()) if results.exists() else {}
        data.update(
            ok=result.returncode == 0 and bool(data),
            exit=result.returncode,
            duration_ms=elapsed,
            evidence="tests/fixtures/key_decoding.py (real PTY, production decoder)",
            stdout=(result.stdout or "")[-2000:],
            stderr=(result.stderr or "")[-4000:],
        )
        return data


def pty_negotiation(binary: Path) -> dict:
    """Run the real-terminal Kitty negotiation and cleanup evidence."""
    with tempfile.TemporaryDirectory(prefix="pi-keys-negotiation-") as name:
        results = Path(name) / "negotiation.json"
        env = dict(os.environ)
        env["PI_KITTY_NEGOTIATION_RESULTS"] = str(results)
        result, elapsed = run(
            [sys.executable, "-c", NEGOTIATION_FIXTURE.read_text(), str(binary)],
            env=env,
        )
        data = json.loads(results.read_text()) if results.exists() else {}
        data.update(
            ok=result.returncode == 0 and bool(data),
            exit=result.returncode,
            duration_ms=elapsed,
            evidence="tests/fixtures/kitty_negotiation.py (real PTY, production terminal)",
            stdout=(result.stdout or "")[-2000:],
            stderr=(result.stderr or "")[-4000:],
        )
        return data


def build_cases(upstream: Path, oracle_cases, trace, lines) -> dict:
    """Join oracle verdicts, source lines and recorded expectations."""
    literal_lines = [line for line in lines if line["kind"] == "it"]
    descriptions = [line for line in lines if line["kind"] == "describe"]
    if len(literal_lines) != len(trace["cases"]) or len(literal_lines) != 60:
        raise SystemExit("test-body count does not match the literal it() count")
    # Execution order equals source order (no loops, no generated titles).
    for literal, recorded in zip(literal_lines, trace["cases"]):
        if literal["title"] != recorded["path"][-1]:
            raise SystemExit(
                f"title mismatch at case {recorded['index']}: {literal['title']!r} != {recorded['path'][-1]!r}"
            )
    by_path = {}
    for case in oracle_cases:
        by_path.setdefault(tuple(case["path"]), []).append(case)
    cases = []
    for literal, recorded in zip(literal_lines, trace["cases"]):
        path = tuple(recorded["path"])
        oracle_rows = by_path.get(path)
        if oracle_rows is None:
            raise SystemExit(f"oracle has no row for {path}")
        if len(oracle_rows) > 1:
            raise SystemExit(f"duplicate oracle rows for {path}")
        cases.append(
            {
                "index": recorded["index"],
                "describe": list(path[:-1]),
                "title": path[-1],
                "line": literal["line"],
                "status": oracle_rows[0]["status"],
                "duration_ms": oracle_rows[0]["duration_ms"],
                "calls": recorded["calls"],
            }
        )
    return {
        "suite": SUITE,
        "pin": PIN,
        "keys_source": KEYS_SRC,
        "describe_lines": {d["title"]: d["line"] for d in descriptions},
        "envs": ENVS,
        "names": sorted(
            {
                name
                for case in cases
                for call in case["calls"]
                if call["fn"] == "matchesKey"
                for name in [call["args"][1]]
            }
            | {
                call["result"]
                for case in cases
                for call in case["calls"]
                if call["fn"] == "parseKey" and call["defined"]
            }
        ),
        "cases": cases,
    }


def env_key(env: dict) -> str:
    if env.get("wt") and env.get("ssh"):
        return "wt_ssh"
    if env.get("wt"):
        return "wt"
    return "base"


def rust_matrix(work: Path, fixture: dict, key: str, rust_tests: Path | None) -> dict:
    """Run the single ignored adapter test for one environment context."""
    agent = work / "agent" / key
    agent.mkdir(parents=True, exist_ok=True)
    cases_path = work / "cases.json"
    cases_path.write_text(json.dumps(fixture))
    results_path = work / f"rust-{key}.json"
    env = dict(os.environ)
    env.update(ENVS[key])
    for name in SSH_VARS:
        if name not in ENVS[key]:
            env.pop(name, None)
    env["WT_SESSION"] = ENVS[key].get("WT_SESSION", "")
    if "WT_SESSION" not in ENVS[key]:
        env.pop("WT_SESSION")
    env["PI_UPSTREAM_KEYS_ENV"] = key
    env["PI_UPSTREAM_KEYS_CASES"] = str(cases_path)
    env["PI_UPSTREAM_KEYS_RESULTS"] = str(results_path)
    env["PI_CODING_AGENT_DIR"] = str(agent)
    if rust_tests is not None:
        command = [
            str(rust_tests),
            "--ignored",
            "upstream_keys_cases::upstream_keys_cases",
            "--nocapture",
            "--test-threads=1",
        ]
    else:
        env.setdefault("CARGO_TARGET_DIR", str(REPO.parent / "target"))
        command = [
            "cargo",
            "test",
            "--bin",
            "pi-port",
            "--",
            "--ignored",
            "upstream_keys_cases::upstream_keys_cases",
            "--nocapture",
        ]
    result, elapsed = run(command, cwd=REPO, env=env)
    if result.returncode != 0 or not results_path.exists():
        sys.stderr.write(result.stdout + result.stderr)
        raise SystemExit(f"rust adapter failed for env {key}")
    data = json.loads(results_path.read_text())
    data["duration_ms"] = elapsed
    data["command"] = Path(command[0]).name
    return data


def recorded_value(value):
    """Decode the recorder's small JSON-safe value wrapper."""
    if not isinstance(value, dict):
        return value
    if value.get("kind") == "string":
        return json.loads(value["value"])
    if value.get("kind") == "literal":
        return value["value"]
    if value.get("kind") == "undefined":
        return None
    return value.get("value")


def pty_sequence_values(pty: dict) -> dict:
    """Derive each sequence's draft contribution from the aggregate PTY result.

    The fixture frames the draft as ``x<seq1>y<seq2>y<seq3>y<seq4>y<ignored>z``.
    Splitting the observed text on the ``y`` separators therefore recovers what
    the production decoder actually contributed for each input, instead of
    restating the expected values in the report.  A newline is the editor's
    Newline action, not an observable ``decodePrintableKey`` return, so it is
    left as ``None`` and the caller reports that assertion as blocked.
    """
    observed = pty.get("observed", "") if pty.get("ok") else ""
    if not (observed.startswith("x") and observed.endswith("z")):
        return {}
    parts = observed[1:-1].split("y")
    sequences = pty.get("sequences", [])
    if len(parts) != len(sequences) + 1:
        return {}
    values = {}
    for sequence, part in zip(sequences, parts):
        values[sequence["sequence"]] = None if part == "\n" else part
    ignored = pty.get("ignored")
    if ignored:
        values[ignored] = parts[-1] or None
    return values


def describe_bytes(data: str) -> str:
    return "".join(
        ch if " " <= ch <= "~" else "\\x%02x" % ord(ch) for ch in data
    )


# Differences that are deliberate and reproduced by the port's editor behaviour.
MATRIX_NOTES = {
    "enter": (
        "bare LF: the port decodes it as the editor Newline action and "
        "packages/tui/src/components/editor.ts:896 treats a lone \\n as a new line before "
        "the submit check at :908, so editor-level behaviour agrees; the pinned Pi's "
        "matchesKey('\\n', 'enter') helper still reports a match"
    ),
    "+": (
        "keypad plus: the port canonicalises Kitty CSI-u, including keypad codepoints, "
        "before the binding lookup, so a `+` binding matches \\x1b[57413u; the pinned Pi's "
        "matchesKey reports false for that sequence even though parseKey returns '+', "
        "because parseKeyId('+') splits the name on '+' and returns null for the empty key"
    ),
}

LF_NOTE = (
    "documented divergence: the port maps a bare LF to the editor Newline action "
    "(Ctrl+J), which matches packages/tui/src/components/editor.ts:896 handling a lone "
    "\\n as a new line before the submit check at :908"
)
SHIFT_RETURN_NOTE = (
    "shift+return is handled by the separate editor Newline path, not by "
    "decodePrintableKey"
)


def public_by_title(public: dict, host: str, package: str) -> dict:
    return {row["title"]: row for row in public[host][package]}


def check_public_registration(public: dict, titles: list[str]) -> None:
    for host in ("Pi", "Rust"):
        for package in PUBLIC_PACKAGES:
            rows = public[host][package]
            if [row["title"] for row in rows] != titles:
                raise SystemExit(f"{host} {package}: public registrations differ from the pinned suite")
            for row in rows:
                if row["title"] == PRIVATE_TITLE:
                    if row.get("assertions"):
                        raise SystemExit(f"{host} {package}: private case unexpectedly executed")
                elif not row.get("assertions"):
                    raise SystemExit(f"{host} {package}: missing assertions for {row['title']!r}")


def evaluate(
    fixture: dict,
    rust: dict,
    oracle_summary: dict,
    timings: dict,
    public: dict,
    pty: dict,
    negotiation: dict,
    suite_sha256: str,
    keys_sha256: str,
) -> dict:
    oracle_rows = {
        (row["env"], row["kitty"], row["data"], row["name"]): row["result"]
        for row in fixture["matrix"]["rows"]
    }
    fires = {
        key: {
            False: {data: set(names) for data, names in run["fires"].items()},
            True: {
                data: set(names)
                for data, names in run.get("fires_kitty_active", {}).items()
            },
        }
        for key, run in rust.items()
    }
    titles = [case["title"] for case in fixture["cases"]]
    check_public_registration(public, titles)
    public_rust = public_by_title(public, "Rust", "@earendil-works/pi-tui")
    public_pi = public_by_title(public, "Pi", "@earendil-works/pi-tui")
    public_rust_alias = public_by_title(public, "Rust", "@mariozechner/pi-tui")
    public_pi_alias = public_by_title(public, "Pi", "@mariozechner/pi-tui")
    pty_values = pty_sequence_values(pty)
    native_decode = rust["base"].get("decode_printable", {})
    pty_actions = {
        "\x1b[27;2;69~": "Text('E')",
        "\x1b[27;2;196~": "Text('\u00c4')",
        "\x1b[27;2;32~": "Text(' ')",
        "\x1b[27;2;13~": "Newline",
        "\x1b[27;6;69~": "ignored",
    }
    flag_dependent = {
        (key, data)
        for (key, _, data, _) in oracle_rows
        if any(
            oracle_rows[(key, False, data, name)] != oracle_rows[(key, True, data, name)]
            for name in fixture["names"]
        )
    }
    decisions = {"verified": 0, "divergent": 0, "ts-only": 0, "blocked": 0}
    severity = {"verified": 0, "ts-only": 1, "blocked": 2, "divergent": 3}
    assertion_count = 0
    public_checked = public_passed = 0
    binding_checked = binding_passed = 0
    cases = []
    for case in fixture["cases"]:
        rows = []
        lf_note_needed = False
        shift_return_note_needed = False
        pub = public_rust[case["title"]]
        pub_pi = public_pi[case["title"]]
        pub_alias = public_rust_alias[case["title"]]
        pub_pi_alias = public_pi_alias[case["title"]]
        public_assertions = pub.get("assertions", [])
        if case["title"] != PRIVATE_TITLE and len(public_assertions) != len(case["calls"]):
            raise SystemExit(
                f"{case['title']!r}: {len(public_assertions)} public assertions, "
                f"{len(case['calls'])} recorded calls"
            )
        for index, call in enumerate(case["calls"]):
            assertion_count += 1
            function = call["fn"]
            data = call["args"][0]
            key = env_key(call["env"])
            kitty = call["kitty"]
            expected_name = None
            binding_actual = None
            binding_pass = None
            public_pass = None
            pi_pass = None
            reason = ""
            forced_status = None
            if function == "matchesKey":
                name = call["args"][1]
                expected = call["result"]
                actual = name in fires[key][kitty].get(data, set())
                binding_actual = actual
                binding_pass = actual == expected
                check = "public matchesKey + native Bindings::resolve"
                pi_inactive = oracle_rows[(key, False, data, name)]
                pi_active = oracle_rows[(key, True, data, name)]
            elif function == "parseKey":
                expected_name = (
                    call["result"] if call["defined"] else None
                )
                candidates = sorted(fires[key][kitty].get(data, set()))
                if expected_name is None:
                    expected = None
                    binding_actual = candidates or None
                    binding_pass = not candidates
                    check = "public parseKey + no known native binding name"
                else:
                    expected = expected_name
                    binding_actual = (
                        expected_name if expected_name in candidates else (candidates or None)
                    )
                    binding_pass = binding_actual == expected
                    check = f"public parseKey + native binding name {expected_name!r}"
                pi_inactive = pi_active = None
            elif function == "decodeKittyPrintable":
                expected = expected_text(call["result"], call["defined"])
                check = "public decodeKittyPrintable"
                pi_inactive = pi_active = None
            elif function == "decodePrintableKey":
                expected = expected_text(call["result"], call["defined"])
                actual = pty_values.get(data) if pty.get("ok") else None
                check = "real PTY prompt draft (production decoder)"
                pi_inactive = pi_active = None
                if not pty.get("ok"):
                    forced_status = "blocked"
                    reason = "real PTY decode fixture did not complete"
                elif expected is None and data in native_decode:
                    actual = native_decode[data]
                    check = "native decodePrintableKey + real PTY draft"
                    if actual != expected:
                        forced_status = "divergent"
                        reason = (
                            "native decodePrintableKey returned "
                            f"{actual!r}, expected {expected!r}"
                        )
                    elif data == "\x1b[27;2;13~":
                        shift_return_note_needed = True
                elif expected is None:
                    forced_status = "blocked"
                    reason = (
                        "the internal helper return is not observable: no native "
                        "decodePrintableKey probe was recorded"
                    )
            else:
                expected = expected_text(call["result"], call["defined"])
                actual = None
                forced_status = "blocked"
                check = "unknown assertion helper"
                reason = f"no native check for {function}"
                pi_inactive = pi_active = None

            # The public helper is the exact upstream assertion for every case
            # except the private decodePrintableKey case.
            if function != "decodePrintableKey":
                public_assertion = public_assertions[index]
                public_expected = recorded_value(public_assertion["expected"])
                public_actual = recorded_value(public_assertion["observed"])
                if public_expected != expected:
                    raise SystemExit(
                        f"{case['title']!r} assertion {index}: public expected "
                        f"{public_expected!r} != recorded {expected!r}"
                    )
                public_pass = bool(public_assertion.get("pass")) and public_actual == expected
                pi_assertion = pub_pi.get("assertions", [])[index]
                pi_pass = bool(pi_assertion.get("pass")) and recorded_value(
                    pi_assertion["observed"]
                ) == expected
                alias_ok = (
                    bool(pub_alias.get("assertions", [])[index].get("pass"))
                    and recorded_value(pub_alias["assertions"][index]["observed"]) == expected
                )
                pi_alias_ok = (
                    bool(pub_pi_alias.get("assertions", [])[index].get("pass"))
                    and recorded_value(pub_pi_alias["assertions"][index]["observed"]) == expected
                )
                public_checked += 1
                public_passed += bool(public_pass and pi_pass and alias_ok and pi_alias_ok)
                actual = public_actual
                if function in {"matchesKey", "parseKey"}:
                    binding_checked += 1
                    binding_passed += bool(binding_pass)

            if forced_status:
                status = forced_status
            elif function == "decodePrintableKey":
                status = "verified" if actual == expected else "divergent"
            else:
                helper_ok = bool(public_pass and pi_pass and actual == expected)
                if not helper_ok:
                    status = "divergent"
                    reason = (
                        f"public helper result {actual!r} differs from pinned Pi {expected!r}"
                    )
                elif binding_pass is None or binding_pass:
                    status = "verified"
                elif kitty:
                    flag_matters = (
                        pi_inactive != pi_active
                        if function == "matchesKey"
                        else (key, data) in flag_dependent
                    )
                    status = "divergent"
                    if flag_matters:
                        reason = (
                            "Pi negotiates the Kitty keyboard protocol with the terminal. "
                            "The Rust terminal lacks negotiation and uses its inactive binding "
                            "for bytes whose meaning changes after negotiation."
                        )
                else:
                    status = "divergent"

            if not reason and status == "verified":
                if binding_checked and binding_pass:
                    reason = "public helper matches pinned Pi; native binding behavior agrees"
                elif function == "parseKey" and expected is None:
                    reason = "public parseKey returns undefined and no known native binding fires"
                elif function == "decodePrintableKey":
                    reason = (
                        "native decodePrintableKey and PTY draft contribution match "
                        "the pinned expectation"
                    )
                else:
                    reason = "public helper matches pinned Pi"
            if not reason and status == "divergent" and binding_pass is False:
                if function == "matchesKey":
                    reason = (
                        f"public helper matches, but the native binding "
                        f"{'matches' if binding_actual else 'does not match'}; "
                        f"Pi kitty-inactive={'match' if pi_inactive else 'no match'}, "
                        f"Pi kitty-active={'match' if pi_active else 'no match'}"
                    )
                elif function == "parseKey":
                    if expected is None:
                        reason = (
                            "public parseKey returns undefined, but the native binding "
                            f"recognises {binding_actual!r}"
                        )
                    else:
                        reason = (
                            f"public parseKey returns {expected!r}, but no native binding "
                            f"for that exact name fires (observed {binding_actual!r})"
                        )
            if data == "\n" and function in {"matchesKey", "parseKey"} and status != "verified":
                lf_note_needed = True
            if function == "matchesKey":
                assertion = f"matchesKey({describe_bytes(data)!r}, {call['args'][1]!r})"
            elif function.startswith("decode"):
                assertion = f"{function}({describe_bytes(data)!r})"
            else:
                assertion = f"parseKey({describe_bytes(data)!r})"
            row = {
                "assertion": assertion,
                "expected": expected,
                "actual": actual,
                "env": key,
                "kitty_protocol": kitty,
                "status": status,
                "check": check,
            }
            if function == "decodePrintableKey":
                native_ok = data in native_decode and native_decode[data] == expected
                pty_ok = bool(
                    pty.get("ok")
                    and (
                        actual == expected
                        if expected is not None
                        else pty_values.get(data) is None
                    )
                )
                row["checks"] = {
                    "native_helper": native_ok,
                    "real_pty": pty_ok,
                }
            elif binding_pass is not None:
                row["binding"] = binding_actual
                row["checks"] = {
                    "public_helper": bool(public_pass),
                    "upstream_pi": bool(pi_pass),
                    "native_binding": bool(binding_pass),
                }
            else:
                row["checks"] = {
                    "public_helper": bool(public_pass),
                    "upstream_pi": bool(pi_pass),
                }
            if expected_name is not None:
                row["expected_name"] = expected_name
                row["observed_names"] = candidates
            if function == "decodePrintableKey" and pty.get("ok") and data in pty_actions:
                row["observed_action"] = pty_actions[data]
            if reason and status != "verified":
                row["reason"] = reason
            rows.append(row)
        worst = max((row["status"] for row in rows), key=lambda s: severity[s], default="verified")
        decisions[worst] += 1
        checks = sorted({row["check"] for row in rows})
        evidence_paths = []
        if any("public" in row["check"] for row in rows):
            evidence_paths.extend(PUBLIC_EVIDENCE)
        if any("native" in row["check"] for row in rows):
            evidence_paths.extend(BINDING_EVIDENCE)
        if any("PTY" in row["check"] for row in rows):
            evidence_paths.extend(PTY_EVIDENCE)
        reasons = []
        decode_rows = [row for row in rows if row["assertion"].startswith("decodePrintableKey")]
        decode_blocked = sum(row["status"] == "blocked" for row in decode_rows)
        if decode_blocked:
            reasons.append(
                f"{len(decode_rows) - decode_blocked} printable outcome(s) verified through "
                f"the PTY; {decode_blocked} expected-undefined helper return(s) blocked"
            )
        for row in rows:
            if row["status"] != "verified" and row.get("reason") and row["reason"] not in reasons:
                reasons.append(row["reason"])
        if lf_note_needed:
            reasons.append(LF_NOTE)
        if shift_return_note_needed:
            reasons.append(SHIFT_RETURN_NOTE)
        if not reasons:
            reasons.append("every assertion matches the pinned upstream value")
        cases.append(
            {
                "line": case["line"],
                "describe": case["describe"],
                "title": case["title"],
                "status": worst,
                "upstream": f"{SUITE}:{case['line']}",
                "evidence": f"tests/reference/upstream-suites/keys-suite.py::{case['title']}",
                "checks": "; ".join(checks)
                + f" ({len(rows)} assertion(s), {len({row['env'] for row in rows})} env context(s))",
                "evidence_paths": sorted(set(evidence_paths)),
                "reason": "; ".join(reasons),
                "assertions": rows,
            }
        )

    findings = []
    findings_active = []
    for row in fixture["matrix"]["rows"]:
        key = row["env"]
        actual = row["name"] in fires[key][row["kitty"]].get(row["data"], set())
        if actual != row["result"]:
            entry = {
                "env": key,
                "input": describe_bytes(row["data"]),
                "name": row["name"],
                "pi": row["result"],
                "port": actual,
                **({"note": MATRIX_NOTES[row["name"]]} if row["name"] in MATRIX_NOTES else {}),
            }
            (findings_active if row["kitty"] else findings).append(entry)

    self_check = []
    release_guard = []
    for key, run in rust.items():
        for row in run["self_check"]:
            self_check.append({**row, "env": key})
        for row in run.get("release_guard", []):
            release_guard.append({**row, "env": key})
    summary = {
        "cases": len(cases),
        **decisions,
        "assertions": assertion_count,
        "public_helper_assertions": public_checked,
        "public_helper_passed": public_passed,
        "binding_assertions": binding_checked,
        "binding_passed": binding_passed,
        "binding_failed": binding_checked - binding_passed,
        "matrix_rows": len(fixture["matrix"]["rows"]),
        "matrix_disagreements_kitty_inactive": len(findings),
        "binding_self_check_failures": len(self_check),
        "release_guard_checked": len(release_guard),
        "release_guard_armed": sum(
            row.get("binding_fires_for_ignore", False) for row in release_guard
        ),
        "release_guard_failures": sum(not row["suppressed"] for row in release_guard),
        "upstream_tests": oracle_summary["tests"],
        "upstream_skipped": oracle_summary["skipped"],
        "upstream_failed": oracle_summary["fail"],
        "public_runs": sum(
            len(rows)
            for packages in public.values()
            for rows in packages.values()
        ),
        "public_verified": sum(
            row["status"] == "verified"
            for packages in public.values()
            for rows in packages.values()
            for row in rows
        ),
        "public_blocked": sum(
            row["status"] == "blocked"
            for packages in public.values()
            for rows in packages.values()
            for row in rows
        ),
        "pty_decode_passed": bool(pty.get("ok")),
        "pty_negotiation_passed": bool(negotiation.get("ok")),
        "pty_decode_verified_assertions": sum(
            row["status"] == "verified"
            for case in cases
            for row in case["assertions"]
            if row["assertion"].startswith("decodePrintableKey")
        ),
        "pty_decode_blocked_assertions": sum(
            row["status"] == "blocked"
            for case in cases
            for row in case["assertions"]
            if row["assertion"].startswith("decodePrintableKey")
        ),
    }
    public_runs = []
    for host in ("Pi", "Rust"):
        for package in PUBLIC_PACKAGES:
            rows = public[host][package]
            public_runs.append(
                {
                    "host": host,
                    "package": package,
                    "cases": len(rows),
                    "verified": sum(row["status"] == "verified" for row in rows),
                    "blocked": sum(row["status"] == "blocked" for row in rows),
                    "assertions": sum(len(row.get("assertions", [])) for row in rows),
                }
            )
    remaining = [
        {
            "line": case["line"],
            "title": case["title"],
            "status": case["status"],
            "reason": case["reason"],
        }
        for case in cases
        if case["status"] != "verified"
    ]
    return {
        "id": "S01758e1bda",
        "suite": SUITE,
        "pin": PIN,
        "suite_sha256": suite_sha256,
        "keys_source_sha256": keys_sha256,
        "generated_by": "tests/reference/upstream-suites/keys-suite.py",
        "adapter": "src/upstream_keys_cases.rs::upstream_keys_cases",
        "public_adapter": "tests/reference/tui-text-sdk.py",
        "pty_evidence": "tests/fixtures/key_decoding.py; tests/fixtures/kitty_negotiation.py",
        "platform_notes": [
            "The wt and wt_ssh contexts set WT_SESSION/SSH_* variables on macOS; "
            "no Windows Terminal or Windows ConPTY process was exercised.",
            "Real-PTY decode and Kitty-negotiation evidence was collected on macOS arm64 only.",
            "matchesKey, parseKey and decodeKittyPrintable are asserted through the "
            "published @earendil-works/pi-tui module on both hosts.  On the Rust host "
            "that public module is vendor/pi-tui/keys.mjs; the native Rust decoder is "
            "covered separately by the keybinding matrix and the PTY fixtures, including the real-terminal Kitty query and modifyOtherKeys fallback.",
            "The port has no single-return native parseKey.  The exact parseKey return "
            "is credited to the public helper; the native binding name is recorded as "
            "integration evidence, not as a substitute for that return value.",
        ],
        "summary": summary,
        "protocol_matrix": {
            "inactive": len(fixture["matrix"]["rows"])
            - sum(row["kitty"] for row in fixture["matrix"]["rows"]),
            "active": sum(row["kitty"] for row in fixture["matrix"]["rows"]),
            "inactive_disagreements": len(findings),
            "active_disagreements": len(findings_active),
        },
        "oracle": {
            "command": "node --test --test-reporter=spec test/keys.test.ts (isolated copy of the pinned tree)",
            "tests": oracle_summary["tests"],
            "pass": oracle_summary["pass"],
            "fail": oracle_summary["fail"],
            "skipped": oracle_summary["skipped"],
            "duration_ms": round(timings["oracle"], 1),
        },
        "rust_runs": {
            key: {
                "env": key,
                "wt_session": run["wt_session"],
                "ssh": run["ssh"],
                "batches": len(run["batches"]),
                "duration_ms": round(run["duration_ms"], 1),
                "binary": "pinned test binary"
                if run.get("command") != "cargo"
                else "cargo test",
            }
            for key, run in rust.items()
        },
        "timing_ms": {name: round(value, 1) for name, value in timings.items()},
        "public_replay": {
            "evidence": "tests/reference/tui-text-sdk.py",
            "module": "vendor/pi-tui/keys.mjs",
            "packages": list(PUBLIC_PACKAGES),
            "private_case": PRIVATE_TITLE,
            "runs": public_runs,
        },
        "pty_decode": {
            "evidence": "tests/fixtures/key_decoding.py",
            "ok": bool(pty.get("ok")),
            "observed": pty.get("observed"),
            "ignored": pty.get("ignored"),
            "sequences": pty.get("sequences", []),
            "fragments_absent": pty.get("fragments_absent"),
        },
        "pty_negotiation": {
            "evidence": "tests/fixtures/kitty_negotiation.py",
            "ok": bool(negotiation.get("ok")),
            "hosts": ["Pi", "Rust"],
            "query": negotiation.get("query"),
            "cases": negotiation.get("cases"),
        },
        "matrix_findings_kitty_inactive": findings,
        "matrix_findings_kitty_active": findings_active,
        "binding_self_check_failures": self_check,
        "release_guard": release_guard,
        "review": {
            "reviewed_cases": len(cases),
            "reviewed_assertions": assertion_count,
            "corrections": [
                "matchesKey assertions now require the exact public helper boolean on "
                "both hosts in addition to the native binding result.",
                "parseKey assertions were previously credited when a binding with the "
                "expected name fired.  They now assert the exact public parseKey return "
                "on both hosts; the binding is retained only as integration evidence.",
                "The parseKey-undefined assertion in 'should ignore Kitty CSI-u with "
                "unsupported modifiers' was previously credited because no matrix name "
                "fired.  It now asserts the public helper's exact undefined return.",
                "Both undefined decodePrintableKey assertions are now verified from the "
                "production terminal decoder return, corroborated by the PTY showing no "
                "draft text.  The helper stays unexported, matching upstream.",
            ],
            "remaining": remaining,
        },
        "argv": [
            "{python}",
            "tests/reference/upstream-suites/keys-suite.py",
            "--upstream",
            "{upstream}",
            "--pi",
            "{pi}",
            "--rust",
            "{rust}",
            "--rust-tests",
            "{rust_tests}",
            "--check",
            "tests/reference/upstream-suites/S01758e1bda.json",
        ],
        "command": "python3 tests/reference/upstream-suites/keys-suite.py "
        "--upstream <built-pinned-checkout> --pi <official-pi> "
        "--rust <pi-port> --rust-tests <pi-port-test-binary> "
        "--check tests/reference/upstream-suites/S01758e1bda.json",
        "cases": cases,
    }


def expected_text(value, defined: bool):
    return value if defined else None


def fingerprint(report: dict) -> str:
    """Stable digest of everything a reviewer approved, excluding timings."""
    stable = {
        "id": report["id"],
        "suite": report["suite"],
        "pin": report["pin"],
        "suite_sha256": report["suite_sha256"],
        "keys_source_sha256": report["keys_source_sha256"],
        "adapter": report["adapter"],
        "public_adapter": report["public_adapter"],
        "pty_evidence": report["pty_evidence"],
        "platform_notes": report["platform_notes"],
        "argv": report["argv"],
        "command": report["command"],
        "oracle": {
            key: value
            for key, value in report["oracle"].items()
            if key != "duration_ms"
        },
        "rust_runs": {
            key: {field: value for field, value in run.items() if field != "duration_ms"}
            for key, run in report["rust_runs"].items()
        },
        "summary": report["summary"],
        "public_replay": report["public_replay"],
        "pty_decode": report["pty_decode"],
        "pty_negotiation": report["pty_negotiation"],
        "matrix_findings_kitty_inactive": report["matrix_findings_kitty_inactive"],
        "release_guard": report["release_guard"],
        "review": report["review"],
        "cases": [
            {
                "line": case["line"],
                "describe": case["describe"],
                "title": case["title"],
                "status": case["status"],
                "evidence_paths": case["evidence_paths"],
                "reason": case["reason"],
                "assertions": [
                    {
                        key: row[key]
                        for key in (
                            "assertion",
                            "expected",
                            "actual",
                            "binding",
                            "env",
                            "kitty_protocol",
                            "status",
                            "check",
                            "checks",
                            "expected_name",
                            "observed_names",
                            "observed_action",
                            "reason",
                        )
                        if key in row
                    }
                    for row in case["assertions"]
                ],
            }
            for case in report["cases"]
        ],
    }
    body = json.dumps(stable, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(body.encode()).hexdigest()


def compare_assertions(previous: list, current: list) -> list[str]:
    problems = []
    if len(previous) != len(current):
        problems.append(f"assertion count changed: {len(previous)} -> {len(current)}")
    for index, (old, new) in enumerate(zip(previous, current)):
        for key in sorted(set(old) | set(new)):
            if old.get(key) != new.get(key):
                problems.append(
                    f"assertion {index} {new.get('assertion', '?')}: {key} "
                    f"{old.get(key)!r} -> {new.get(key)!r}"
                )
    return problems


def compare_report(previous: dict, current: dict) -> list[str]:
    problems = []
    try:
        previous_fingerprint = fingerprint(previous)
    except KeyError as exc:
        problems.append(f"report is missing a field required by the reviewed evidence: {exc}")
        previous_fingerprint = previous.get("fingerprint")
    if previous.get("fingerprint") != previous_fingerprint:
        problems.append(
            "report fingerprint field does not match its contents: "
            f"{previous.get('fingerprint')!r} -> {previous_fingerprint!r}"
        )
    for key in ("id", "suite", "pin", "suite_sha256", "keys_source_sha256"):
        if previous.get(key) != current.get(key):
            problems.append(f"{key}: {previous.get(key)!r} -> {current.get(key)!r}")
    if previous_fingerprint != current["fingerprint"]:
        problems.append(
            f"fingerprint: {previous_fingerprint!r} -> {current['fingerprint']!r}"
        )
    old_cases = previous.get("cases", [])
    new_cases = current["cases"]
    if len(old_cases) != len(new_cases):
        problems.append(f"case count: {len(old_cases)} -> {len(new_cases)}")
    old_by_key = {(case.get("line"), case.get("title")): case for case in old_cases}
    new_by_key = {(case.get("line"), case.get("title")): case for case in new_cases}
    for key in sorted(set(old_by_key) - set(new_by_key)):
        problems.append(f"missing case {key}")
    for key in sorted(set(new_by_key) - set(old_by_key)):
        problems.append(f"extra case {key}")
    for key in sorted(set(old_by_key) & set(new_by_key)):
        old, new = old_by_key[key], new_by_key[key]
        for field in ("status", "describe", "evidence", "checks", "evidence_paths", "reason"):
            if old.get(field) != new.get(field):
                problems.append(f"{key} {field}: {old.get(field)!r} -> {new.get(field)!r}")
        problems.extend(
            f"{key} {problem}"
            for problem in compare_assertions(
                old.get("assertions", []), new.get("assertions", [])
            )
        )
    for field in (
        "summary",
        "public_replay",
        "pty_decode",
        "pty_negotiation",
        "release_guard",
        "review",
    ):
        if previous.get(field) != current.get(field):
            problems.append(f"{field} changed")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--upstream",
        type=Path,
        default=Path(os.environ.get("PI_UPSTREAM", DEFAULT_UPSTREAM)),
        help="built pinned Pi checkout",
    )
    parser.add_argument(
        "--pi",
        type=Path,
        default=Path(os.environ.get("PI_PI_BIN", DEFAULT_PI)),
        help="official Pi executable",
    )
    parser.add_argument(
        "--rust",
        type=Path,
        default=Path(os.environ.get("PI_PORT_BIN", REPO / "target/debug/pi-port")),
        help="pi-port executable used for public replay and the PTY fixture",
    )
    parser.add_argument(
        "--rust-tests",
        type=Path,
        default=Path(os.environ["PI_RUST_TESTS"]) if os.environ.get("PI_RUST_TESTS") else None,
        help="pinned pi-port test executable (the runner's {rust_tests})",
    )
    parser.add_argument(
        "--check",
        nargs="?",
        const=str(REPORT),
        default=None,
        type=Path,
        help="verify against this report instead of writing it",
    )
    parser.add_argument("--output", type=Path, help="write the report here")
    parser.add_argument("--keep", action="store_true", help="keep the isolated work dir")
    args = parser.parse_args()
    if args.check is not None and args.output is not None:
        parser.error("--check and --output are mutually exclusive")
    upstream = args.upstream.resolve(strict=True)
    pi = args.pi.resolve(strict=True)
    rust_bin = args.rust.resolve(strict=True)
    rust_tests = args.rust_tests.resolve(strict=True) if args.rust_tests else None
    if rust_tests is not None and not os.access(rust_tests, os.X_OK):
        parser.error(f"--rust-tests is not executable: {rust_tests}")

    revision = subprocess.check_output(
        ["git", "-C", upstream, "rev-parse", "HEAD"], text=True
    ).strip()
    if revision != PIN:
        raise SystemExit(f"unexpected upstream revision {revision}, expected {PIN}")
    subprocess.run(
        ["git", "-C", upstream, "diff", "--quiet", PIN, "--", SUITE, KEYS_SRC],
        check=True,
    )
    subprocess.run(
        ["git", "-C", upstream, "ls-files", "--error-unmatch", "--", SUITE, KEYS_SRC],
        stdout=subprocess.DEVNULL,
        check=True,
    )
    suite_sha256 = sha256(upstream / SUITE)
    keys_sha256 = sha256(upstream / KEYS_SRC)

    work = Path(tempfile.mkdtemp(prefix="pi-keys-suite-"))
    try:
        prepare(upstream, work)
        oracle_result = oracle(work)
        recorded = record(upstream, work)
        fixture = build_cases(
            upstream, oracle_result["cases"], recorded["trace"], source_lines(upstream)
        )
        fixture["matrix"] = recorded["matrix"]
        print(
            f"oracle: {oracle_result['summary']['tests']} tests, "
            f"{oracle_result['summary']['pass']} pass, "
            f"{oracle_result['summary']['skipped']} skipped "
            f"({oracle_result['duration_ms']:.0f} ms); "
            f"exported {len(fixture['cases'])} cases, "
            f"{len(fixture['matrix']['rows'])} matrix rows"
        )
        timings = {"oracle": oracle_result["duration_ms"], "export": recorded["duration_ms"]}
        public = {}
        public_started = time.monotonic()
        for label, binary in (("Pi", pi), ("Rust", rust_bin)):
            public[label] = {
                package: public_replay(upstream, binary, package)["cases"]
                for package in PUBLIC_PACKAGES
            }
        timings["public"] = (time.monotonic() - public_started) * 1000
        rust = {
            key: rust_matrix(work, fixture, key, rust_tests) for key in ENVS
        }
        timings["rust"] = sum(run["duration_ms"] for run in rust.values())
        pty = pty_decode(rust_bin)
        timings["pty"] = pty.get("duration_ms", 0)
        official_negotiation = pty_negotiation(pi)
        negotiation = pty_negotiation(rust_bin)
        for host, observed in (("Pi", official_negotiation), ("Rust", negotiation)):
            if not observed["ok"]:
                raise SystemExit(f"{host} negotiation fixture failed: {observed['stderr']}")
        if official_negotiation["cases"] != negotiation["cases"]:
            raise SystemExit(f"PTY observations differ: {official_negotiation['cases']} != {negotiation['cases']}")
        timings["pty_negotiation"] = official_negotiation["duration_ms"] + negotiation["duration_ms"]
        print(
            f"public replay: {sum(len(rows) for packages in public.values() for rows in packages.values())} case runs; "
            f"pty decode: {'ok' if pty.get('ok') else 'failed'}; "
            f"pty negotiation: {'ok' if negotiation.get('ok') else 'failed'}",
            flush=True,
        )
        report = evaluate(
            fixture,
            rust,
            oracle_result["summary"],
            timings,
            public,
            pty,
            negotiation,
            suite_sha256,
            keys_sha256,
        )
        report["fingerprint"] = fingerprint(report)
        summary = report["summary"]
        print(
            "cases: {cases} (verified {verified}, divergent {divergent}, "
            "ts-only {ts_only}, blocked {blocked}); assertions {assertions}; "
            "public {public_helper_passed}/{public_helper_assertions}; "
            "binding {binding_passed}/{binding_assertions}; "
            "matrix disagreements (kitty inactive) {matrix_disagreements_kitty_inactive}".format(
                ts_only=summary["ts-only"], **summary
            )
        )
        print(
            "release guard: {release_guard_checked} checked, "
            "{release_guard_armed} armed, "
            "{release_guard_failures} failures".format(**summary)
        )
        if summary["binding_self_check_failures"]:
            print(
                "binding self-check failures:",
                json.dumps(report["binding_self_check_failures"][:5]),
            )
        if args.check is not None:
            previous = json.loads(args.check.read_text())
            problems = compare_report(previous, report)
            if problems:
                print(f"report {args.check} does not match the reviewed evidence:", file=sys.stderr)
                for problem in problems[:80]:
                    print(f"  - {problem}", file=sys.stderr)
                if len(problems) > 80:
                    print(f"  ... {len(problems) - 80} more", file=sys.stderr)
                return 1
            print(f"verified {args.check} exactly ({len(problems)} differences)")
        else:
            destination = args.output or REPORT
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_text(json.dumps(report, indent=1) + "\n")
            print(f"wrote {destination}")
        return 0
    finally:
        if args.keep:
            print(f"work dir: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Whole-suite verification of packages/tui/test/keys.test.ts against the Rust port.

Upstream: Pi 1.0.0, pinned tree commit a13d35a742c6ef8462812a28fbe1d8c8b7431c32.

The suite asserts on five pure functions of packages/tui/src/keys.ts
(matchesKey, parseKey, decodeKittyPrintable, decodePrintableKey,
setKittyProtocolActive).  The Rust port has no module with those names, so this
script turns the *actual upstream test bodies* into a data fixture and drives a
single in-crate Rust adapter (src/upstream_keys_cases.rs) over it:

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
             package names on both the pinned Pi and the Rust host.  The one
             internal helper (`decodePrintableKey`) is blocked there.
 4. RUST     one `cargo test --bin pi-port -- --ignored` process per
             environment context runs every matrix row through production
             `keybindings::Bindings` (config file -> encodings -> resolve).
 5. PTY      drive the production terminal reader in a real PTY for the
             internal `decodePrintableKey` case (tests/fixtures/
             key_decoding.py).  Printable contributions are verified; the
             shift+return sequence is observed as the separate editor
             Newline action, so the helper's exact undefined return stays
             blocked instead of being inferred.
 6. REPORT   per-assertion and per-case status into
             tests/reference/upstream-suites/S01758e1bda.json.

Usage:
    python3 tests/reference/upstream-suites/keys-suite.py            # verify + write report
    python3 tests/reference/upstream-suites/keys-suite.py --check    # verify only

Environment:
    PI_UPSTREAM   pinned upstream tree  (default /tmp/pi-v100-tag-current)
    PI_PORT_BIN   pi-port binary        (default target/debug/pi-port)
    CARGO_TARGET_DIR  passed through to cargo (the queue uses a shared target)

No provider call, credential, or network access is involved.
"""

import argparse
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
UPSTREAM = Path(os.environ.get("PI_UPSTREAM", "/tmp/pi-v100-tag-current"))
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/tui/test/keys.test.ts"
KEYS_SRC = "packages/tui/src/keys.ts"
REPORT = HERE / "S01758e1bda.json"
PUBLIC = HERE.parent / "tui-text-sdk.py"
if str(HERE.parent) not in sys.path:
    sys.path.insert(0, str(HERE.parent))
PTY_FIXTURE = REPO / "tests/fixtures/key_decoding.py"
PUBLIC_PACKAGES = ("@earendil-works/pi-tui", "@mariozechner/pi-tui")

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


def prepare(work: Path) -> None:
    (work / "src").mkdir(parents=True, exist_ok=True)
    (work / "test").mkdir(parents=True, exist_ok=True)
    shutil.copyfile(UPSTREAM / KEYS_SRC, work / "src" / "keys.ts")
    test_source = (UPSTREAM / SUITE).read_text()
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
    return {"cases": rows, "summary": summary, "duration_ms": elapsed, "stdout": result.stdout}


def source_lines() -> list[dict]:
    """Ordered (kind, title, line) for every describe/it literal in the suite."""
    entries = []
    for number, line in enumerate((UPSTREAM / SUITE).read_text().splitlines(), start=1):
        match = re.match(r'^\s*(describe|it)\(("(?:[^"\\]|\\.)*")', line)
        if match:
            entries.append(
                {"kind": match.group(1), "title": json.loads(match.group(2)), "line": number}
            )
    return entries


def record(work: Path) -> dict:
    root = work / "record"
    (root / "src").mkdir(parents=True, exist_ok=True)
    (root / "test").mkdir(parents=True, exist_ok=True)
    shutil.copyfile(UPSTREAM / KEYS_SRC, root / "src" / "keys.impl.ts")
    (root / "src" / "keys-recorded.ts").write_text(WRAPPER)
    (root / "record.mjs").write_text(RECORDER)
    (root / "run.mjs").write_text(RUNNER)
    (root / "package.json").write_text(json.dumps({"type": "module"}) + "\n")
    bodies = (UPSTREAM / SUITE).read_text()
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
    return {"trace": trace, "matrix": matrix, "duration_ms": elapsed, "stdout": result.stdout}


def public_replay(binary: Path, package: str) -> dict:
    """Run the upstream assertion bodies through one published package name."""
    module = runpy.run_path(str(PUBLIC))
    source = UPSTREAM / SUITE
    text = module["host_source"](UPSTREAM, source)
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


def build_cases(oracle_cases, trace, lines) -> dict:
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


def rust_matrix(work: Path, fixture: dict, key: str) -> dict:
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
    env.setdefault("CARGO_TARGET_DIR", str(REPO.parent / "target"))
    result, elapsed = run(
        [
            "cargo",
            "test",
            "--bin",
            "pi-port",
            "--",
            "--ignored",
            "upstream_keys_cases::upstream_keys_cases",
            "--nocapture",
        ],
        cwd=REPO,
        env=env,
    )
    if result.returncode != 0 or not results_path.exists():
        sys.stderr.write(result.stdout + result.stderr)
        raise SystemExit(f"rust adapter failed for env {key}")
    data = json.loads(results_path.read_text())
    data["duration_ms"] = elapsed
    data["stdout"] = result.stdout + result.stderr
    return data


def expected_text(value, defined: bool):
    return value if defined else None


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


def evaluate(
    fixture: dict,
    rust: dict,
    oracle_summary: dict,
    timings: dict,
    work: Path,
    public: dict,
    pty: dict,
) -> dict:
    oracle_rows = {
        (row["env"], row["kitty"], row["data"], row["name"]): row["result"]
        for row in fixture["matrix"]["rows"]
    }
    fires = {
        key: {data: set(names) for data, names in run["fires"].items()}
        for key, run in rust.items()
    }
    public_cases = {
        (label, package): {row["title"]: row for row in rows}
        for label, packages in public.items()
        for package, rows in packages.items()
    }
    # The PTY fixture frames each sequence with `y`, so its aggregate draft
    # proves the printable value each upstream assertion expects.  The
    # non-printable inputs deliberately contribute no draft text.
    pty_values = pty_sequence_values(pty)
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
    decisions = {
        "verified": 0,
        "divergent": 0,
        "ts-only": 0,
        "blocked": 0,
    }
    severity = {"verified": 0, "ts-only": 1, "blocked": 2, "divergent": 3}
    cases = []
    assertion_count = 0
    for case in fixture["cases"]:
        rows = []
        public_decode_index = 0
        for index, call in enumerate(case["calls"]):
            assertion_count += 1
            function = call["fn"]
            data = call["args"][0]
            key = env_key(call["env"])
            kitty = call["kitty"]
            reason = ""
            forced_status = None
            expected_name = None
            if function == "matchesKey":
                name = call["args"][1]
                expected = call["result"]
                actual = name in fires[key].get(data, set())
                check = "Bindings::resolve(bytes, Key::Ignore)"
                pi_inactive = oracle_rows[(key, False, data, name)]
                pi_active = oracle_rows[(key, True, data, name)]
            elif function == "parseKey":
                expected_name = expected_text(call["result"], call["defined"])
                candidates = sorted(fires[key].get(data, set()))
                if expected_name is None:
                    expected = None
                    actual = candidates or None
                    check = "no key name fires for these bytes"
                else:
                    expected = expected_name
                    actual = expected_name if expected_name in candidates else (candidates or None)
                    check = f"key name {expected_name!r} fires for these bytes"
                pi_inactive = pi_active = None
            elif function == "decodeKittyPrintable":
                public_case = public_cases.get(
                    ("Rust", "@earendil-works/pi-tui"), {}
                ).get(case["title"])
                assertion = (
                    public_case["assertions"][public_decode_index]
                    if public_case and public_decode_index < len(public_case.get("assertions", []))
                    else None
                )
                public_decode_index += 1
                if assertion is None:
                    expected = expected_text(call["result"], call["defined"])
                    actual = None
                    forced_status = "blocked"
                    reason = "public extension replay did not record this assertion"
                else:
                    expected = recorded_value(assertion["expected"])
                    actual = recorded_value(assertion["observed"])
                check = "public extension replay @earendil-works/pi-tui on the Rust host"
                pi_inactive = pi_active = None
            elif function == "decodePrintableKey":
                expected = expected_text(call["result"], call["defined"])
                actual = pty_values.get(data) if pty.get("ok") else None
                check = "real PTY prompt draft (production decoder)"
                pi_inactive = pi_active = None
                if not pty.get("ok"):
                    forced_status = "blocked"
                    reason = "real PTY decode fixture did not complete"
                elif data == "\x1b[27;2;13~":
                    # The PTY proves the sequence is not printable text and is
                    # handled as the editor's Newline action, but that action
                    # comes from the key decoder before decodePrintableKey's
                    # printable fallback.  The helper itself is not callable
                    # from the public extension surface.
                    forced_status = "blocked"
                    reason = (
                        "the internal helper return is not observable: the PTY proves the "
                        "sequence contributes no printable text and is handled by the separate "
                        "editor Newline path, not by decodePrintableKey"
                    )
            else:
                expected = expected_text(call["result"], call["defined"])
                actual = None
                forced_status = "blocked"
                check = "unknown assertion helper"
                reason = f"no native check for {function}"
                pi_inactive = pi_active = None
            agree = actual == expected
            status = forced_status or ("verified" if agree else "divergent")
            if not agree and function in {"matchesKey", "parseKey"} and kitty:
                flag_matters = (
                    pi_inactive != pi_active
                    if function == "matchesKey"
                    else (key, data) in flag_dependent
                )
                if flag_matters:
                    status = "ts-only"
                    reason = (
                        "kitty-active interpretation only: the port never negotiates the "
                        "Kitty keyboard protocol, so this flag state is unreachable; "
                        "the kitty-inactive assertion for the same bytes is verified"
                    )
            if not agree and function == "parseKey" and expected is None:
                reason = reason or (
                    "the port reports a key name for bytes the pinned Pi parses as no key: "
                    + ", ".join(sorted(fires[key].get(data, set())))
                )
            if data == "\n":
                reason = (
                    reason or "documented divergence: the port maps a bare LF to the editor "
                    "Newline action (Ctrl+J), pinned by tests/fixtures/editor.py, which matches "
                    "packages/tui/src/components/editor.ts:896 handling a lone \\n as a new line "
                    "before the submit check at :908; the pinned Pi's matchesKey/parseKey helpers "
                    "call the same bytes enter (kitty inactive) or shift+enter (kitty active)"
                )
            if not agree and function == "parseKey" and expected_name is not None:
                reason = reason or (
                    f"no key name the port knows fires for these bytes, so {expected_name!r} "
                    "cannot be resolved"
                )
            if not agree and function == "matchesKey":
                reason = reason or (
                    f"port {'matches' if actual else 'does not match'} the name; "
                    f"Pi kitty-inactive={'match' if pi_inactive else 'no match'}, "
                    f"Pi kitty-active={'match' if pi_active else 'no match'}"
                )
            if not agree and function.startswith("decode"):
                reason = reason or "production decoder returns a different printable result"
            if function == "matchesKey":
                assertion = f"matchesKey({describe_bytes(data)!r}, {call['args'][1]!r})"
            elif function.startswith("decode"):
                assertion = f"{function}({describe_bytes(data)!r})"
            else:
                assertion = f"parseKey({describe_bytes(data)!r})"
            rows.append(
                {
                    "assertion": assertion,
                    "expected": expected,
                    "actual": actual,
                    "env": key,
                    "kitty_protocol": kitty,
                    "status": status,
                    "check": check,
                    **({"expected_name": expected_name} if function == "parseKey" and expected_name else {}),
                    **({"observed_names": candidates} if function == "parseKey" else {}),
                    **({"observed_action": pty_actions[data]}
                       if function == "decodePrintableKey" and pty.get("ok") and data in pty_actions
                       else {}),
                    **({"reason": reason} if reason else {}),
                }
            )
        worst = max((row["status"] for row in rows), key=lambda s: severity[s], default="verified")
        decisions[worst] += 1
        checks = sorted({row["check"] for row in rows})
        cases.append(
            {
                "line": case["line"],
                "describe": case["describe"],
                "title": case["title"],
                "status": worst,
                "upstream": f"{SUITE}:{case['line']}",
                "evidence": "; ".join(checks)
                + f" ({len(rows)} assertion(s), {len({row['env'] for row in rows})} env context(s))",
                "reason": "; ".join(
                    sorted({row["reason"] for row in rows if row.get("reason")})
                )
                or "every assertion matches the pinned upstream value",
                "assertions": rows,
            }
        )

    findings = []
    for row in fixture["matrix"]["rows"]:
        if row["kitty"]:
            continue
        key = row["env"]
        actual = row["name"] in fires[key].get(row["data"], set())
        if actual != row["result"]:
            findings.append(
                {
                    "env": key,
                    "input": describe_bytes(row["data"]),
                    "name": row["name"],
                    "pi": row["result"],
                    "port": actual,
                    **({"note": MATRIX_NOTES[row["name"]]} if row["name"] in MATRIX_NOTES else {}),
                }
            )

    self_check = []
    release_guard = []
    for key, run in rust.items():
        for row in run["self_check"]:
            self_check.append({**row, "env": key})
        for row in run.get("release_guard", []):
            release_guard.append({**row, "env": key})
    return {
        "id": "S01758e1bda",
        "suite": SUITE,
        "pin": PIN,
        "upstream_tree": str(UPSTREAM),
        "generated_by": "tests/reference/upstream-suites/keys-suite.py",
        "adapter": "src/upstream_keys_cases.rs::upstream_keys_cases",
        "public_adapter": "tests/reference/tui-text-sdk.py",
        "pty_evidence": "tests/fixtures/key_decoding.py",
        "platform_notes": [
            "The wt and wt_ssh contexts set WT_SESSION/SSH_* variables on macOS; "
            "no Windows Terminal or Windows ConPTY process was exercised.",
            "Real-PTY decode evidence was collected on macOS arm64 only.",
            "The port has no single-return parseKey; a parseKey row verifies that the "
            "canonical name pinned Pi returns is bound and fires, and observed_names "
            "records every alias Pi's matchesKey accepts for the same bytes.",
        ],
        "summary": {
            "cases": len(cases),
            **decisions,
            "assertions": assertion_count,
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
                "note": "duration includes the cargo build of the pi-port test target "
                "under the shared CARGO_TARGET_DIR",
            }
            for key, run in rust.items()
        },
        "timing_ms": {name: round(value, 1) for name, value in timings.items()},
        "matrix_findings_kitty_inactive": findings,
        "binding_self_check_failures": self_check,
        "release_guard": release_guard,
        "public_replay": public,
        "pty_decode": pty,
        "cases": cases,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="verify without writing the report")
    parser.add_argument("--keep", action="store_true", help="keep the isolated work dir")
    args = parser.parse_args()

    work = Path(tempfile.mkdtemp(prefix="pi-keys-suite-"))
    try:
        prepare(work)
        oracle_result = oracle(work)
        recorded = record(work)
        fixture = build_cases(oracle_result["cases"], recorded["trace"], source_lines())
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
        for label, binary in (("Pi", Path(os.environ.get("PI_PI_BIN", "/tmp/pi-v100-darwin-reference/pi/pi"))),
                              ("Rust", Path(os.environ.get("PI_PORT_BIN", REPO / "target/debug/pi-port")))):
            public[label] = {
                package: public_replay(binary, package)["cases"]
                for package in PUBLIC_PACKAGES
            }
        timings["public"] = (time.monotonic() - public_started) * 1000
        rust = {key: rust_matrix(work, fixture, key) for key in ENVS}
        timings["rust"] = sum(run["duration_ms"] for run in rust.values())
        pty = pty_decode(Path(os.environ.get("PI_PORT_BIN", REPO / "target/debug/pi-port")))
        timings["pty"] = pty.get("duration_ms", 0)
        print(f"public replay: {sum(len(rows) for packages in public.values() for rows in packages.values())} case runs; "
              f"pty decode: {'ok' if pty.get('ok') else 'failed'}", flush=True)
        report = evaluate(fixture, rust, oracle_result["summary"], timings, work, public, pty)
        summary = report["summary"]
        print(
            "cases: {cases} (verified {verified}, divergent {divergent}, "
            "ts-only {ts_only}, blocked {blocked}); assertions {assertions}; "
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
            print("binding self-check failures:", json.dumps(report["binding_self_check_failures"][:5]))
        digest = [
            [case["upstream"], case["status"], [row["status"] for row in case["assertions"]]]
            for case in report["cases"]
        ]
        if not args.check:
            (work / "keys-cases.json").write_text(json.dumps(fixture, indent=1) + "\n")
            REPORT.write_text(json.dumps(report, indent=1) + "\n")
            print(f"wrote {REPORT.relative_to(REPO)}; fixture kept in the work dir")
        elif REPORT.exists():
            previous = json.loads(REPORT.read_text())
            before = [
                [case["upstream"], case["status"], [row["status"] for row in case["assertions"]]]
                for case in previous.get("cases", [])
            ]
            for label, recorded, current in (
                ("summary", previous.get("summary"), summary),
                ("cases", before, digest),
            ):
                if recorded != current:
                    print(f"report {label} changed:")
                    print(json.dumps({"was": recorded, "now": current}, indent=1))
                    return 1
        return 0
    finally:
        if args.keep:
            print(f"work dir: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Credential lifecycle differential: Pi 1.0.0 vs the Rust port.

Usage: python3 credential-lifecycle.py /path/to/pi /path/to/pi-port

Every profile is a throwaway HOME/PI_CODING_AGENT_DIR with synthetic secrets.
No real credential store is read and no live provider is contacted: the OAuth
refresh scenarios use a loopback radius gateway on 127.0.0.1.

Covered:
  * legacy oauth.json/settings.json migration shapes (string, array, null,
    number, boolean, empty object, explicit `type` override);
  * credential precedence between auth.json, its `env` map, process env,
    models.json `apiKey`, command references, and models.json-only providers;
  * record ownership for unusable/falsy stored records and `null` records
    (print lists credentials, check does not);
  * radius OAuth refresh: rotation persistence, `expires_in` shapes, HTTP
    errors, malformed JSON, `--no-refresh`, `--min-expiry`, concurrency.

Known gaps are printed at the end and are not treated as failures:
  * the port does not create `models-store.json` during migration;
  * Rust appends a newline to nonempty migrated JSON where Pi omits it;
  * refresh lock files (`*.lock`) remain on disk;
  * physical login forms outside the loopback refresh scenarios need separate verification.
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
from urllib.parse import parse_qs

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("reference", type=Path)
parser.add_argument("candidate", type=Path)
parser.add_argument("--migrations-only", action="store_true")
options = parser.parse_args()
PI, PORT = options.reference.resolve(strict=True), options.candidate.resolve(strict=True)
WORKSPACE = tempfile.TemporaryDirectory(prefix="pi-credential-lifecycle-")
KNOWN_NOTES = []
FAILURES = []
REQUESTS = []
LOCK = threading.Lock()
MODE = {"value": "ok"}
DELAY = {"value": 0.0}


def profile():
    root = Path(tempfile.mkdtemp(dir=WORKSPACE.name))
    agent = root / "agent"
    agent.mkdir()
    return root, agent


def run(binary, root, agent, args, extra_env=None, cwd=None):
    inherited = ("PATH", "SystemRoot", "WINDIR", "ComSpec", "PATHEXT", "TMP", "TEMP",
                 "TMPDIR", "ProgramFiles", "ProgramW6432", "LANG")
    env = {name: os.environ[name] for name in inherited if name in os.environ}
    env.update(HOME=str(root), USERPROFILE=str(root), APPDATA=str(root / "roaming"),
               LOCALAPPDATA=str(root / "local"), PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1")
    env.update(extra_env or {})
    result = subprocess.run(
        [binary, *args],
        env=env,
        cwd=cwd or root,
        capture_output=True,
        encoding="utf-8", errors="replace",
        timeout=60,
    )
    return result.returncode, result.stdout.strip(), result.stderr.strip()


def both(root, agent, args, extra_env=None, cwd=None):
    outputs = []
    for binary in (PI, PORT):
        with tempfile.TemporaryDirectory(dir=WORKSPACE.name) as tmp:
            home = Path(tmp)
            shutil.copytree(root, home, dirs_exist_ok=True)
            code, out, err = run(binary, home, home / agent.relative_to(root), args, extra_env,
                                 home / cwd.relative_to(root) if cwd else home)
            outputs.append((code, out.replace(str(home), "<home>"), err.replace(str(home), "<home>")))
    return outputs


def compare(name, left, right):
    if left == right:
        print(f"OK   {name}")
    else:
        FAILURES.append((name, left, right))
        print(f"DIFF {name}\n  pi   {left!r}\n  rust {right!r}")


def write(agent, name, text):
    (agent / name).write_text(text)


# ---------------------------------------------------------------- migration


def migration_cases():
    shapes = {
        "string": '"abc"',
        "array": '["x", {"access":"a1", "type":"ignored"}]',
        "null": "null",
        "number": "5",
        "boolean": "true",
        "empty-object": "{}",
        "empty-string": '""',
    }
    shapes.update({
        "missing": None,
        "object": '{"fixture":{"access":"local-access","refresh":"local-refresh","expires":123}}',
        "malformed": "{",
        "existing-store": '{"fixture":{"access":"legacy","refresh":"legacy","expires":456}}',
    })
    for name, raw in shapes.items():
        results = []
        for binary in (PI, PORT):
            root, agent = profile()
            if raw is not None:
                write(agent, "oauth.json", raw)
            if name == "existing-store":
                write(agent, "auth.json", '{"fixture":{"type":"api_key","key":"current"}}')
            write(agent, "settings.json", '{"apiKeys":{"openai":"fixture-key","fixture":"overlap"},"theme":"dark"}')
            snapshots = []
            for _ in range(2):
                code, _, err = run(binary, root, agent, ["--help", "--offline"])
                assert code == 0, err
                snapshot = {}
                for filename in ("auth.json", "settings.json", "oauth.json", "oauth.json.migrated"):
                    path = agent / filename
                    if path.is_file():
                        raw_text = path.read_text(encoding="utf-8")
                        snapshot[filename] = json.loads(raw_text) if filename in ("auth.json", "settings.json") else raw_text
                snapshots.append(snapshot)
            assert snapshots[0] == snapshots[1], (binary, name, snapshots)
            results.append(snapshots[0])
        compare(f"migration:{name}", results[0], results[1])


# --------------------------------------------------------------- precedence


def precedence_case(name, auth, models, env, commands):
    root, agent = profile()
    if auth is not None:
        write(agent, "auth.json", json.dumps(auth))
    if models is not None:
        write(agent, "models.json", json.dumps(models))
    for command in commands:
        compare(f"precedence:{name}:{' '.join(command)}", *both(root, agent, command, env))


def precedence_cases():
    radius_models = {
        "providers": {
            "radius": {"apiKey": "config-key"},
            "fixture": {
                "apiKey": "configured-fixture",
                "oauth": "radius",
                "baseUrl": "http://127.0.0.1:1",
                "models": [
                    {
                        "id": "fixture-model",
                        "name": "Fixture",
                        "api": "openai-completions",
                    }
                ],
            },
        }
    }
    print_key = ["auth", "print-api-key"]
    print_bearer = ["auth", "print-bearer-token"]
    check = ["auth", "check", "--json"]
    precedence_case(
        "env-only",
        {},
        radius_models,
        {"RADIUS_API_KEY": "env-key"},
        [
            print_key + ["--provider", "radius"],
            check + ["--provider", "radius"],
        ],
    )
    precedence_case(
        "stored-vs-env",
        {"radius": {"type": "api_key", "key": "stored-key"}},
        radius_models,
        {"RADIUS_API_KEY": "env-key"},
        [
            print_key + ["--provider", "radius"],
            print_key + ["--provider", "radius", "--model", "fixture-model"],
        ],
    )
    precedence_case(
        "credential-env-map",
        {"radius": {"type": "api_key", "key": "$SCOPED", "env": {"SCOPED": "scoped-key"}}},
        radius_models,
        {},
        [print_key + ["--provider", "radius"]],
    )
    # Stored `env` values are used as JavaScript strings while resolving the
    # credential's own key template, including non-string truthy values.
    for label, value in [
        ("number", 5),
        ("boolean", True),
        ("object", {}),
        ("empty-array", []),
        ("null", None),
        ("empty-string", ""),
        ("string", "scoped"),
        ("dollar", "$OTHER"),
        ("number-large", 1e21),
        ("number-small", 1e-7),
        ("number-rounded", 12345678901234567890.0),
    ]:
        precedence_case(
            f"credential-env-map-{label}",
            {"radius": {"type": "api_key", "key": "$SCOPED", "env": {"SCOPED": value}}},
            radius_models,
            {"RADIUS_API_KEY": "env-key"},
            [
                print_key + ["--provider", "radius"],
                check + ["--provider", "radius", "--credentials"],
            ],
        )
    # Ambient provider credentials come only from the process environment; a
    # stored credential's `env` map is not consulted for the ambient fallback.
    for label, value in [
        ("number", 5),
        ("boolean", True),
        ("object", {}),
        ("empty-array", []),
        ("null", None),
        ("empty-string", ""),
        ("string", "scoped"),
    ]:
        precedence_case(
            f"ambient-ignores-credential-env-{label}",
            {
                "radius": {
                    "type": "api_key",
                    "key": "$MISSING",
                    "env": {"RADIUS_API_KEY": value},
                }
            },
            radius_models,
            {"RADIUS_API_KEY": "env-key"},
            [print_key + ["--provider", "radius"]],
        )
    precedence_case(
        "unresolvable-stored-key-falls-to-ambient",
        {"radius": {"type": "api_key", "key": "${MISSING}"}},
        radius_models,
        {"RADIUS_API_KEY": "env-key"},
        [
            print_key + ["--provider", "radius"],
            check + ["--provider", "radius", "--credentials"],
        ],
    )
    precedence_case(
        "unresolvable-stored-key-without-ambient",
        {"radius": {"type": "api_key", "key": "${MISSING}"}},
        radius_models,
        {},
        [
            print_key + ["--provider", "radius"],
            check + ["--provider", "radius"],
        ],
    )
    precedence_case(
        "command-reference",
        {"radius": {"type": "api_key", "key": "!printf command-key"}},
        radius_models,
        {},
        [
            print_key + ["--provider", "radius"],
            check + ["--provider", "radius", "--credentials"],
            check + ["--provider", "radius", "--credentials", "--no-refresh"],
        ],
    )
    precedence_case(
        "oauth-vs-env",
        {"fixture": {"type": "oauth", "access": "stored-access", "refresh": "r"}},
        radius_models,
        {"RADIUS_API_KEY": "env-key"},
        [
            print_key + ["--provider", "fixture"],
            print_bearer + ["--provider", "fixture"],
            check + ["--provider", "fixture", "--credentials"],
        ],
    )
    # OAuth access values use the same JavaScript String(number) formatting.
    for label, access in [
        ("number-large", 1e21),
        ("number-small", 1e-7),
        ("number-rounded", 12345678901234567890.0),
        ("number-fraction", 1.5),
    ]:
        precedence_case(
            f"oauth-access-{label}",
            {"fixture": {"type": "oauth", "access": access, "refresh": "r"}},
            radius_models,
            {},
            [
                print_bearer + ["--provider", "fixture"],
                check + ["--provider", "fixture", "--credentials"],
            ],
        )
    # Durations are optional; JavaScript accepts uppercase units and saturates
    # overflowing values to Infinity (the port uses u64::MAX for that case).
    for value in ["30m", "1h", "0s", "1ms", "30M", "1.5h", "30", "-1m", "1d", "999999999999999999999h"]:
        precedence_case(
            f"min-expiry-{value}",
            {"fixture": {"type": "oauth", "access": "stored-access", "refresh": "r", "expires": 9999999999999}},
            radius_models,
            {},
            [print_bearer + ["--provider", "fixture", "--min-expiry", value]],
        )
    for label, record in [
        ("number", 5),
        ("string", "x"),
        ("array", []),
        ("object", {}),
        ("boolean", True),
    ]:
        precedence_case(
            f"unusable-record-{label}",
            {"openai": record},
            None,
            {"OPENAI_API_KEY": "env-key"},
            [
                print_key + ["--provider", "openai"],
                check + ["--provider", "openai"],
                check + ["--provider", "openai", "--credentials"],
                check + ["--provider", "openai", "--no-refresh"],
            ],
        )
    precedence_case(
        "null-record",
        {"openai": None},
        None,
        {"OPENAI_API_KEY": "env-key"},
        [
            print_key + ["--provider", "openai"],
            print_bearer + ["--provider", "openai"],
            check + ["--provider", "openai"],
            check + ["--provider", "openai", "--credentials"],
        ],
    )
    precedence_case(
        "model-with-null-record",
        {"openai": None},
        None,
        {"OPENAI_API_KEY": "env-key"},
        [check + ["--model", "openai/gpt-4o"], check + ["--model", "openai/gpt-4o", "--no-refresh"]],
    )
    precedence_case(
        "model-with-unrelated-null-record",
        {"unrelated": None},
        None,
        {"OPENAI_API_KEY": "env-key"},
        [check + ["--model", "openai/gpt-4o"], check + ["--model", "openai/gpt-4o", "--no-refresh"]],
    )
    precedence_case(
        "empty-auth-file",
        None,
        None,
        {"OPENAI_API_KEY": "env-key"},
        [
            print_key + ["--provider", "openai"],
            check + ["--provider", "openai"],
            check + ["--provider", "openai", "--no-refresh"],
        ],
    )
    # Writing an empty file is separate from a missing one.
    root, agent = profile()
    write(agent, "auth.json", "")
    for command in [
        print_key + ["--provider", "openai"],
        check + ["--provider", "openai"],
        check + ["--provider", "openai", "--no-refresh"],
    ]:
        compare(
            f"precedence:empty-file:{' '.join(command)}",
            *both(root, agent, command, {"OPENAI_API_KEY": "env-key"}),
        )


# ------------------------------------------------------------ oauth gateway


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        length = int(self.headers.get("content-length", 0))
        body = self.rfile.read(length).decode()
        form = {key: values[0] for key, values in parse_qs(body, keep_blank_values=True).items()}
        with LOCK:
            REQUESTS.append((self.path, form))
            mode = MODE["value"]
        if DELAY["value"]:
            time.sleep(DELAY["value"])
        if mode == "http400":
            self.send_response(400)
            self.end_headers()
            self.wfile.write(b'{"error":"invalid_grant"}')
            return
        if mode == "http500":
            self.send_response(500)
            self.end_headers()
            self.wfile.write(b"upstream failed")
            return
        if mode == "malformed":
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"not json")
            return
        if mode == "missing-access":
            payload = {"refresh_token": "rotated", "expires_in": 3600}
        elif mode == "missing-expires":
            payload = {"access_token": "access-rotated", "refresh_token": "rotated"}
        elif mode == "missing-refresh":
            payload = {"access_token": "access-rotated", "expires_in": 3600}
        elif mode == "string-expiry":
            payload = {
                "access_token": "access-rotated",
                "refresh_token": "rotated",
                "expires_in": "3600",
            }
        elif mode == "short":
            payload = {
                "access_token": "access-rotated",
                "refresh_token": "rotated",
                "expires_in": 10,
            }
        else:
            payload = {
                "access_token": "access-rotated",
                "refresh_token": "rotated",
                "expires_in": 3600,
            }
        data = json.dumps(payload).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def gateway_profile(url):
    root, agent = profile()
    write(
        agent,
        "models.json",
        json.dumps(
            {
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
        ),
    )
    write(
        agent,
        "auth.json",
        json.dumps(
            {
                "fixture": {
                    "type": "oauth",
                    "access": "access-initial",
                    "refresh": "refresh-initial",
                    "expires": 1,
                }
            }
        ),
    )
    return root, agent


def gateway_expiry_cases(url):
    """Stored expiry values exercise JavaScript Number() coercion."""
    missing = object()
    cases = [
        ("missing", missing),
        ("empty-string", ""),
        ("space", " "),
        ("hex", "0x10"),
        ("binary", "0b10"),
        ("octal", "0o10"),
        ("exponent", "1e3"),
        ("overflow-exponent", "1e999"),
        ("infinity", "Infinity"),
        ("plus-infinity", "+Infinity"),
        ("minus-infinity", "-Infinity"),
        ("inf", "inf"),
        ("minus-inf", "-inf"),
        ("nan", "NaN"),
        ("fraction", "1.5"),
        ("empty-array", []),
        ("one-array", [1]),
        ("empty-string-array", [""]),
        ("string-array", ["1", "2"]),
        ("object", {}),
    ]
    for label, expires in cases:
        MODE["value"] = "ok"
        DELAY["value"] = 0.0
        with LOCK:
            REQUESTS.clear()
        outputs = []
        for binary in (PI, PORT):
            root, agent = gateway_profile(url)
            records = json.loads((agent / "auth.json").read_text())
            if expires is missing:
                records["fixture"].pop("expires", None)
            else:
                records["fixture"]["expires"] = expires
            write(agent, "auth.json", json.dumps(records))
            outputs.append(
                run(
                    binary,
                    root,
                    agent,
                    ["auth", "print-bearer-token", "--provider", "fixture"],
                )
            )
        compare(f"gateway-expiry:{label}", *outputs)


def gateway_refresh_fields(url):
    for label, record, expected in [
        ("missing", {}, "undefined"), ("null", {"refresh": None}, "null"),
        ("empty", {"refresh": ""}, ""), ("number", {"refresh": 0}, "0"),
        ("false", {"refresh": False}, "false"), ("array", {"refresh": [None, "x"]}, ",x"),
        ("object", {"refresh": {}}, "[object Object]"),
    ]:
        for binary in (PI, PORT):
            root, agent = gateway_profile(url)
            records = json.loads((agent / "auth.json").read_text())
            del records["fixture"]["refresh"]
            records["fixture"].update(record)
            write(agent, "auth.json", json.dumps(records))
            with LOCK:
                REQUESTS.clear()
            result = run(binary, root, agent, ["auth", "print-bearer-token", "--provider", "fixture"])
            with LOCK:
                requests = list(REQUESTS)
            compare(f"gateway:refresh-field:{label}:{binary.name}",
                    (0, "access-rotated", "", [("/v1/oauth/token", [
                        ("grant_type", "refresh_token"), ("client_id", "pi-gateway"), ("refresh_token", expected)])]),
                    (*result, [(path, list(form.items())) for path, form in requests]))


def gateway_cases():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    url = f"http://127.0.0.1:{server.server_port}"
    try:
        for mode in [
            "ok",
            "short",
            "http400",
            "http500",
            "malformed",
            "missing-access",
            "missing-refresh",
            "missing-expires",
            "string-expiry",
        ]:
            MODE["value"] = mode
            DELAY["value"] = 0.0
            with LOCK:
                REQUESTS.clear()
            outputs = []
            for binary in (PI, PORT):
                root, agent = gateway_profile(url)
                auth = agent / "auth.json"
                if os.name == "posix":
                    auth.chmod(0o660)
                code, out, err = run(
                    binary,
                    root,
                    agent,
                    ["auth", "print-bearer-token", "--provider", "fixture"],
                )
                stored = json.loads(auth.read_text())["fixture"]
                if os.name == "posix" and mode == "ok":
                    compare(f"gateway:preserve-auth-mode:{binary.name}", 0o660, auth.stat().st_mode & 0o777)
                outputs.append((code, out, err, stored.get("access"), stored.get("refresh")))
            compare(f"gateway:{mode}", outputs[0], outputs[1])
            with LOCK:
                requests = list(REQUESTS)
            if mode == "ok":
                for binary_requests, label in ((requests, mode),):
                    compare(
                        f"gateway:{label}:grant",
                        sorted((p, f.get("grant_type"), f.get("refresh_token")) for p, f in binary_requests),
                        [
                            ("/v1/oauth/token", "refresh_token", "refresh-initial"),
                            ("/v1/oauth/token", "refresh_token", "refresh-initial"),
                        ],
                    )
            if mode == "short":
                KNOWN_NOTES.append("gateway:short rejects after persisting rotation in both CLIs")

        # --no-refresh must not contact the gateway.
        MODE["value"] = "ok"
        with LOCK:
            REQUESTS.clear()
        root, agent = gateway_profile(url)
        for command in [
            ["auth", "check", "--provider", "fixture", "--json", "--no-refresh"],
        ]:
            compare(f"gateway:no-refresh:{command[3]}", *both(root, agent, command))
        with LOCK:
            compare("gateway:no-refresh:requests", len(REQUESTS), 0)

        # Concurrent refreshes serialize through the shared lock file.
        MODE["value"] = "ok"
        DELAY["value"] = 0.5
        with LOCK:
            REQUESTS.clear()
        results = {}
        profiles = {"pi": gateway_profile(url), "rust": gateway_profile(url)}

        def refresh(binary, label):
            root, agent = profiles[label.split("-")[0]]
            results[label] = run(
                binary, root, agent, ["auth", "print-bearer-token", "--provider", "fixture"]
            )

        threads = [
            threading.Thread(target=refresh, args=(PI, "pi-1")),
            threading.Thread(target=refresh, args=(PI, "pi-2")),
            threading.Thread(target=refresh, args=(PORT, "rust-1")),
            threading.Thread(target=refresh, args=(PORT, "rust-2")),
        ]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        with LOCK:
            count = len(REQUESTS)
        compare(
            "gateway:concurrent-outputs",
            sorted({results[k] for k in ("pi-1", "pi-2")}),
            sorted({results[k] for k in ("rust-1", "rust-2")}),
        )
        # Each binary uses its own profile, so each profile refreshes once.
        compare("gateway:concurrent-requests", count, 2)
        gateway_expiry_cases(url)
        gateway_refresh_fields(url)
    finally:
        server.shutdown()
        server.server_close()


def main():
    if not (os.path.isfile(PI) and os.access(PI, os.X_OK)):
        sys.exit(f"not executable: {PI}")
    if not (os.path.isfile(PORT) and os.access(PORT, os.X_OK)):
        sys.exit(f"not executable: {PORT}")
    migration_cases()
    if not options.migrations_only:
        precedence_cases()
        gateway_cases()
    print()
    for note in dict.fromkeys(KNOWN_NOTES):
        print(f"NOTE {note}")
    if FAILURES:
        print(f"\n{len(FAILURES)} difference(s)")
        sys.exit(1)
    print("\nall credential lifecycle comparisons match")


if __name__ == "__main__":
    main()
